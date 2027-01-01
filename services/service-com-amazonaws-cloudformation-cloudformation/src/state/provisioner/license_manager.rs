// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS LICENSE MANAGER's own control plane: the license
//! configuration an `AWS::LicenseManager::LicenseConfiguration` declares, the license an
//! `AWS::LicenseManager::License` declares and the grant an `AWS::LicenseManager::Grant`
//! declares. One file of [`super`]'s per-type arms and of its catalogue, dispatched to by its
//! `Provisioner::LicenseManagerResource` variant, which carries which of the three the
//! declaration is ([`Resource`]).
//!
//! Each is created by that service's own create call — `CreateLicenseConfiguration`,
//! `CreateLicense`, `CreateGrant` — read back by its own `GetLicenseConfiguration`,
//! `GetLicense` or `GetGrant`, and removed by its own `DeleteLicenseConfiguration`,
//! `DeleteLicense` or `DeleteGrant`, over the awsJson wire that service publishes
//! (`smithy_query(query="service_info",model_path="services/\
//! service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/\
//! com-amazonaws-licensemanager-awslicensemanager.json")`: `awsJson1_1`, service shape
//! `AWSLicenseManager`, `sigv4Name: license-manager`). So a resource a stack creates is the
//! same resource a client's own call would have created, and that service's own read reports
//! it — which is also what makes that service's own validation the judge of a declaration it
//! will not accept: a counting dimension outside the catalogue it publishes, an entitlement unit
//! outside its own, a license ARN it resolves to nothing. Each of those fails the RESOURCE and
//! rolls the stack back, rather than reporting a resource nothing holds.
//!
//! ## What identifies each of them
//!
//! None of the three identities is a value a naming rule could compute: every one of those
//! creates takes NO identifier and answers the ARN that service minted — a
//! `LicenseConfigurationArn` carrying a `lic-` id, a `LicenseArn` carrying an `l-` id, a
//! `GrantArn` carrying a `g-` id — which is why
//! [`super::super::template::identity_is_service_assigned`] names all three: the ARNs the
//! naming rules compute for them are stand-ins of those forms until the create has answered.
//! That ARN becomes the resource's physical id, the value the type's `Ref` returns, the ARN
//! attribute it publishes and the handle every later call of that service on the resource
//! takes.
//!
//! A license and a grant are GLOBAL resources, so the ARN each carries has no Region field at
//! all and the Region a declaration states travels as the resource's own `HomeRegion`; a
//! license configuration is regional and its ARN carries the Region the stack is deployed in.
//!
//! ## What a declaration states
//!
//! A declared property IS the member of the same name on the create — this service spells its
//! members with an initial capital on both sides — so the evaluated property document is the
//! request, and a declared property no arm maps onto it is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]), so a stack never reports a resource configured with less
//! than its declaration asked for.
//!
//! One member of those creates is a property of no type at all: the `@idempotencyToken`
//! `CreateLicense` and `CreateGrant` require, which is derived from the resource's own computed
//! identity so a repeat of one deployment asks for the resource it already made rather than a
//! second one ([`CLIENT_TOKEN_CHARS`]). The TAG LIST all three take is admitted on every one of
//! them and carries the tags CloudFormation gives the resource beside the ones its declaration
//! asks for, and a CHANGED set reaches a resource the stack already has through that service's
//! own tagging calls ([`retag_license_manager_resource`]).
//!
//! ## What a CHANGED declaration reaches
//!
//! `UpdateLicenseConfiguration` takes a configuration's ARN together with a new name,
//! description, count, count limit, rule list, product information and discovery setting, so a
//! declaration restating any of those is applied to the configuration the stack has rather than
//! replacing it ([`update_license_manager_resource`]). The dimension a configuration counts by
//! is not a member of that call, so a declaration stating another one asks for a different
//! configuration ([`super::super::template::replacement_properties`]).
//!
//! A license and a grant have no such call here: that service changes either by cutting a new
//! VERSION of it, which this emulator does not serve yet, so a changed declaration of one has
//! nothing asked of that service and the deployment reports the change as not applied — never a
//! stack that completed while the caller's change went nowhere.

use super::*;

/// Which of the three License Manager resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the three share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::LicenseManager::LicenseConfiguration`.
    LicenseConfiguration,
    /// `AWS::LicenseManager::License`.
    License,
    /// `AWS::LicenseManager::Grant`.
    Grant,
}

/// The LICENSE CONFIGURATION: "an abstraction of a customer license agreement that can be
/// consumed and enforced by License Manager".
pub(in crate::state) const LICENSEMANAGER_LICENSE_CONFIGURATION: &str =
    "AWS::LicenseManager::LicenseConfiguration";

/// The LICENSE itself: the entitlements an issuer granted a beneficiary, which a client then
/// checks out.
pub(in crate::state) const LICENSEMANAGER_LICENSE: &str = "AWS::LicenseManager::License";

/// The GRANT: the sharing of one license's entitlements with another principal.
pub(in crate::state) const LICENSEMANAGER_GRANT: &str = "AWS::LicenseManager::Grant";

/// Which of the three a resource type is, or `None` for a type that is not one of this
/// family's — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue and the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        LICENSEMANAGER_LICENSE_CONFIGURATION => Some(Resource::LicenseConfiguration),
        LICENSEMANAGER_LICENSE => Some(Resource::License),
        LICENSEMANAGER_GRANT => Some(Resource::Grant),
        _ => None,
    }
}

/// Every `AWS::LicenseManager::*` type a template may declare, in one list: the catalogue of
/// recognised types ([`crate::state::resource_types`]) and the catalogue of the types this
/// emulator publishes return values for
/// ([`crate::state::template::IMPLEMENTED_RESOURCE_TYPES`]) are each checked against it, so a
/// type this file registers is recognised at submit AND provisioned.
#[cfg(test)]
const EVERY_LICENSE_MANAGER_TYPE: &[&str] = &[
    LICENSEMANAGER_LICENSE_CONFIGURATION,
    LICENSEMANAGER_LICENSE,
    LICENSEMANAGER_GRANT,
];

/// That service's signing name and `X-Amz-Target` prefix, from its own model (`sigv4Name:
/// license-manager`, service shape `AWSLicenseManager`, protocol `awsJson1_1`) — the wire these
/// calls are written on, as that service's own suites drive it.
pub(in crate::state) const LICENSE_MANAGER_SIGNING_NAME: &str = "license-manager";
const LICENSE_MANAGER_TARGET_PREFIX: &str = "AWSLicenseManager";

/// The ARN namespace that service names its resources under (that model's
/// `awsService.arnNamespace`, which is also its signing name).
const LICENSE_MANAGER_ARN_NAMESPACE: &str = "license-manager";

/// The resource portion each ARN carries before the identifier that service drew, as that
/// service builds one.
const LICENSE_CONFIGURATION_ARN_PREFIX: &str = "license-configuration:lic-";
const LICENSE_ARN_PREFIX: &str = "license:l-";
const GRANT_ARN_PREFIX: &str = "grant:g-";

/// How many hexadecimal characters the identifier inside one of those ARNs carries.
pub(in crate::state) const LICENSE_MANAGER_ID_DIGITS: usize = 32;

/// The Region field of a GLOBAL resource's ARN: a license and a grant are held for the account
/// rather than for one Region, so neither ARN carries one and the Region a declaration states
/// travels as the resource's own `HomeRegion`.
const GLOBAL_ARN_REGION: &str = "";

/// The operations these arms call, as that service's own model names them.
const CREATE_LICENSE_CONFIGURATION: &str = "CreateLicenseConfiguration";
const UPDATE_LICENSE_CONFIGURATION: &str = "UpdateLicenseConfiguration";
const GET_LICENSE_CONFIGURATION: &str = "GetLicenseConfiguration";
const DELETE_LICENSE_CONFIGURATION: &str = "DeleteLicenseConfiguration";
const CREATE_LICENSE: &str = "CreateLicense";
const GET_LICENSE: &str = "GetLicense";
const DELETE_LICENSE: &str = "DeleteLicense";
const CREATE_GRANT: &str = "CreateGrant";
const GET_GRANT: &str = "GetGrant";
const DELETE_GRANT: &str = "DeleteGrant";

/// The three tagging calls of that service, which every one of these resources is reached by the
/// same way — through the ARN it minted — and the two members they take beside the tag list.
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";
const RESOURCE_ARN_MEMBER: &str = "ResourceArn";
const TAG_KEYS_MEMBER: &str = "TagKeys";

/// The error codes that service answers a READ whose ARN names no resource it holds: the
/// license and the license-configuration reads answer their modelled
/// `InvalidParameterValueException`, the grant read its modelled `ValidationException`
/// (`smithy_query(query="operation",operation="GetLicenseConfiguration,GetLicense,GetGrant")`
/// models both on each of them, and which one a read answers is that operation's own).
///
/// Read only on a READ, where an ARN that resolves to nothing is the one thing either code can
/// mean: a DELETE refused under the same code may be refused for a reason of its own — a
/// configuration that still has resources associated with it — which must fail the stack
/// operation rather than be taken for a resource already gone.
const LICENSE_MANAGER_NOT_HELD: [&str; 2] =
    ["InvalidParameterValueException", "ValidationException"];

/// The members each create and each read answer the resource's own identity in, which is what
/// the declaring type's `Ref` returns.
const LICENSE_CONFIGURATION_ARN_MEMBER: &str = "LicenseConfigurationArn";
const LICENSE_ARN_MEMBER: &str = "LicenseArn";
const GRANT_ARN_MEMBER: &str = "GrantArn";

/// The member a license's and a grant's own read reports the version that service holds the
/// record at, which either type publishes.
const VERSION_MEMBER: &str = "Version";

/// The member a license's read answers the record under, and a grant's.
const LICENSE_MEMBER: &str = "License";
const GRANT_MEMBER: &str = "Grant";

/// The further read-only values a license configuration's own read reports for it: the
/// identifier inside its ARN and the account that holds it
/// (`smithy_query(query="operation",operation="GetLicenseConfiguration")`). Both are that
/// service's own — the create takes neither — so each is read off its report of the
/// configuration rather than composed here.
const LICENSE_CONFIGURATION_ID_MEMBER: &str = "LicenseConfigurationId";
const OWNER_ACCOUNT_ID_MEMBER: &str = "OwnerAccountId";

/// The member `DeleteLicense` takes the version it is deleting as, which that call requires
/// beside the ARN (`SourceVersion`); a grant's delete takes the same value as [`VERSION_MEMBER`].
const SOURCE_VERSION_MEMBER: &str = "SourceVersion";

/// The tag member all three creates take their tag set as: the `[{Key, Value}]` list that
/// model's own `Tag` shape spells ([`tags_as_list`] with [`UPPER_CASED_TAG`]).
const TAGS_MEMBER: &str = "Tags";

/// The `@idempotencyToken` `CreateLicense` and `CreateGrant` require, and how many characters
/// the token this provisioner sends carries.
///
/// Derived from the resource's own computed identity, so the same declaration of the same stack
/// asks for the resource it already made rather than a second one. DERIVED rather than sent as
/// that identity: the member is `^\S+$`, which an ARN satisfies, but a digest of it is the same
/// value on every deployment of the declaration whatever the identity's form.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The attribute names each type publishes, in the SORTED order a resource's own attribute map
/// holds them — so the names [`published_attributes`] reports are the keys a resource really
/// answers ([`crate::state::template::published_attribute_names`] is held to exactly that).
///
/// Each carries the identity that service minted for the resource, with the read-only values its
/// own read reports beside it: the VERSION it holds a license and a grant at — both are versioned
/// records, which their creates and reads each answer the version of — and, for a license
/// configuration, the identifier inside its ARN, the account that holds it and the status that
/// service reports it in.
const LICENSE_CONFIGURATION_ATTRIBUTES: &[&str] = &[
    LICENSE_CONFIGURATION_ARN_MEMBER,
    LICENSE_CONFIGURATION_ID_MEMBER,
    OWNER_ACCOUNT_ID_MEMBER,
    LICENSE_STATUS_MEMBER,
];
const LICENSE_ATTRIBUTES: &[&str] = &[LICENSE_ARN_MEMBER, VERSION_MEMBER];
const GRANT_ATTRIBUTES: &[&str] = &[GRANT_ARN_MEMBER, VERSION_MEMBER];

/// The attribute names a resource of `resource` publishes.
pub(in crate::state) fn published_attributes(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::LicenseConfiguration => LICENSE_CONFIGURATION_ATTRIBUTES,
        Resource::License => LICENSE_ATTRIBUTES,
        Resource::Grant => GRANT_ATTRIBUTES,
    }
}

/// [`published_attributes`] keyed by the resource TYPE, for the catalogue of what each published
/// type's schema declares ([`crate::state::template::published_attribute_names`]): `None` for a
/// type that is not one of this family's, which is the answer that catalogue falls through on.
pub(in crate::state) fn license_manager_attribute_names(
    resource_type: &str,
) -> Option<&'static [&'static str]> {
    resource_of(resource_type).map(published_attributes)
}

/// The declared properties this layer applies, per type: a property no arm maps onto the owning
/// create's request is refused rather than dropped silently
/// ([`refuse_unmapped_properties`]).
///
/// Source: each type's own entry in the "AWS resource and property types reference", read
/// against the create it is passed to
/// (`smithy_query(query="operation",operation="CreateLicenseConfiguration,CreateLicense,\
/// CreateGrant")`) — every property is the member of the same name, which is what makes the
/// evaluated property document the request — beside the TAG LIST each of those three creates
/// takes, which carries the tags CloudFormation gives every resource it provisions and so is
/// admitted on every one of them.
fn published_properties(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::LicenseConfiguration => &[
            "Description",
            "DisassociateWhenNotFound",
            "LicenseCount",
            "LicenseCountHardLimit",
            "LicenseCountingType",
            "LicenseRules",
            "Name",
            "ProductInformationList",
            TAGS_MEMBER,
        ],
        Resource::License => &[
            "Beneficiary",
            "ConsumptionConfiguration",
            "Entitlements",
            "HomeRegion",
            "Issuer",
            "LicenseMetadata",
            "LicenseName",
            "ProductName",
            "ProductSKU",
            "Status",
            TAGS_MEMBER,
            "Validity",
        ],
        Resource::Grant => &[
            "AllowedOperations",
            "GrantName",
            "HomeRegion",
            LICENSE_ARN_MEMBER,
            "Principals",
            TAGS_MEMBER,
        ],
    }
}

/// The declared properties that are members of the resource's own CREATE under the same name.
///
/// Every published property but the two kinds that are not members of a create at all: the tag
/// list, which travels as [`TAGS_MEMBER`] beside the tags CloudFormation gives the resource, and
/// a license's `Status`, which `CreateLicense` takes no member for — that service decides the
/// status a license it has just minted is in, and reports it on the record.
fn create_members(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::LicenseConfiguration => &[
            "Description",
            "DisassociateWhenNotFound",
            "LicenseCount",
            "LicenseCountHardLimit",
            "LicenseCountingType",
            "LicenseRules",
            "Name",
            "ProductInformationList",
        ],
        Resource::License => &[
            "Beneficiary",
            "ConsumptionConfiguration",
            "Entitlements",
            "HomeRegion",
            "Issuer",
            "LicenseMetadata",
            "LicenseName",
            "ProductName",
            "ProductSKU",
            "Validity",
        ],
        Resource::Grant => &[
            "AllowedOperations",
            "GrantName",
            "HomeRegion",
            LICENSE_ARN_MEMBER,
            "Principals",
        ],
    }
}

/// The declared properties `UpdateLicenseConfiguration` takes for a configuration that already
/// exists, under the same names
/// (`smithy_query(query="operation",operation="UpdateLicenseConfiguration")`).
///
/// The dimension a configuration counts by is NOT among them, which is why a declaration
/// stating another one replaces the configuration rather than changing it.
const UPDATE_LICENSE_CONFIGURATION_MEMBERS: &[&str] = &[
    "Description",
    "DisassociateWhenNotFound",
    "LicenseCount",
    "LicenseCountHardLimit",
    "LicenseRules",
    "Name",
    "ProductInformationList",
];

/// The one property of a license configuration no new value of which an existing configuration
/// can take: the dimension it counts the license inventory by, which no member of its update
/// carries — so a declaration stating another one asks for a configuration this stack can only
/// make by creating it again
/// ([`crate::state::template::replacement_properties`] reads this rather than copying it, so the
/// replacement decision and the update arm above cannot disagree).
pub(in crate::state) const LICENSE_CONFIGURATION_REPLACEMENT_PROPERTIES: &[&str] =
    &["LicenseCountingType"];

/// The ARN a license CONFIGURATION is named by, built around the identifier that service drew
/// exactly as it builds one.
///
/// Here, beside the arms that provision the resource, so the identity the naming rules publish
/// before the create has answered and the one those calls use cannot be built differently.
pub(in crate::state) fn license_configuration_arn(region: &str, id: &str) -> String {
    ::emulator_server::emulator_arn(
        LICENSE_MANAGER_ARN_NAMESPACE,
        region,
        &format!("{LICENSE_CONFIGURATION_ARN_PREFIX}{id}"),
    )
}

/// The ARN a LICENSE is named by — a global resource, so the Region field is empty.
pub(in crate::state) fn license_manager_license_arn(id: &str) -> String {
    ::emulator_server::emulator_arn(
        LICENSE_MANAGER_ARN_NAMESPACE,
        GLOBAL_ARN_REGION,
        &format!("{LICENSE_ARN_PREFIX}{id}"),
    )
}

/// The ARN a GRANT is named by — global for the same reason a license's is.
pub(in crate::state) fn license_manager_grant_arn(id: &str) -> String {
    ::emulator_server::emulator_arn(
        LICENSE_MANAGER_ARN_NAMESPACE,
        GLOBAL_ARN_REGION,
        &format!("{GRANT_ARN_PREFIX}{id}"),
    )
}

/// What the owning API models one member of these three creates as, where that is not TEXT — so
/// a declaration stating a number or a boolean as the TEXT a template may write it as reaches
/// the member as the type that member really is ([`modelled_declaration`]).
///
/// "You can write CloudFormation templates in JSON or YAML", and neither spelling makes a quoted
/// number a number: a template's scalar is text wherever its author quoted it or fed it through a
/// `Ref` to a `String` parameter. Source: the members those creates type as a number or a boolean
/// (`smithy_query(query="shape",shape="Entitlement,ConsumptionConfiguration,\
/// ProvisionalConfiguration,BorrowConfiguration")` and `query="operation",
/// operation="CreateLicenseConfiguration"`), at every depth the declaration nests them.
fn modelled_scalar(member: &str) -> ModelledScalar {
    match member {
        // A configuration's licence count, and an entitlement's maximum count.
        "LicenseCount" | "MaxCount" => ModelledScalar::Number,
        // The provisional and the borrow configuration each carry their window in minutes.
        "MaxTimeToLiveInMinutes" => ModelledScalar::Number,
        // A configuration's two switches, and an entitlement's two.
        "LicenseCountHardLimit" | "DisassociateWhenNotFound" | "Overage" | "AllowCheckIn" => {
            ModelledScalar::Boolean
        }
        // A borrow configuration's own switch.
        "AllowEarlyCheckIn" => ModelledScalar::Boolean,
        _ => ModelledScalar::AsWritten,
    }
}

/// One declared property as the type the owning member is modelled as.
fn declared_member(property: &str, value: &Value) -> Value {
    modelled_declaration(property, value, &modelled_scalar)
}

/// Create the License Manager resource one of these types declares, in that service itself — so
/// a client that deployed the stack finds it in that service's own `GetLicenseConfiguration`,
/// `GetLicense` or `GetGrant`, checks a license out, and reads the tags the stack gave it back
/// with `ListTagsForResource`.
///
/// Everything the declaration states is resolved by that service exactly as it is for a client's
/// own call: a counting dimension outside its catalogue, a rule the dimension does not admit, an
/// entitlement whose unit is not one it publishes, a license ARN it resolves to nothing — each is
/// that service's refusal, which fails the resource and rolls the stack back rather than
/// publishing an ARN for a resource nothing holds.
///
/// The identity in force is that service's: the ARN its create minted becomes this resource's
/// physical id — the value the type's `Ref` returns and the handle every later call on the
/// resource takes — and it is published beside the version that service holds the record at,
/// read off that service's own report of the resource the create just made.
pub(super) async fn create_license_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, published_properties(resource_kind))?;
    let mut request = Map::new();
    if let Some(properties) = resource.properties.as_object() {
        for property in create_members(resource_kind) {
            if let Some(value) = properties.get(*property) {
                request.insert((*property).to_string(), declared_member(property, value));
            }
        }
    }
    // The two creates that REQUIRE an idempotency token get one derived from the resource's own
    // computed identity, so a repeat of the same deployment asks for the resource it already
    // made rather than a second one.
    if matches!(resource_kind, Resource::License | Resource::Grant) {
        request.insert(
            CLIENT_TOKEN_MEMBER.to_string(),
            Value::String(crate::state::stable_identifier_digits(
                &resource.physical_resource_id,
                CLIENT_TOKEN_CHARS,
            )),
        );
    }
    // All three creates take a tag list of their own, so a resource a stack creates carries the
    // tags CloudFormation gives it beside the ones its declaration asks for — the set a client
    // then reads back with `ListTagsForResource`.
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            TAGS_MEMBER.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }

    let create = create_operation(resource_kind);
    let answered = call_license_manager(ctx, region, create, &Value::Object(request)).await?;
    let arn = reported_text(&answered, identity_member(resource_kind))
        .filter(|arn| !arn.is_empty())
        .ok_or_else(|| Refusal {
            // There would be nothing for the stack to publish and no handle a client could call
            // that service with, so this is a failed create rather than a created resource.
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "AWS License Manager answered {create} without a {}",
                identity_member(resource_kind)
            ),
        })?;

    // The values the stack publishes are the ones that service reports for the resource it just
    // created: reading them back is also what establishes that the ARN the stack is about to
    // publish is one that service resolves. A resource it does not report right after it
    // answered the create is a FAILED create rather than a created one.
    let reported = read_license_manager_resource(ctx, region, resource_kind, &arn)
        .await?
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "AWS License Manager answered a created resource that its own {} does not report",
                read_operation(resource_kind)
            ),
        })?;
    Ok(Created {
        physical_resource_id: Some(arn.clone()),
        attributes: reported_attributes(resource_kind, &reported, &arn),
    })
}

/// Apply a changed declaration to the License Manager resource the stack created, through the
/// one call of that service that changes a resource of that kind.
///
/// Only a license CONFIGURATION has one: `UpdateLicenseConfiguration` takes its ARN together
/// with a new name, description, count, count limit, rule list, product information and
/// discovery setting, so a declaration restating any of those reaches the configuration rather
/// than replacing it. A license and a grant are changed by cutting a new VERSION of the record,
/// which this emulator does not serve yet, so `None` reports that nothing was asked of that
/// service and the deployment reports the change as not applied.
pub(super) async fn update_license_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    if resource_kind != Resource::LicenseConfiguration {
        return Ok(None);
    }
    let arn = resource.physical_resource_id.clone();
    let mut request = Map::new();
    request.insert(
        LICENSE_CONFIGURATION_ARN_MEMBER.to_string(),
        Value::String(arn.clone()),
    );
    for property in UPDATE_LICENSE_CONFIGURATION_MEMBERS {
        if let Some(value) = declared.get(*property) {
            request.insert((*property).to_string(), declared_member(property, value));
        }
    }
    call_license_manager(
        ctx,
        region,
        UPDATE_LICENSE_CONFIGURATION,
        &Value::Object(request),
    )
    .await?;
    // What the resource now reports is read off that service's own report of it, so the
    // attributes the stack publishes after a change are the ones a client's own read answers.
    let reported = read_license_manager_resource(ctx, region, resource_kind, &arn)
        .await?
        .unwrap_or(Value::Null);
    Ok(Some(Created::attributes(reported_attributes(
        resource_kind,
        &reported,
        &arn,
    ))))
}

/// Bring the tags of the resource a record names to the ones this deployment gives it, through
/// that service's own `TagResource` and `UntagResource`.
///
/// Every one of the three resources is reached the same way — by the ARN that service minted,
/// which is this resource's physical id — and none of the calls that change a resource that
/// already exists carries a tag member, so this is where the set each is to end up carrying is
/// reconciled.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all, which is what makes this safe to ask on
/// every deployment; a resource that service no longer holds has no tags to reconcile.
pub(super) async fn retag_license_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let mut addressed = Map::new();
    addressed.insert(
        RESOURCE_ARN_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let answered = match call_license_manager(
        ctx,
        region,
        LIST_TAGS_FOR_RESOURCE,
        &Value::Object(addressed.clone()),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if LICENSE_MANAGER_NOT_HELD.contains(&refusal.code.as_str()) => {
            return Ok(())
        }
        Err(refusal) => return Err(refusal),
    };
    // That read answers the tags as the `[{Key, Value}]` LIST its own `TagResource` takes them
    // in, which is the shape a declaration's own `Tags` property shares ([`declared_tags`]).
    let held = declared_tags(&answered);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        let mut request = addressed.clone();
        request.insert(TAGS_MEMBER.to_string(), tags_as_list(&added, UPPER_CASED_TAG));
        call_license_manager(ctx, region, TAG_RESOURCE, &Value::Object(request)).await?;
    }
    if !removed.is_empty() {
        let mut request = addressed;
        request.insert(TAG_KEYS_MEMBER.to_string(), tag_keys_as_list(&removed));
        call_license_manager(ctx, region, UNTAG_RESOURCE, &Value::Object(request)).await?;
    }
    Ok(())
}

/// Delete the License Manager resource a stack created, by the ARN it was created under — this
/// resource's physical id.
///
/// One that service no longer holds is already in the state the delete asks for, which is what
/// the READ below decides: an ARN that resolves to nothing is the one thing that service's
/// refusal of a read can mean, while a refusal of the DELETE itself is its own — a configuration
/// that still has resources associated with it — and fails the stack operation.
///
/// A license and a grant are VERSIONED records, and each of their deletes requires the version
/// it is removing (`DeleteLicense`'s `SourceVersion`, `DeleteGrant`'s `Version`), so the version
/// that service holds the record at is read off that same report rather than remembered here.
pub(super) async fn delete_license_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let Some(reported) =
        read_license_manager_resource(ctx, region, resource_kind, physical_resource_id).await?
    else {
        return Ok(());
    };
    // A record that survives its own delete is already in the state this delete asks for once
    // that delete has been accepted for it, so nothing is asked of that service a second time.
    if let Some((member, statuses)) = deletion_status(resource_kind) {
        if reported_text(&reported, member).is_some_and(|status| statuses.contains(&status.as_str()))
        {
            return Ok(());
        }
    }
    let mut request = Map::new();
    request.insert(
        identity_member(resource_kind).to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    if let Some(member) = delete_version_member(resource_kind) {
        request.insert(
            member.to_string(),
            Value::String(reported_text(&reported, VERSION_MEMBER).unwrap_or_default()),
        );
    }
    call_license_manager(
        ctx,
        region,
        delete_operation(resource_kind),
        &Value::Object(request),
    )
    .await?;
    Ok(())
}

/// The resource's configuration as that service reports it, for drift detection: its own read of
/// the resource this physical id names, under the properties the type declares those members as.
/// One that service no longer holds was deleted, which is what `None` reports.
///
/// A property the read does not report is not evidence of anything ([`super::drift`]), which is
/// why only the members each read really answers under the declared name are mapped — a
/// license's issuer, for instance, is reported as the issuer DETAILS that service drew rather
/// than as the two members a declaration states.
pub(super) async fn describe_license_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let Some(reported) =
        read_license_manager_resource(ctx, region, resource_kind, physical_resource_id).await?
    else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        &reported,
        drift_members(resource_kind),
    )))
}

/// The SCALAR and list members one read reports under the names the type declares them as, which
/// is part of what a drift read compares the declaration against. Every one of them is the
/// member of the same name.
fn drift_members(resource: Resource) -> &'static [(&'static str, &'static str)] {
    match resource {
        Resource::LicenseConfiguration => &[
            ("Name", "Name"),
            ("Description", "Description"),
            ("LicenseCountingType", "LicenseCountingType"),
            ("LicenseCount", "LicenseCount"),
            ("LicenseCountHardLimit", "LicenseCountHardLimit"),
            ("LicenseRules", "LicenseRules"),
            ("DisassociateWhenNotFound", "DisassociateWhenNotFound"),
        ],
        Resource::License => &[
            ("LicenseName", "LicenseName"),
            ("ProductName", "ProductName"),
            ("ProductSKU", "ProductSKU"),
            ("HomeRegion", "HomeRegion"),
            ("Beneficiary", "Beneficiary"),
            ("Status", "Status"),
        ],
        Resource::Grant => &[
            ("GrantName", "GrantName"),
            ("HomeRegion", "HomeRegion"),
            (LICENSE_ARN_MEMBER, LICENSE_ARN_MEMBER),
        ],
    }
}

/// What that service reports for ONE resource of this family, by the ARN it minted for it, or
/// `None` where it no longer holds one under that ARN — judged on the CODES a read of a resource
/// it does not hold answers ([`LICENSE_MANAGER_NOT_HELD`]) and never on a message that carries
/// the request's own values.
///
/// A license's and a grant's read answer the record inside a member of their own, so the
/// document this returns is the resource itself whichever of the three it is.
async fn read_license_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(
        identity_member(resource_kind).to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    let answered = match call_license_manager(
        ctx,
        region,
        read_operation(resource_kind),
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if LICENSE_MANAGER_NOT_HELD.contains(&refusal.code.as_str()) => {
            return Ok(None)
        }
        Err(refusal) => return Err(refusal),
    };
    Ok(match record_member(resource_kind) {
        Some(member) => answered.get(member).cloned(),
        None => Some(answered),
    })
}

/// The attributes one reported resource gives the stack: the ARN that service minted — this
/// resource's physical id — and, for the two versioned records, the version it holds the record
/// at.
///
/// A value that service reports as nothing — or does not report at all, which is the same
/// statement about a value it has not drawn — is published EMPTY rather than left to the
/// stand-in the naming rules computed: what the type publishes is what that service answers for
/// the resource.
fn reported_attributes(
    resource: Resource,
    reported: &Value,
    arn: &str,
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for published in published_attributes(resource) {
        let value = if *published == identity_member(resource) {
            arn.to_string()
        } else {
            reported_text(reported, published).unwrap_or_default()
        };
        attributes.insert((*published).to_string(), value);
    }
    attributes
}

/// The member one kind's read reports its STATUS under, with the statuses that say the record
/// is already on its way out, or `None` for the kind whose record is REMOVED by its delete.
///
/// A license and a grant are records that survive their own delete — "the record itself is
/// kept", which is what lets the delete answer a status at all — so a stack whose delete is
/// asked for twice must read a record already in one of those statuses as a resource already
/// gone, rather than asking that service to delete it again.
fn deletion_status(resource: Resource) -> Option<(&'static str, &'static [&'static str])> {
    match resource {
        Resource::LicenseConfiguration => None,
        Resource::License => Some((LICENSE_STATUS_MEMBER, DELETION_STATUSES)),
        Resource::Grant => Some((GRANT_STATUS_MEMBER, DELETION_STATUSES)),
    }
}

/// The member a license's read and a grant's read report their status under
/// (`smithy_query(query="shape",shape="License,Grant")`: a license's is `Status`, a grant's is
/// `GrantStatus`). A license CONFIGURATION's own read reports its status under the first of
/// those names too (`smithy_query(query="operation",operation="GetLicenseConfiguration")`).
const LICENSE_STATUS_MEMBER: &str = "Status";
const GRANT_STATUS_MEMBER: &str = "GrantStatus";

/// The statuses either record carries once a delete has been accepted for it: the non-terminal
/// one the delete answers with and the terminal one the clock owes from there, both values of
/// those types' own status enums.
const DELETION_STATUSES: &[&str] = &["PENDING_DELETE", "DELETED"];

/// The member every call about a resource of one kind addresses it by, which is also the member
/// the create and the read answer that identity in.
fn identity_member(resource: Resource) -> &'static str {
    match resource {
        Resource::LicenseConfiguration => LICENSE_CONFIGURATION_ARN_MEMBER,
        Resource::License => LICENSE_ARN_MEMBER,
        Resource::Grant => GRANT_ARN_MEMBER,
    }
}

/// The member one kind's read answers the RECORD under, or `None` for the kind whose read
/// answers its members at the top level.
fn record_member(resource: Resource) -> Option<&'static str> {
    match resource {
        Resource::LicenseConfiguration => None,
        Resource::License => Some(LICENSE_MEMBER),
        Resource::Grant => Some(GRANT_MEMBER),
    }
}

/// The member one kind's DELETE takes the version it is removing as, or `None` for the kind
/// whose record carries no version at all.
fn delete_version_member(resource: Resource) -> Option<&'static str> {
    match resource {
        Resource::LicenseConfiguration => None,
        Resource::License => Some(SOURCE_VERSION_MEMBER),
        Resource::Grant => Some(VERSION_MEMBER),
    }
}

/// The call that creates one resource of this family.
fn create_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::LicenseConfiguration => CREATE_LICENSE_CONFIGURATION,
        Resource::License => CREATE_LICENSE,
        Resource::Grant => CREATE_GRANT,
    }
}

/// The call that reads ONE resource of this family, which is where the identity, the version and
/// the drift report are read from.
fn read_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::LicenseConfiguration => GET_LICENSE_CONFIGURATION,
        Resource::License => GET_LICENSE,
        Resource::Grant => GET_GRANT,
    }
}

/// The call that removes one resource of this family.
fn delete_operation(resource: Resource) -> &'static str {
    match resource {
        Resource::LicenseConfiguration => DELETE_LICENSE_CONFIGURATION,
        Resource::License => DELETE_LICENSE,
        Resource::Grant => DELETE_GRANT,
    }
}

/// Call one operation of that service in process, on the awsJson wire its model publishes.
///
/// NAMED, because that service's SDK words the refused OPERATION into the diagnostic it appends
/// to an exception's message ([`crate::state::provisioning::sdk_diagnostics`]).
async fn call_license_manager(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        LICENSE_MANAGER_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{LICENSE_MANAGER_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type this file registers is BOTH recognised at submit and provisioned, so a
    /// template declaring one is admitted and the stack really creates it.
    #[test]
    fn every_registered_type_is_recognised_and_provisioned() {
        for resource_type in EVERY_LICENSE_MANAGER_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to publish \
                 it, got a type a template may not declare"
            );
            assert!(
                crate::state::template::IMPLEMENTED_RESOURCE_TYPES.contains(resource_type),
                "case {resource_type:?}: expected the catalogue of provisioned types to carry \
                 it, got a declared-only type"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner to own it, got none"
            );
        }
    }

    /// The names a type publishes are exactly the members this family reads off that service's
    /// own report, in the sorted order a resource's attribute map holds them — so the catalogue
    /// the registry serves and the attributes a resource really answers cannot drift apart.
    #[test]
    fn published_attributes_are_sorted() {
        for resource in [
            Resource::LicenseConfiguration,
            Resource::License,
            Resource::Grant,
        ] {
            let published = published_attributes(resource);
            let mut sorted = published.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                published, sorted,
                "case {resource:?}: expected the sorted order a resource's attribute map holds \
                 them in, got {published:?}"
            );
        }
    }

    /// Every member a create sends is a property the type publishes, so nothing reaches that
    /// service that a declaration could not have asked for.
    #[test]
    fn every_create_member_is_a_published_property() {
        for resource in [
            Resource::LicenseConfiguration,
            Resource::License,
            Resource::Grant,
        ] {
            for member in create_members(resource) {
                assert!(
                    published_properties(resource).contains(member),
                    "case {resource:?}/{member:?}: expected a property the type publishes, got a \
                     member no declaration states"
                );
            }
        }
    }

    /// Every member the configuration's update sends is a property that type publishes, and the
    /// one property no update carries is the one a changed declaration REPLACES the
    /// configuration over.
    #[test]
    fn the_update_covers_every_property_but_the_replacement_one() {
        let published = published_properties(Resource::LicenseConfiguration);
        for member in UPDATE_LICENSE_CONFIGURATION_MEMBERS {
            assert!(
                published.contains(member),
                "case {member:?}: expected a property the type publishes, got a member no \
                 declaration states"
            );
        }
        for property in published {
            // The tag set reaches that service through its own tagging surface rather than
            // through the configuration's update, so it is not one of the update's members.
            if *property == TAGS_MEMBER {
                continue;
            }
            let updatable = UPDATE_LICENSE_CONFIGURATION_MEMBERS.contains(property);
            let replaces = LICENSE_CONFIGURATION_REPLACEMENT_PROPERTIES.contains(property);
            assert!(
                updatable != replaces,
                "case {property:?}: expected a property that is either applied in place or \
                 replaces the configuration, got updatable={updatable} replaces={replaces}"
            );
        }
    }

    /// Each ARN is built the way that service builds one: the regional resource carries the
    /// Region the stack is deployed in, and the two GLOBAL records carry none at all.
    #[test]
    fn each_identity_is_built_the_way_that_service_builds_one() {
        let digits = "0".repeat(LICENSE_MANAGER_ID_DIGITS);
        for (case, actual, expected) in [
            (
                "a regional license configuration",
                license_configuration_arn("eu-west-3", &digits),
                format!("arn:aws:license-manager:eu-west-3:000000000000:license-configuration:lic-{digits}"),
            ),
            (
                "a global license",
                license_manager_license_arn(&digits),
                format!("arn:aws:license-manager::000000000000:license:l-{digits}"),
            ),
            (
                "a global grant",
                license_manager_grant_arn(&digits),
                format!("arn:aws:license-manager::000000000000:grant:g-{digits}"),
            ),
        ] {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
