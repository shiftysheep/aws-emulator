// SPDX-License-Identifier: CC0-1.0

//! The AWS SUPPORT AUTHORIZATION SUPPORT PERMIT a stack declares:
//! `AWS::SupportAuthZ::SupportPermit`, created in AWS Support Authorization itself through that
//! service's own `CreateSupportPermit`, read back through `GetSupportPermit` and revoked by
//! `DeleteSupportPermit`.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! ## Why the resource is really created
//!
//! A permit is the authorization a support operator acts under, so a stack that reported one
//! created while nothing created it would publish an ARN resolving to nothing: no permit to
//! read, no tag on it, and no authorization anywhere. `CreateSupportPermit` takes the permit's
//! `name`, the `permit` itself (the actions, the resources and the time conditions), the
//! `signingKeyInfo` it is signed under, an optional `description` and `supportCaseDisplayId`,
//! and its tags — the whole of what the type declares.
//!
//! ## The identity
//!
//! A permit is stored UNDER ITS NAME: `CreateSupportPermit` takes that name as a required
//! member and mints no identifier of its own, and `GetSupportPermit` addresses one by its
//! `supportPermitIdentifier`, "its ARN or name". So the identity CloudFormation holds for the
//! resource — the type's primary identifier, which its `Ref` returns and its `Arn` return value
//! carries ([`super::template::SUPPORTAUTHZ_SUPPORT_PERMIT`]) — is exactly the ARN that service
//! stores the permit under, which `DeleteSupportPermit` then takes as its one identifying
//! member. The ARN the create ANSWERED is still what the resource records, so a create that
//! answered none fails the resource rather than publishing a handle nothing confirmed.
//!
//! ## What the resource publishes
//!
//! The `Arn` beside the `PermitId` it carries, and the `Status` the permit is in and the
//! `CreatedAt` of that service's clock — the last two read off its own answer rather than
//! computed here, exactly as an `AWS::Braket::SpendingLimit`'s `CreatedAt` is
//! ([`super::braket_spending_limits`]).
//!
//! ## What a changed declaration does
//!
//! AWS Support Authorization publishes no update of a permit at all, so every property but the
//! tags is create-only ([`super::template::replacement_properties`]) and a declaration restating
//! one replaces the resource. The tag set a carried-forward permit ends up with is reconciled
//! through that service's own `TagResource`/`UntagResource` ([`retag_support_permit`]), the
//! create's own `tags` member applying only to the permit that call creates.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value: every constraint is that service's own — a name
//! outside the alphabet it publishes, a second permit under a live name, an account already at
//! its permit quota. Each of those refusals is what fails the resource and rolls the stack back,
//! which is what a client calling that service directly would see. (The NAME's own published
//! spelling is judged before provisioning besides, as a property validation of the submitted
//! template — [`crate::state::property_validation`] carries the row.)

use super::*;

/// AWS Support Authorization's signing name, from its model (`sigv4Name: supportauthz`, which is
/// also its `awsService.arnNamespace`). It speaks `restJson1`, so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
pub(super) const SUPPORTAUTHZ_SIGNING_NAME: &str = "supportauthz";

/// The collection `CreateSupportPermit` is bound to (`POST /support-permits`). ONE permit is
/// addressed under it by its identifier (`GET`/`DELETE /support-permits/{…}`), and the tag plane
/// addresses one by the same ARN under its own collection (`/tags/{resourceArn}`).
const SUPPORT_PERMITS_URI: &str = "/support-permits";
const TAGS_URI: &str = "/tags";

/// The operations this module calls, as AWS Support Authorization's own model names them.
const CREATE_SUPPORT_PERMIT: &str = "CreateSupportPermit";
const GET_SUPPORT_PERMIT: &str = "GetSupportPermit";
const DELETE_SUPPORT_PERMIT: &str = "DeleteSupportPermit";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for a permit it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of its read, its delete and its tag plane),
/// judged on the CODE and never on a message that carries the request's own values.
const SUPPORTAUTHZ_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The properties the type declares, each the member of the same name with a lower-cased initial
/// on that service's own wire.
const NAME_PROPERTY: &str = "Name";
const DESCRIPTION_PROPERTY: &str = "Description";
const PERMIT_PROPERTY: &str = "Permit";
const SIGNING_KEY_INFO_PROPERTY: &str = "SigningKeyInfo";
const SUPPORT_CASE_DISPLAY_ID_PROPERTY: &str = "SupportCaseDisplayId";
const TAGS_PROPERTY: &str = "Tags";

/// Every property of the type this arm carries onto the owning API, so a declaration stating one
/// outside the set is REFUSED rather than reported as created without it.
const MAPPED_PROPERTIES: &[&str] = &[
    DESCRIPTION_PROPERTY,
    NAME_PROPERTY,
    PERMIT_PROPERTY,
    SIGNING_KEY_INFO_PROPERTY,
    SUPPORT_CASE_DISPLAY_ID_PROPERTY,
    TAGS_PROPERTY,
];

/// The three SCALAR properties, which the create takes as the member of the same name with a
/// lower-cased initial.
const CREATE_MEMBERS: &[(&str, &str)] = &[
    (NAME_PROPERTY, "name"),
    (DESCRIPTION_PROPERTY, "description"),
    (SUPPORT_CASE_DISPLAY_ID_PROPERTY, "supportCaseDisplayId"),
];

/// The two STRUCTURED properties and the members they travel as: the permit itself and the
/// signing key it is signed under. Each is the same document with every member's initial
/// lower-cased ([`camel_cased`]) — including the `allActions` / `allResourcesInRegion` members
/// whose target is the Smithy prelude `Unit`, which a template states as the empty object the
/// wire carries.
const PERMIT_MEMBER: &str = "permit";
const SIGNING_KEY_INFO_MEMBER: &str = "signingKeyInfo";

/// The member of a permit carrying its time window, and the two members ONE such condition is a
/// union of: each targets a `Timestamp`, which that `restJson1` wire carries as the seconds since
/// the epoch while a template states an ISO-8601 instant ([`epoch_seconds`]).
const CONDITIONS_MEMBER: &str = "conditions";
const CONDITION_MEMBERS: &[&str] = &["allowAfter", "allowBefore"];

/// The member the create and `TagResource` take their tag map in, which is also the member
/// `ListTagsForResource` answers a permit's tags in.
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` the create carries, and how many characters the token this
/// provisioner sends has.
///
/// Derived from the resource's own computed physical id — a function of the stack and the
/// resource's logical id — so the same declaration of the same stack asks for the same permit
/// rather than a second one. DERIVED rather than sent as that id: the member is `@length(1, 128)`
/// over `^[!-~]+$`, which a 512-character ARN is outside.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The members a created or read permit answers the values the type publishes as attributes in:
/// the ARN that service stored it under, the name inside that ARN, the status it is in and the
/// instant it was created at.
const ARN_MEMBER: &str = "arn";
const NAME_MEMBER: &str = "name";
const STATUS_MEMBER: &str = "status";
const CREATED_AT_MEMBER: &str = "createdAt";

/// The members a read of a permit reports under the properties the type declares them as, for
/// drift detection.
///
/// The two STRUCTURED properties are not among them: that service reports the permit and the
/// signing key under its own member spelling, and each is a union whose selected member a
/// template states with an upper-cased initial — so comparing either document against the
/// declaration would report a difference the template cannot express, and a property the actual
/// document does not carry is not evidence of anything ([`super::drift`]). Its `Tags` are
/// reconciled by [`retag_support_permit`] instead.
const REPORTED_PROPERTIES: &[(&str, &str)] = &[
    (DESCRIPTION_PROPERTY, "description"),
    (NAME_PROPERTY, NAME_MEMBER),
    (SUPPORT_CASE_DISPLAY_ID_PROPERTY, "supportCaseDisplayId"),
];

/// Create the support permit an `AWS::SupportAuthZ::SupportPermit` declares, in AWS Support
/// Authorization itself — so a client that deployed the stack reads the permit back through that
/// service's own `GetSupportPermit` for the ARN the stack published, finds it in
/// `ListSupportPermits` and reads its tags through `ListTagsForResource`.
///
/// The declaration IS the request: the three scalar properties are the create's own members with
/// a lower-cased initial, the permit and the signing key are the same documents re-cased, and the
/// declared tags travel beside the ones CloudFormation gives the resource ([`tags_of`]) as the
/// tag MAP that call takes.
pub(super) async fn create_support_permit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, MAPPED_PROPERTIES)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, CREATE_MEMBERS, &mut request);
    if let Some(permit) = properties.get(PERMIT_PROPERTY) {
        request.insert(PERMIT_MEMBER.to_string(), permit_member(permit)?);
    }
    if let Some(signing_key) = properties.get(SIGNING_KEY_INFO_PROPERTY) {
        request.insert(
            SIGNING_KEY_INFO_MEMBER.to_string(),
            camel_cased(signing_key, 0)?,
        );
    }
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(crate::state::stable_identifier_digits(
            &resource.physical_resource_id,
            CLIENT_TOKEN_CHARS,
        )),
    );
    let answered = call_rest_json_named(
        ctx,
        SUPPORTAUTHZ_SIGNING_NAME,
        region,
        CREATE_SUPPORT_PERMIT,
        "POST",
        SUPPORT_PERMITS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(arn) = reported_text(&answered, ARN_MEMBER) else {
        // The create answered 2xx without the ARN its output REQUIRES. Nothing addresses a
        // permit by an identity nothing confirmed, so this is reported as a failure rather than
        // recorded as a resource whose handle was only computed here.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_SUPPORT_PERMIT} answered no {ARN_MEMBER}"),
        });
    };
    let mut attributes = reported_attributes_of(&answered);
    attributes.insert(
        template::SUPPORTAUTHZ_SUPPORT_PERMIT_ARN_ATTRIBUTE.to_string(),
        arn.clone(),
    );
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Bring the tags of the permit a resource record names to the ones this deployment gives it,
/// through that service's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment
/// no longer gives the resource and is removed, and one in it with another value is re-valued.
/// Where the two already agree nothing is called at all, which is what makes this safe to ask on
/// every deployment; a permit that service no longer holds has no tags to reconcile.
pub(super) async fn retag_support_permit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let uri = tags_uri(&resource.physical_resource_id);
    let answered = match call_rest_json_named(
        ctx,
        SUPPORTAUTHZ_SIGNING_NAME,
        region,
        LIST_TAGS_FOR_RESOURCE,
        "GET",
        &uri,
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == SUPPORTAUTHZ_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    // That read answers the tags as a MAP of key to value, which is the shape its own
    // `TagResource` takes them in too.
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let (added, removed) = tag_delta(&held, &tags_of(declared, propagated));
    if !added.is_empty() {
        call_rest_json_named(
            ctx,
            SUPPORTAUTHZ_SIGNING_NAME,
            region,
            TAG_RESOURCE,
            "POST",
            &uri,
            Some(&Value::Object(
                [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                    .into_iter()
                    .collect(),
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `tagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once per
        // key rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_rest_json_named(
            ctx,
            SUPPORTAUTHZ_SIGNING_NAME,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &format!("{uri}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Revoke the support permit a stack created, by the ARN it was created under — this resource's
/// physical id, which is the one form that delete's own `supportPermitIdentifier` takes. A permit
/// that service no longer holds (its modelled `ResourceNotFoundException`) is already in the
/// state the delete asks for.
pub(super) async fn delete_support_permit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        SUPPORTAUTHZ_SIGNING_NAME,
        region,
        DELETE_SUPPORT_PERMIT,
        "DELETE",
        &support_permit_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SUPPORTAUTHZ_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The permit's configuration as AWS Support Authorization reports it, for drift detection: its
/// own `GetSupportPermit`, which reports the permit under the identifier it is addressed by. A
/// permit that service no longer holds (its modelled `ResourceNotFoundException`) was deleted,
/// which is what `None` reports.
pub(super) async fn describe_support_permit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = match call_rest_json_named(
        ctx,
        SUPPORTAUTHZ_SIGNING_NAME,
        region,
        GET_SUPPORT_PERMIT,
        "GET",
        &support_permit_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == SUPPORTAUTHZ_RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let mut actual = Map::new();
    for (property, member) in REPORTED_PROPERTIES {
        if let Some(value) = answered.get(*member).filter(|value| !value.is_null()) {
            actual.insert((*property).to_string(), value.clone());
        }
    }
    Ok(Some(Value::Object(actual)))
}

/// One declared `Permit` as the member the create takes it as: the same document re-cased
/// ([`camel_cased`] lower-cases each member's initial, so `Actions` is `actions`), with each
/// time condition's INSTANT put onto the wire in the form that member is carried in.
///
/// A template states an instant as ISO-8601 text while a `Condition`'s members are `Timestamp`s
/// with no `@timestampFormat` of their own, which that `restJson1` wire carries as the seconds
/// since the epoch — so a declared instant is converted ([`epoch_seconds`]). A value that is not
/// such text travels as it came, so a template that already states the seconds reaches that
/// member unchanged and anything else is refused by that operation's own validation rather than
/// silently dropped here.
fn permit_member(declared: &Value) -> Result<Value, Refusal> {
    let Value::Object(mut members) = camel_cased(declared, 0)? else {
        // A declaration that is not an object states no member of the permit; the owning
        // operation's own validation is what refuses it.
        return camel_cased(declared, 0);
    };
    if let Some(Value::Array(conditions)) = members.get(CONDITIONS_MEMBER).cloned() {
        let converted = conditions.into_iter().map(as_instants).collect();
        members.insert(CONDITIONS_MEMBER.to_string(), Value::Array(converted));
    }
    Ok(Value::Object(members))
}

/// One time condition with each of its two possible members read as the instant it carries.
fn as_instants(condition: Value) -> Value {
    let Value::Object(mut members) = condition else {
        return condition;
    };
    for member in CONDITION_MEMBERS {
        let Some(declared) = members.get(*member).and_then(Value::as_str) else {
            continue;
        };
        if let Some(seconds) = epoch_seconds(declared) {
            members.insert((*member).to_string(), seconds);
        }
    }
    Value::Object(members)
}

/// The attributes one answered permit gives the resource beside its ARN: the identifier that ARN
/// carries, the status AWS Support Authorization reports the permit in and the instant of its own
/// clock it recorded. A member the answer does not carry contributes no attribute, so the
/// resource keeps what the naming rules computed rather than taking an empty value.
fn reported_attributes_of(answered: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    if let Some(name) = reported_text(answered, NAME_MEMBER) {
        attributes.insert(
            template::SUPPORTAUTHZ_SUPPORT_PERMIT_ID_ATTRIBUTE.to_string(),
            name,
        );
    }
    if let Some(status) = reported_text(answered, STATUS_MEMBER) {
        attributes.insert(
            template::SUPPORTAUTHZ_SUPPORT_PERMIT_STATUS_ATTRIBUTE.to_string(),
            status,
        );
    }
    if let Some(created_at) = answered.get(CREATED_AT_MEMBER).and_then(instant_text) {
        attributes.insert(
            template::SUPPORTAUTHZ_SUPPORT_PERMIT_CREATED_AT_ATTRIBUTE.to_string(),
            created_at,
        );
    }
    attributes
}

/// The URI ONE support permit is addressed at: the collection, then the identifier
/// `@httpLabel` escaped as a single path segment ([`percent_encoded`]) so an ARN's own `:` and
/// `/` address one permit rather than another path.
fn support_permit_uri(identifier: &str) -> String {
    format!("{SUPPORT_PERMITS_URI}/{}", percent_encoded(identifier))
}

/// The URI the tags of ONE resource of that service are addressed at: its own collection and the
/// `resourceArn` label escaped the same way.
fn tags_uri(resource_arn: &str) -> String {
    format!("{TAGS_URI}/{}", percent_encoded(resource_arn))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this file provisions is a type a template may DECLARE: a provisioned type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms above.
    #[test]
    fn the_support_permit_type_is_recognized_and_provisioned() {
        let resource_type = crate::state::template::SUPPORTAUTHZ_SUPPORT_PERMIT;
        assert!(
            crate::state::resource_types::is_recognized(resource_type),
            "case {resource_type:?}: expected the catalogue of recognised types to carry it, it \
             does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(resource_type).is_some(),
            "case {resource_type:?}: expected a provisioner, got none"
        );
    }

    /// RULE: a declared `Permit` reaches `CreateSupportPermit` as that call's own `permit`
    /// member — every member's initial lower-cased — with each time condition's instant in the
    /// form the member is carried in on that wire (the seconds since the epoch, that protocol's
    /// default for a `Timestamp` carrying no `@timestampFormat`).
    #[test]
    fn a_declared_permit_reaches_the_create_as_its_own_member() {
        // (the case, the declared `Permit`, the member document it travels as)
        let rows: &[(&str, Value, Value)] = &[
            (
                "all actions over all resources in the Region",
                ::serde_json::json!({
                    "Actions": { "AllActions": {} },
                    "Resources": { "AllResourcesInRegion": {} },
                }),
                ::serde_json::json!({
                    "actions": { "allActions": {} },
                    "resources": { "allResourcesInRegion": {} },
                }),
            ),
            (
                "named actions over named resources",
                ::serde_json::json!({
                    "Actions": { "Actions": ["s3:GetObject", "kms:Sign"] },
                    "Resources": { "Resources": ["arn:aws:s3:::a-bucket"] },
                }),
                ::serde_json::json!({
                    "actions": { "actions": ["s3:GetObject", "kms:Sign"] },
                    "resources": { "resources": ["arn:aws:s3:::a-bucket"] },
                }),
            ),
            (
                "a window closing at a declared instant",
                ::serde_json::json!({
                    "Actions": { "AllActions": {} },
                    "Resources": { "AllResourcesInRegion": {} },
                    "Conditions": [{ "AllowBefore": "2031-02-03T04:05:06Z" }],
                }),
                ::serde_json::json!({
                    "actions": { "allActions": {} },
                    "resources": { "allResourcesInRegion": {} },
                    "conditions": [{ "allowBefore": 1_927_857_906.0 }],
                }),
            ),
            (
                "a window opening and closing at declared instants",
                ::serde_json::json!({
                    "Actions": { "AllActions": {} },
                    "Resources": { "AllResourcesInRegion": {} },
                    "Conditions": [
                        { "AllowAfter": "1970-01-01T00:00:10Z" },
                        { "AllowBefore": "1970-01-01T00:01:00Z" },
                    ],
                }),
                ::serde_json::json!({
                    "actions": { "allActions": {} },
                    "resources": { "allResourcesInRegion": {} },
                    "conditions": [{ "allowAfter": 10.0 }, { "allowBefore": 60.0 }],
                }),
            ),
            (
                "a window already stated as the seconds that member carries",
                ::serde_json::json!({
                    "Actions": { "AllActions": {} },
                    "Resources": { "AllResourcesInRegion": {} },
                    "Conditions": [{ "AllowBefore": 1_927_857_906 }],
                }),
                ::serde_json::json!({
                    "actions": { "allActions": {} },
                    "resources": { "allResourcesInRegion": {} },
                    "conditions": [{ "allowBefore": 1_927_857_906 }],
                }),
            ),
        ];
        for (case, declared, expected) in rows {
            let actual = permit_member(declared)
                .expect("a declared permit is carried onto the create");
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the member document {expected:?}, got {actual:?}"
            );
        }
    }
}
