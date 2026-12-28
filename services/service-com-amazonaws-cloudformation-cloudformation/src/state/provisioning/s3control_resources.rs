// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 Control resource types a template declares beside `AWS::S3::AccessPoint`: the
//! MULTI-REGION ACCESS POINT and the policy on one, the STORAGE LENS GROUP, and the three S3
//! ACCESS GRANTS types (the account's instance, a location registered in it and a grant on
//! such a location).
//!
//! ## The rule this module implements
//!
//! Each of these types is a resource of S3 Control's own, so a stack that declares one is only
//! real once that service holds it: the create call the type's declaration amounts to is made
//! through this emulator's own in-process callback, and what the stack publishes for the
//! resource is what that service answered or reports — never a value computed here.
//!
//! Three of them are identified by an identifier S3 CONTROL mints: an Access Grants instance
//! is addressed by the ARN its create answered, and a location and a grant by the
//! `AccessGrantsLocationId` / `AccessGrantId` it minted, which no naming rule could compute
//! (`crate::state::template::identity_is_service_assigned` carries that for them). The other
//! three are named by the declaration: a Multi-Region Access Point and a Storage Lens group
//! by their own `Name`, and a policy by the access point it is put on.
//!
//! ## The two asynchronous ones
//!
//! A Multi-Region Access Point create and a policy put are ASYNCHRONOUS: each answers a
//! request token while the work is still propagating ("this request is asynchronous, meaning
//! that you might receive a response before the command has completed"), so neither resource
//! is finished when its call answers. The access point is held open until that service reports
//! it `READY` and the policy until that service reports it ESTABLISHED
//! ([`readiness`]), which is what a stack's `Outputs` over either of them then reports.
//!
//! A Multi-Region Access Point IS the set of buckets it associates, so the handler resolves
//! every bucket its `Regions` name against Amazon S3 before it asks S3 Control to associate
//! them ([`absent_bucket_refusal`], the one reading of what the object store answers about a
//! bucket) — a declaration naming a bucket that does not exist fails the resource under the
//! handler's invalid-request class rather than reporting an access point over data that is not
//! there.
//!
//! ## The wire
//!
//! S3 Control is a `restXml` service whose operations live under `/v20180820` and which signs
//! as `s3`, so each call here is written on the binding its model declares and read back with
//! the one in-process REST-XML caller this crate makes such calls through, exactly as
//! [`super::s3_access_point`] makes its own. The account travels in `x-amz-account-id`, which
//! that model binds every operation's `AccountId` to.

use ::std::collections::BTreeMap;

use ::serde_json::Value;

use super::s3control_wire::{
    declared_public_access_block, declared_text, ACCOUNT_ID_HEADER, BUCKET, BUCKET_ACCOUNT_ID,
    S3_SIGNING_NAME, VERSION_PATH, XML_NAMESPACE,
};
use super::{call_rest_xml_named, xml_element, Created, Readiness, Refusal, Removal};
use crate::state::StoredResource;

/// The resource types this module provisions, as a template declares them.
pub(in crate::state) const S3_MULTI_REGION_ACCESS_POINT: &str = "AWS::S3::MultiRegionAccessPoint";
pub(in crate::state) const S3_MULTI_REGION_ACCESS_POINT_POLICY: &str =
    "AWS::S3::MultiRegionAccessPointPolicy";
pub(in crate::state) const S3_STORAGE_LENS_GROUP: &str = "AWS::S3::StorageLensGroup";
pub(in crate::state) const S3_ACCESS_GRANTS_INSTANCE: &str = "AWS::S3::AccessGrantsInstance";
pub(in crate::state) const S3_ACCESS_GRANTS_LOCATION: &str = "AWS::S3::AccessGrantsLocation";
pub(in crate::state) const S3_ACCESS_GRANT: &str = "AWS::S3::AccessGrant";

// The signing name, the path space, the account header and the XML namespace every call here
// is written on are the ones both of this service's provisioners share
// ([`super::s3control_wire`]).

/// Which of the six types one resource is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::S3::MultiRegionAccessPoint`.
    MultiRegionAccessPoint,
    /// `AWS::S3::MultiRegionAccessPointPolicy`.
    MultiRegionAccessPointPolicy,
    /// `AWS::S3::StorageLensGroup`.
    StorageLensGroup,
    /// `AWS::S3::AccessGrantsInstance`.
    AccessGrantsInstance,
    /// `AWS::S3::AccessGrantsLocation`.
    AccessGrantsLocation,
    /// `AWS::S3::AccessGrant`.
    AccessGrant,
}

/// Which of these types `resource_type` is, or `None` for every other type.
pub(in crate::state) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        S3_MULTI_REGION_ACCESS_POINT => Some(Kind::MultiRegionAccessPoint),
        S3_MULTI_REGION_ACCESS_POINT_POLICY => Some(Kind::MultiRegionAccessPointPolicy),
        S3_STORAGE_LENS_GROUP => Some(Kind::StorageLensGroup),
        S3_ACCESS_GRANTS_INSTANCE => Some(Kind::AccessGrantsInstance),
        S3_ACCESS_GRANTS_LOCATION => Some(Kind::AccessGrantsLocation),
        S3_ACCESS_GRANT => Some(Kind::AccessGrant),
        _ => None,
    }
}

/// Whether the identity of a resource of `kind` is one S3 Control MINTS rather than one the
/// declaration names: the Access Grants instance's ARN and the location's and the grant's
/// minted ids, none of which a naming rule could compute.
pub(in crate::state) fn identity_is_minted(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::AccessGrantsInstance | Kind::AccessGrantsLocation | Kind::AccessGrant
    )
}

/// What `Ref` returns for an `AWS::S3::MultiRegionAccessPointPolicy`: "Ref returns the
/// MrapName" — the access point the declared document is put on, which is this resource's whole
/// identity, since a policy is the document ON an access point rather than a resource of S3
/// Control's own.
///
/// `name` is the name the naming rules computed, which a declaration naming no access point
/// keeps: such a declaration describes no policy at all and its create reports that
/// ([`access_point_of`]).
pub(in crate::state) fn policy_identity(declared: &Value, name: &str) -> String {
    declared_text(declared, MRAP_NAME).unwrap_or_else(|| name.to_string())
}

// ---------------------------------------------------------------------------
// The properties each type declares, as both sides spell them
// ---------------------------------------------------------------------------

/// `AWS::S3::MultiRegionAccessPoint`: the buckets it associates and the public-access block it
/// is created with, which are `CreateMultiRegionAccessPointInput`'s own `Regions` and
/// `PublicAccessBlock`. The members one `Regions` entry carries are the two every resource of
/// this service states ([`super::s3control_wire::BUCKET`]).
const REGIONS: &str = "Regions";
const PUBLIC_ACCESS_BLOCK: &str = "PublicAccessBlock";

/// `AWS::S3::MultiRegionAccessPointPolicy`: the access point the policy is put on and the
/// document to put, which are `PutMultiRegionAccessPointPolicyInput`'s `Name` and `Policy`.
pub(in crate::state) const MRAP_NAME: &str = "MrapName";
const POLICY: &str = "Policy";

/// `AWS::S3::StorageLensGroup`: the filter the group narrows objects by, which is
/// `StorageLensGroup$Filter`, and the tag set the create takes beside it.
const FILTER: &str = "Filter";
const TAGS: &str = "Tags";

/// `AWS::S3::AccessGrantsInstance`: the IAM Identity Center instance it is associated with,
/// which is `CreateAccessGrantsInstance$IdentityCenterArn`.
const IDENTITY_CENTER_ARN: &str = "IdentityCenterArn";

/// `AWS::S3::AccessGrantsLocation`: the prefix the location scopes and the role S3 Access
/// Grants reaches it through. The type spells the role `IamRoleArn` while
/// `CreateAccessGrantsLocation` takes it as `IAMRoleArn`, so that one member is re-spelled.
const LOCATION_SCOPE: &str = "LocationScope";
const IAM_ROLE_ARN_PROPERTY: &str = "IamRoleArn";
const IAM_ROLE_ARN_MEMBER: &str = "IAMRoleArn";

/// `AWS::S3::AccessGrant`: the location the grant is on, the sub-prefix inside it, the grantee,
/// the permission granted and the application the grant is scoped to — each a member
/// `CreateAccessGrant` takes under the same name.
const ACCESS_GRANTS_LOCATION_ID: &str = "AccessGrantsLocationId";
const ACCESS_GRANTS_LOCATION_CONFIGURATION: &str = "AccessGrantsLocationConfiguration";
const S3_SUB_PREFIX: &str = "S3SubPrefix";
const GRANTEE: &str = "Grantee";
const GRANTEE_TYPE: &str = "GranteeType";
const GRANTEE_IDENTIFIER: &str = "GranteeIdentifier";
const PERMISSION: &str = "Permission";
const APPLICATION_ARN: &str = "ApplicationArn";
const S3_PREFIX_TYPE: &str = "S3PrefixType";

// ---------------------------------------------------------------------------
// The attributes each type publishes
// ---------------------------------------------------------------------------

/// `AWS::S3::MultiRegionAccessPoint`: "Fn::GetAtt — Alias, CreatedAt", both values S3 Control
/// decides for the access point and reports on it
/// (`MultiRegionAccessPointReport$Alias`/`$CreatedAt`).
pub(in crate::state) const ALIAS_ATTRIBUTE: &str = "Alias";
pub(in crate::state) const CREATED_AT_ATTRIBUTE: &str = "CreatedAt";

/// `AWS::S3::MultiRegionAccessPointPolicy`: "Fn::GetAtt — PolicyStatus.IsPublic", the policy
/// status that service computes over the established document
/// (`GetMultiRegionAccessPointPolicyStatus`).
pub(in crate::state) const POLICY_STATUS_IS_PUBLIC_ATTRIBUTE: &str = "PolicyStatus.IsPublic";

/// `AWS::S3::StorageLensGroup`: "Fn::GetAtt — StorageLensGroupArn", which that type's own
/// schema documents read-only and which the group reports.
pub(in crate::state) const STORAGE_LENS_GROUP_ARN_ATTRIBUTE: &str = "StorageLensGroupArn";

/// The Access Grants types' published values: each type's minted id and the ARN built around
/// it, and a grant's `GrantScope` — the prefix the grant really covers, which S3 Control
/// computes from the location and the sub-prefix.
pub(in crate::state) const ACCESS_GRANTS_INSTANCE_ARN_ATTRIBUTE: &str = "AccessGrantsInstanceArn";
pub(in crate::state) const ACCESS_GRANTS_INSTANCE_ID_ATTRIBUTE: &str = "AccessGrantsInstanceId";
pub(in crate::state) const ACCESS_GRANTS_LOCATION_ARN_ATTRIBUTE: &str = "AccessGrantsLocationArn";
pub(in crate::state) const ACCESS_GRANTS_LOCATION_ID_ATTRIBUTE: &str = "AccessGrantsLocationId";
pub(in crate::state) const ACCESS_GRANT_ARN_ATTRIBUTE: &str = "AccessGrantArn";
pub(in crate::state) const ACCESS_GRANT_ID_ATTRIBUTE: &str = "AccessGrantId";
pub(in crate::state) const GRANT_SCOPE_ATTRIBUTE: &str = "GrantScope";

/// The status S3 Control reports a Multi-Region Access Point ready in, and the one it reports
/// while the create is still propagating (`MultiRegionAccessPointStatus`: "CREATING and
/// DELETING are temporary states that exist while the request is propagating and being
/// completed").
const STATUS_READY: &str = "READY";

/// The codes Amazon S3 Control answers for a resource of one of these types that it does not
/// hold — judged on the CODE, never on a message. None of these operations models an error, so
/// each code is the one that service's own refusal carries: the Access Grants family answers
/// `AccessGrantsInstanceNotExistsError`, `NoSuchAccessGrantsLocationError` and
/// `NoSuchAccessGrantError`, and the two S3 resources their own `NoSuch…`.
const NO_SUCH_MULTI_REGION_ACCESS_POINT: &str = "NoSuchMultiRegionAccessPoint";
const NO_SUCH_STORAGE_LENS_GROUP: &str = "NoSuchStorageLensGroup";
const ACCESS_GRANTS_ABSENCE_CODES: [&str; 3] = [
    "AccessGrantsInstanceNotExistsError",
    "NoSuchAccessGrantsLocationError",
    "NoSuchAccessGrantError",
];

/// The sentence the Multi-Region Access Point handler reports for a declared bucket the object
/// store answered it holds none of, under the class the plugin files a refused REQUEST under:
/// fixed text, naming no bucket, exactly as the S3 family words a bucket that is not there.
const BUCKET_ABSENT_SENTENCE: &str = "The specified bucket does not exist.";

/// How many DISTINCT buckets one declaration's `Regions` are resolved against before the
/// create.
///
/// Chosen, as the same ceiling on a crawler's declared targets is
/// ([`crate::state::provisioner::glue_crawler_targets`]): one deployment costs one answer per
/// distinct bucket, so the work a declaration can ask for is bounded here rather than by how
/// long the list it carries is. Past the ceiling the remaining buckets are not asked about,
/// which refuses nothing and lets through no access point over a bucket that is not there
/// either: S3 Control makes the same referential read over EVERY bucket a create names and
/// leaves no access point behind for one it cannot resolve, so such a resource still fails — on
/// that service's own report of the absence rather than on the handler's wording of it.
const MAX_RESOLVED_REGION_BUCKETS: usize = 20;

/// How deeply a declared Storage Lens group FILTER is written out: the filter nests one level
/// of `And` / `Or` operator inside itself and no more, so a document past this is one no filter
/// member describes. A bound on the recursion over a caller-sized document, as every other walk
/// over one in this crate carries.
const MAX_FILTER_DEPTH: usize = 4;

// ---------------------------------------------------------------------------
// Creating
// ---------------------------------------------------------------------------

/// Create the resource a declaration of one of these types amounts to, in Amazon S3 Control
/// itself, and report what that service answered for it.
///
/// `Err` is that service's own refusal — a name the account already holds, a role it will not
/// take, a location that is not registered — so a stack over a declaration S3 Control will not
/// take fails the resource rather than reporting a resource nothing made.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let properties = &resource.properties;
    let name = &resource.physical_resource_id;
    match kind {
        Kind::MultiRegionAccessPoint => create_access_point(ctx, region, name, properties).await,
        Kind::MultiRegionAccessPointPolicy => {
            let access_point = access_point_of(properties)?;
            let document = declared_document(properties, POLICY).unwrap_or_default();
            call(
                ctx,
                region,
                "PutMultiRegionAccessPointPolicy",
                "POST",
                &format!("{VERSION_PATH}/async-requests/mrap/put-policy"),
                Some(&format!(
                    "<PutMultiRegionAccessPointPolicyRequest xmlns=\"{XML_NAMESPACE}\">\
                     {}<Details>{}{}</Details></PutMultiRegionAccessPointPolicyRequest>",
                    client_token(&access_point),
                    super::xml_leaf("Name", &access_point),
                    super::xml_leaf(POLICY, &document),
                )),
            )
            .await?;
            // "Ref returns the MrapName": the policy IS the document on that access point, so
            // the resource's identity is the access point it was put on.
            Ok(Created {
                physical_resource_id: Some(access_point),
                attributes: BTreeMap::new(),
            })
        }
        Kind::StorageLensGroup => {
            let tags = tag_set(properties, propagated);
            call(
                ctx,
                region,
                "CreateStorageLensGroup",
                "POST",
                &format!("{VERSION_PATH}/storagelensgroup"),
                Some(&format!(
                    "<CreateStorageLensGroupRequest xmlns=\"{XML_NAMESPACE}\">\
                     <StorageLensGroup>{}{}</StorageLensGroup>{tags}\
                     </CreateStorageLensGroupRequest>",
                    super::xml_leaf("Name", name),
                    storage_lens_filter(properties),
                )),
            )
            .await?;
            // `CreateStorageLensGroup` answers 204 and nothing else, so the ARN the group
            // publishes is read off the group that service now holds.
            let read = read_storage_lens_group(ctx, region, name).await?;
            let mut attributes = BTreeMap::new();
            if let Some(arn) = xml_element(&read, STORAGE_LENS_GROUP_ARN_ATTRIBUTE) {
                attributes.insert(STORAGE_LENS_GROUP_ARN_ATTRIBUTE.to_string(), arn);
            }
            Ok(Created {
                physical_resource_id: None,
                attributes,
            })
        }
        Kind::AccessGrantsInstance => {
            let mut members = String::new();
            if let Some(identity_center) = declared_text(properties, IDENTITY_CENTER_ARN) {
                members.push_str(&super::xml_leaf(IDENTITY_CENTER_ARN, &identity_center));
            }
            members.push_str(&tag_set(properties, propagated));
            let answered = call(
                ctx,
                region,
                "CreateAccessGrantsInstance",
                "POST",
                &format!("{VERSION_PATH}/accessgrantsinstance"),
                Some(&format!(
                    "<CreateAccessGrantsInstanceRequest xmlns=\"{XML_NAMESPACE}\">{members}\
                     </CreateAccessGrantsInstanceRequest>"
                )),
            )
            .await?;
            Ok(minted(
                &answered,
                ACCESS_GRANTS_INSTANCE_ARN_ATTRIBUTE,
                &[
                    ACCESS_GRANTS_INSTANCE_ARN_ATTRIBUTE,
                    ACCESS_GRANTS_INSTANCE_ID_ATTRIBUTE,
                ],
            ))
        }
        Kind::AccessGrantsLocation => {
            let mut members = String::new();
            if let Some(scope) = declared_text(properties, LOCATION_SCOPE) {
                members.push_str(&super::xml_leaf(LOCATION_SCOPE, &scope));
            }
            if let Some(role) = declared_text(properties, IAM_ROLE_ARN_PROPERTY) {
                members.push_str(&super::xml_leaf(IAM_ROLE_ARN_MEMBER, &role));
            }
            members.push_str(&tag_set(properties, propagated));
            let answered = call(
                ctx,
                region,
                "CreateAccessGrantsLocation",
                "POST",
                &format!("{VERSION_PATH}/accessgrantsinstance/location"),
                Some(&format!(
                    "<CreateAccessGrantsLocationRequest xmlns=\"{XML_NAMESPACE}\">{members}\
                     </CreateAccessGrantsLocationRequest>"
                )),
            )
            .await?;
            Ok(minted(
                &answered,
                ACCESS_GRANTS_LOCATION_ID_ATTRIBUTE,
                &[
                    ACCESS_GRANTS_LOCATION_ARN_ATTRIBUTE,
                    ACCESS_GRANTS_LOCATION_ID_ATTRIBUTE,
                ],
            ))
        }
        Kind::AccessGrant => {
            let answered = call(
                ctx,
                region,
                "CreateAccessGrant",
                "POST",
                &format!("{VERSION_PATH}/accessgrantsinstance/grant"),
                Some(&format!(
                    "<CreateAccessGrantRequest xmlns=\"{XML_NAMESPACE}\">{}{}\
                     </CreateAccessGrantRequest>",
                    grant_members(properties),
                    tag_set(properties, propagated),
                )),
            )
            .await?;
            Ok(minted(
                &answered,
                ACCESS_GRANT_ID_ATTRIBUTE,
                &[
                    ACCESS_GRANT_ARN_ATTRIBUTE,
                    ACCESS_GRANT_ID_ATTRIBUTE,
                    GRANT_SCOPE_ATTRIBUTE,
                ],
            ))
        }
    }
}

/// Create the Multi-Region Access Point a declaration asks for: every bucket its `Regions`
/// name resolved against Amazon S3 first ([`absent_bucket_refusal`]), then the create, then the
/// values that service reports for the access point it made.
async fn create_access_point(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    properties: &Value,
) -> Result<Created, Refusal> {
    if let Some(refusal) = absent_bucket_refusal(ctx, region, properties).await {
        return Err(refusal);
    }
    call(
        ctx,
        region,
        "CreateMultiRegionAccessPoint",
        "POST",
        &format!("{VERSION_PATH}/async-requests/mrap/create"),
        Some(&format!(
            "<CreateMultiRegionAccessPointRequest xmlns=\"{XML_NAMESPACE}\">{}<Details>{}{}{}\
             </Details></CreateMultiRegionAccessPointRequest>",
            client_token(name),
            super::xml_leaf("Name", name),
            declared_public_access_block(properties, PUBLIC_ACCESS_BLOCK),
            associated_regions(properties),
        )),
    )
    .await?;
    // The access point EXISTS from here on, still propagating: its alias and the instant that
    // service received the request are the access point's own, so they are read off the report
    // rather than computed here. A create whose work S3 Control will not carry out leaves no
    // access point behind, so a read that answers it holds none is that refusal.
    let report = read_access_point(ctx, region, name).await?;
    let mut attributes = BTreeMap::new();
    for attribute in [ALIAS_ATTRIBUTE, CREATED_AT_ATTRIBUTE] {
        if let Some(value) = xml_element(&report, attribute) {
            attributes.insert(attribute.to_string(), value);
        }
    }
    Ok(Created {
        physical_resource_id: None,
        attributes,
    })
}

/// The refusal the Multi-Region Access Point handler reports for the FIRST bucket its declared
/// `Regions` name that Amazon S3 answered it holds none of, and `None` where every one of them
/// resolved — and where nothing could be established about one.
///
/// A Multi-Region Access Point IS its set of associated buckets, so a declaration naming one
/// that does not exist asks for an access point over data that is not there. The question is
/// put with the one reading of what the object store answers about a bucket
/// (`service_common::s3_client::bucket_is_absent`, a `HeadBucket` — "you can use this operation
/// to determine if a bucket exists"), which is how every other provider of this crate resolves
/// a bucket its declaration merely REFERENCES
/// ([`crate::state::provisioner::glue_crawler_targets`]).
///
/// The refusal is the handler's own rather than a call of S3 Control's, so it carries the class
/// that plugin files a refused REQUEST under and the sentence the S3 family words a bucket that
/// is not there with: a client reading the class sees a template to fix.
async fn absent_bucket_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    properties: &Value,
) -> Option<Refusal> {
    for bucket in declared_buckets(properties) {
        if ::service_common::s3_client::bucket_is_absent(ctx, region, &bucket).await {
            return Some(Refusal {
                code: super::HANDLER_ERROR_INVALID_REQUEST.to_string(),
                message: format!(
                    "{}{BUCKET_ABSENT_SENTENCE}",
                    crate::state::provisioner::INVALID_REQUEST_PROVIDED
                ),
            });
        }
    }
    None
}

/// Every bucket a Multi-Region Access Point declaration's `Regions` name, in the order the
/// declaration lists them, without repeats and at most [`MAX_RESOLVED_REGION_BUCKETS`] of them.
fn declared_buckets(properties: &Value) -> Vec<String> {
    let mut buckets: Vec<String> = Vec::new();
    for member in properties
        .get(REGIONS)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        if buckets.len() >= MAX_RESOLVED_REGION_BUCKETS {
            break;
        }
        if let Some(bucket) = declared_text(member, BUCKET) {
            if !buckets.contains(&bucket) {
                buckets.push(bucket);
            }
        }
    }
    buckets
}

/// The `Regions` element a create request carries: one `Region` per bucket the declaration
/// associates, under the members `Region` itself declares.
fn associated_regions(properties: &Value) -> String {
    let mut xml = String::from("<Regions>");
    for member in properties
        .get(REGIONS)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let mut entry = String::new();
        for property in [BUCKET, BUCKET_ACCOUNT_ID] {
            if let Some(stated) = declared_text(member, property) {
                entry.push_str(&super::xml_leaf(property, &stated));
            }
        }
        xml.push_str(&format!("<Region>{entry}</Region>"));
    }
    xml.push_str("</Regions>");
    xml
}

/// The access point a policy declaration is about, or the refusal for one that names none: the
/// policy is the document ON an access point, so a declaration naming no access point describes
/// no resource at all.
fn access_point_of(properties: &Value) -> Result<String, Refusal> {
    declared_text(properties, MRAP_NAME).ok_or_else(|| Refusal {
        code: super::HANDLER_ERROR_INVALID_REQUEST.to_string(),
        message: format!(
            "{}{S3_MULTI_REGION_ACCESS_POINT_POLICY} requires the {MRAP_NAME} property",
            crate::state::provisioner::INVALID_REQUEST_PROVIDED
        ),
    })
}

/// The `Grantee`, the location and the rest of the members a grant's create takes, each under
/// the name both the type and `CreateAccessGrant` spell it with.
fn grant_members(properties: &Value) -> String {
    let mut members = String::new();
    if let Some(location) = declared_text(properties, ACCESS_GRANTS_LOCATION_ID) {
        members.push_str(&super::xml_leaf(ACCESS_GRANTS_LOCATION_ID, &location));
    }
    if let Some(sub_prefix) = properties
        .get(ACCESS_GRANTS_LOCATION_CONFIGURATION)
        .and_then(|configuration| declared_text(configuration, S3_SUB_PREFIX))
    {
        members.push_str(&format!(
            "<{ACCESS_GRANTS_LOCATION_CONFIGURATION}>{}</{ACCESS_GRANTS_LOCATION_CONFIGURATION}>",
            super::xml_leaf(S3_SUB_PREFIX, &sub_prefix)
        ));
    }
    if let Some(grantee) = properties.get(GRANTEE) {
        let halves: String = [GRANTEE_TYPE, GRANTEE_IDENTIFIER]
            .iter()
            .filter_map(|member| Some(super::xml_leaf(member, &declared_text(grantee, member)?)))
            .collect();
        members.push_str(&format!("<{GRANTEE}>{halves}</{GRANTEE}>"));
    }
    for property in [PERMISSION, APPLICATION_ARN, S3_PREFIX_TYPE] {
        if let Some(stated) = declared_text(properties, property) {
            members.push_str(&super::xml_leaf(property, &stated));
        }
    }
    members
}

/// The members a Storage Lens group's filter is written out of: every member
/// `StorageLensGroupFilter` and its two operators declare, and the members of the structures
/// below them — `MatchObjectAge`'s day bounds, `MatchObjectSize`'s byte bounds and the two
/// halves of an object tag.
///
/// Source: `smithy_query(query="shape", shape="StorageLensGroupFilter")` and the shapes its
/// members target (`StorageLensGroupAndOperator`, `StorageLensGroupOrOperator`,
/// `MatchObjectAge`, `MatchObjectSize`, `S3Tag`) in Amazon S3 Control's own model.
///
/// An element NAME is never caller text: a declared member this does not name is left out of
/// the request rather than written into the document, since a name outside the set is no member
/// that service takes and could not be spelled into well-formed XML either.
const FILTER_MEMBERS: [&str; 11] = [
    "MatchAnyPrefix",
    "MatchAnySuffix",
    "MatchAnyTag",
    "MatchObjectAge",
    "MatchObjectSize",
    "And",
    "Or",
    "DaysGreaterThan",
    "DaysLessThan",
    "BytesGreaterThan",
    "BytesLessThan",
];

/// The two halves an object tag carries, which `S3Tag` declares.
const TAG_HALVES: [&str; 2] = ["Key", "Value"];

/// The `Filter` element a Storage Lens group's create carries, written from the declaration's
/// own filter document.
///
/// The type's filter members ARE `StorageLensGroupFilter`'s, so each is carried under its own
/// name; a member whose value is a LIST is written as the element that list's own member
/// declares (`MatchAnyPrefix` of `Prefix`, `MatchAnySuffix` of `Suffix`, `MatchAnyTag` of
/// `Tag`), which is what the wire takes.
fn storage_lens_filter(properties: &Value) -> String {
    let Some(filter) = properties.get(FILTER) else {
        return String::new();
    };
    format!("<{FILTER}>{}</{FILTER}>", filter_members(filter, 0))
}

/// The members of one filter document — the `Filter` itself, or the `And` / `Or` operator
/// inside it, which declare the same members. Bounded by [`MAX_FILTER_DEPTH`].
fn filter_members(filter: &Value, depth: usize) -> String {
    let mut xml = String::new();
    if depth > MAX_FILTER_DEPTH {
        return xml;
    }
    let Some(members) = filter.as_object() else {
        return xml;
    };
    for (member, value) in members {
        // The element NAME comes from the model's own member set, never from the template.
        if !FILTER_MEMBERS.contains(&member.as_str()) && !TAG_HALVES.contains(&member.as_str()) {
            continue;
        }
        xml.push_str(&filter_member(member, value, depth));
    }
    xml
}

/// One filter member as the element the wire takes: a list under the element its own member
/// declares, a nested operator as its own members, a structure as its members and a scalar as
/// its text.
fn filter_member(member: &str, value: &Value, depth: usize) -> String {
    match value {
        Value::Array(entries) => {
            let element = list_element(member);
            let written: String = entries
                .iter()
                .map(|entry| match entry {
                    // An object tag is `Key`/`Value`, which `S3Tag` declares; every other list
                    // is a list of scalars.
                    Value::Object(_) => format!(
                        "<{element}>{}</{element}>",
                        filter_members(entry, depth + 1)
                    ),
                    _ => crate::state::scalar_text(entry)
                        .map(|text| super::xml_leaf(element, &text))
                        .unwrap_or_default(),
                })
                .collect();
            format!("<{member}>{written}</{member}>")
        }
        Value::Object(_) => format!(
            "<{member}>{}</{member}>",
            filter_members(value, depth + 1)
        ),
        _ => crate::state::scalar_text(value)
            .map(|text| super::xml_leaf(member, &text))
            .unwrap_or_default(),
    }
}

/// The element one entry of a filter's LIST member is written as, which is the `xmlName` that
/// list's own member carries (`MatchAnyPrefix` of `Prefix`, `MatchAnySuffix` of `Suffix`,
/// `MatchAnyTag` of `Tag`). A member this does not name keeps its own spelling.
fn list_element(member: &str) -> &str {
    match member {
        "MatchAnyPrefix" => "Prefix",
        "MatchAnySuffix" => "Suffix",
        "MatchAnyTag" => "Tag",
        other => other,
    }
}

/// The `Tags` element a create carries: the tags the declaration states plus the ones
/// CloudFormation gives the resource, and nothing at all where there are none to set.
///
/// The merge is the one this crate writes that rule in
/// ([`crate::state::provisioner::tags_of`]): a key the declaration states keeps the value that
/// property gives it, and the three tags CloudFormation records are its own to set.
fn tag_set(properties: &Value, propagated: &[(String, String)]) -> String {
    let tags = crate::state::provisioner::tags_of(properties, propagated);
    if tags.is_empty() {
        return String::new();
    }
    let written: String = tags
        .iter()
        .map(|(key, value)| {
            format!(
                "<Tag>{}{}</Tag>",
                super::xml_leaf("Key", key),
                super::xml_leaf("Value", value)
            )
        })
        .collect();
    format!("<{TAGS}>{written}</{TAGS}>")
}

/// What a create whose identifier S3 Control MINTED answered: the identity the resource is
/// addressed by, and the values the type publishes, read off that answer.
fn minted(answered: &str, identity: &str, attributes: &[&str]) -> Created {
    let mut published = BTreeMap::new();
    for attribute in attributes {
        if let Some(value) = xml_element(answered, attribute) {
            published.insert((*attribute).to_string(), value);
        }
    }
    Created {
        physical_resource_id: published.get(identity).cloned(),
        attributes: published,
    }
}

/// An idempotency token for one asynchronous request, in the form
/// `MultiRegionAccessPointClientToken` takes (`^\S+$`, at most 64 characters): the same
/// 8-4-4-4-12 identifier every other identifier this service mints is written in, fresh per
/// request as a client's own token is. `seed` is the resource the request is about, which is
/// what distinguishes two tokens minted in the same instant.
fn client_token(seed: &str) -> String {
    super::xml_leaf("ClientToken", &crate::state::new_identifier(seed))
}

// ---------------------------------------------------------------------------
// Coming up, and going away
// ---------------------------------------------------------------------------

/// Whether S3 Control reports the created resource ready.
///
/// Two of these types are created ASYNCHRONOUSLY and the other four as their calls answer:
///
/// * a Multi-Region Access Point is reported `CREATING` "while the request is propagating and
///   being completed", so the resource is held open until that service reports it `READY`;
/// * a policy put is the same kind of request: the document is PROPOSED until that service has
///   established it, and `GetMultiRegionAccessPointPolicy` reporting an `Established` document
///   is what says it is in force;
/// * a Storage Lens group, an Access Grants instance, a location and a grant each exist from
///   the moment their own create answers.
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    match kind {
        Kind::MultiRegionAccessPoint => {
            let report = read_access_point(ctx, region, physical_resource_id).await?;
            let status = xml_element(&report, "Status").unwrap_or_default();
            Ok(match status == STATUS_READY {
                true => Readiness::Ready,
                false => Readiness::Pending(status),
            })
        }
        Kind::MultiRegionAccessPointPolicy => {
            let read = read_access_point_policy(ctx, region, physical_resource_id).await?;
            Ok(match xml_element(&read, "Established").is_some() {
                true => Readiness::Ready,
                false => Readiness::Pending("PROPOSED".to_string()),
            })
        }
        Kind::StorageLensGroup
        | Kind::AccessGrantsInstance
        | Kind::AccessGrantsLocation
        | Kind::AccessGrant => Ok(Readiness::Ready),
    }
}

/// The attributes S3 Control publishes for a resource it now reports up.
///
/// Only the POLICY has one: its `PolicyStatus` is computed over the document that service has
/// ESTABLISHED, so the value is read once the policy is in force rather than from the put that
/// proposed it. Every other type's published values are the ones its own create answered or
/// read back.
pub(super) async fn ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let mut attributes = BTreeMap::new();
    if kind == Kind::MultiRegionAccessPointPolicy {
        let status = call(
            ctx,
            region,
            "GetMultiRegionAccessPointPolicyStatus",
            "GET",
            &format!(
                "{VERSION_PATH}/mrap/instances/{}/policystatus",
                super::percent_encoded(physical_resource_id)
            ),
            None,
        )
        .await?;
        if let Some(public) = xml_element(&status, "IsPublic") {
            attributes.insert(POLICY_STATUS_IS_PUBLIC_ATTRIBUTE.to_string(), public);
        }
    }
    Ok(attributes)
}

/// Whether S3 Control still holds a resource it has been asked to delete.
///
/// A Multi-Region Access Point is reported `DELETING` while its delete propagates, so the
/// removal is open until that service no longer holds it; every other delete here takes the
/// resource away as it answers.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    if kind != Kind::MultiRegionAccessPoint || physical_resource_id.is_empty() {
        return Ok(Removal::Gone);
    }
    match read_access_point(ctx, region, physical_resource_id).await {
        Ok(report) => Ok(Removal::Pending(
            xml_element(&report, "Status").unwrap_or_default(),
        )),
        Err(refusal) if refusal.code == NO_SUCH_MULTI_REGION_ACCESS_POINT => Ok(Removal::Gone),
        Err(refusal) => Err(refusal),
    }
}

/// Delete the resource a stack created, addressed by the identifier it was created under.
///
/// A resource S3 Control no longer holds is already in the state the removal asks for, judged
/// on the CODE and never on a message. A POLICY is not a resource of that service's own and
/// there is no call that takes one off an access point — the document goes away with the access
/// point it is on — so nothing is asked for it.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let identifier = &resource.physical_resource_id;
    if identifier.is_empty() || kind == Kind::MultiRegionAccessPointPolicy {
        return Ok(());
    }
    let encoded = super::percent_encoded(identifier);
    let (operation, method, path, body) = match kind {
        Kind::MultiRegionAccessPoint => (
            "DeleteMultiRegionAccessPoint",
            "POST",
            format!("{VERSION_PATH}/async-requests/mrap/delete"),
            Some(format!(
                "<DeleteMultiRegionAccessPointRequest xmlns=\"{XML_NAMESPACE}\">{}<Details>{}\
                 </Details></DeleteMultiRegionAccessPointRequest>",
                client_token(identifier),
                super::xml_leaf("Name", identifier),
            )),
        ),
        Kind::StorageLensGroup => (
            "DeleteStorageLensGroup",
            "DELETE",
            format!("{VERSION_PATH}/storagelensgroup/{encoded}"),
            None,
        ),
        Kind::AccessGrantsInstance => (
            "DeleteAccessGrantsInstance",
            "DELETE",
            format!("{VERSION_PATH}/accessgrantsinstance"),
            None,
        ),
        Kind::AccessGrantsLocation => (
            "DeleteAccessGrantsLocation",
            "DELETE",
            format!("{VERSION_PATH}/accessgrantsinstance/location/{encoded}"),
            None,
        ),
        Kind::AccessGrant => (
            "DeleteAccessGrant",
            "DELETE",
            format!("{VERSION_PATH}/accessgrantsinstance/grant/{encoded}"),
            None,
        ),
        Kind::MultiRegionAccessPointPolicy => return Ok(()),
    };
    match call(ctx, region, operation, method, &path, body.as_deref()).await {
        Ok(_) => Ok(()),
        Err(refusal) if already_gone(&refusal.code) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Whether `code` is S3 Control answering that it does not hold the resource a delete named.
///
/// Compared against the whole code each of those operations answers
/// ([`ACCESS_GRANTS_ABSENCE_CODES`]) rather than against a fragment of one: a refusal that
/// merely reads like an absence is a refusal, and a delete it answered is a delete that did not
/// go through.
fn already_gone(code: &str) -> bool {
    code == NO_SUCH_MULTI_REGION_ACCESS_POINT
        || code == NO_SUCH_STORAGE_LENS_GROUP
        || ACCESS_GRANTS_ABSENCE_CODES.contains(&code)
}

/// The resource as S3 Control reports it, for drift detection.
///
/// No read of these types' configuration is compared here: a Multi-Region Access Point's
/// properties are the ones its create carried and no call of that service changes, a policy's
/// whole configuration is the document the put established, and the Access Grants resources'
/// members are each create-only — so nothing is asked of that service for one.
pub(super) fn actual_configuration() -> Option<Value> {
    None
}

// ---------------------------------------------------------------------------
// The reads
// ---------------------------------------------------------------------------

/// The report `GetMultiRegionAccessPoint` answers for the access point named `name`.
async fn read_access_point(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<String, Refusal> {
    call(
        ctx,
        region,
        "GetMultiRegionAccessPoint",
        "GET",
        &format!(
            "{VERSION_PATH}/mrap/instances/{}",
            super::percent_encoded(name)
        ),
        None,
    )
    .await
}

/// The document `GetMultiRegionAccessPointPolicy` answers for the access point named `name`.
async fn read_access_point_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<String, Refusal> {
    call(
        ctx,
        region,
        "GetMultiRegionAccessPointPolicy",
        "GET",
        &format!(
            "{VERSION_PATH}/mrap/instances/{}/policy",
            super::percent_encoded(name)
        ),
        None,
    )
    .await
}

/// The group `GetStorageLensGroup` answers for the group named `name`.
async fn read_storage_lens_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<String, Refusal> {
    call(
        ctx,
        region,
        "GetStorageLensGroup",
        "GET",
        &format!(
            "{VERSION_PATH}/storagelensgroup/{}",
            super::percent_encoded(name)
        ),
        None,
    )
    .await
}

/// One property of a declaration states as a DOCUMENT — a policy, which a template may write as
/// JSON or as the text of one — as the text the member takes.
fn declared_document(properties: &Value, property: &str) -> Option<String> {
    match properties.get(property)? {
        Value::Object(_) | Value::Array(_) => {
            Some(properties.get(property)?.to_string())
        }
        other => crate::state::scalar_text(other).filter(|text| !text.is_empty()),
    }
}

/// One Amazon S3 Control call: the operation's own binding, with the account the resource is
/// made in in the header that model binds it to.
async fn call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    path: &str,
    body: Option<&str>,
) -> Result<String, Refusal> {
    call_rest_xml_named(
        ctx,
        S3_SIGNING_NAME,
        region,
        Some(operation),
        method,
        path,
        body,
        &[(
            ACCOUNT_ID_HEADER,
            ::emulator_server::emulator_account_id().to_string(),
        )],
        &[],
    )
    .await
    .map(|(document, _headers)| document)
}
