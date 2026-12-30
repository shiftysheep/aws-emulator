// SPDX-License-Identifier: CC0-1.0

//! `AWS::IdentityStore::Group` and `AWS::IdentityStore::GroupMembership`: the IAM Identity
//! Center identity-store group a stack declares and the membership that puts a member in one,
//! created in the identity store itself.
//!
//! This is the per-type half of provisioning for two resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives in
//! its own module beside [`super::cognito_user_pool`] for the reason that module records — the
//! catalogue file is far past the length a change to this repository may touch — and is reached
//! through the same seam ([`super::Owner`]).
//!
//! ## Why the resources are really created
//!
//! Both are addressed by an identifier the identity store MINTS, and by nothing else:
//! `CreateGroup` answers the `GroupId` it drew and `CreateGroupMembership` the `MembershipId`
//! it drew, each an 8-4-4-4-12 hexadecimal value (`ResourceId`:
//! `^(arn:aws[a-z-]*:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-…`).
//! Neither type declares a name the identity store would know the resource by — a group's
//! `DisplayName` is what it is CALLED, and the API resolves it to an id through its own
//! `GetGroupId` — so a stack that reported either created while nothing created it publishes a
//! handle no call of that service admits: feeding it to `DescribeGroup` is refused, no
//! membership can be put in the group, and the stack's own deletion has nothing to delete.
//!
//! ## What each type's identity is
//!
//! The primary identifier of either type is COMPOSITE: the identifier the store minted together
//! with the store it was minted in — a group's `GroupId` and `IdentityStoreId`, a membership's
//! `MembershipId` and `IdentityStoreId` — because neither identifier names a resource on its own
//! (every call of that API takes the store beside it). So what `Ref` returns, and the resource's
//! physical id, is that pair joined with
//! [`crate::state::template::COMPOSITE_IDENTITY_SEPARATOR`]
//! ([`identity`]), while the type's one published `Fn::GetAtt` attribute is the BARE identifier
//! the store minted. The calls below address the resource by that bare half ([`addressed`]).
//!
//! ## The properties
//!
//! Each type's properties are its create's own members under the same names: a group's
//! `IdentityStoreId`, `DisplayName` and `Description`, and a membership's `IdentityStoreId`,
//! `GroupId` and `MemberId` — the last being the union that API takes a member's identity as
//! (`MemberId$UserId`), which a template spells with the same member name. A declaration
//! missing one its type REQUIRES is refused naming that property rather than sent without it
//! ([`declared_text`]), and a declared property no call here carries is refused rather than
//! dropped ([`refuse_unapplied_properties`]): a resource reported created with less than its
//! declaration asked for is the shallow success these arms exist to avoid.
//!
//! A GROUP takes its two describable attributes anew through that API's own `UpdateGroup`,
//! whose `Operations` state one attribute path each; everything else, and every property of a
//! MEMBERSHIP, is create-only and replaces the resource instead.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{call_json_rpc_named, Created, Readiness, Refusal, Removal, AWS_JSON_1_1};
use crate::state::StoredResource;

/// The resource types this module provisions. Visible to the rest of this service's state
/// because more than one module answers about them: the identity in force is the one the
/// identity store minted, the return-value catalogue publishes each type's one attribute, and
/// the replacement rules name the properties a resource of one cannot take anew.
pub(in crate::state) const IDENTITYSTORE_GROUP: &str = "AWS::IdentityStore::Group";
/// See [`IDENTITYSTORE_GROUP`].
pub(in crate::state) const IDENTITYSTORE_GROUP_MEMBERSHIP: &str =
    "AWS::IdentityStore::GroupMembership";

/// The one `Fn::GetAtt` attribute each type publishes, which carries the identifier the store
/// minted — the first half of the pair that type's `Ref` returns.
pub(in crate::state) const GROUP_ID_ATTRIBUTE: &str = "GroupId";
/// See [`GROUP_ID_ATTRIBUTE`].
pub(in crate::state) const MEMBERSHIP_ID_ATTRIBUTE: &str = "MembershipId";

/// Every `Fn::GetAtt` attribute an [`IDENTITYSTORE_GROUP`] publishes, which is the single value
/// its own "Return values" section names beside the `Ref` that carries the same string.
pub(in crate::state) const IDENTITYSTORE_GROUP_ATTRIBUTES: &[&str] = &[GROUP_ID_ATTRIBUTE];
/// See [`IDENTITYSTORE_GROUP_ATTRIBUTES`].
pub(in crate::state) const IDENTITYSTORE_GROUP_MEMBERSHIP_ATTRIBUTES: &[&str] =
    &[MEMBERSHIP_ID_ATTRIBUTE];

/// The properties either type's COMPOSITE primary identifier is made of, in the order they are
/// joined in: the identifier the store minted, then the store it was minted in.
pub(in crate::state) const IDENTITYSTORE_GROUP_IDENTITY: &[&str] =
    &[GROUP_ID_ATTRIBUTE, IDENTITY_STORE_ID];
/// See [`IDENTITYSTORE_GROUP_IDENTITY`].
pub(in crate::state) const IDENTITYSTORE_GROUP_MEMBERSHIP_IDENTITY: &[&str] =
    &[MEMBERSHIP_ID_ATTRIBUTE, IDENTITY_STORE_ID];

/// The identity store's signing name, which is what routes an in-process call to its own
/// handlers, and the service shape an awsJson `X-Amz-Target` names an operation under (that
/// model's `sigv4Name: identitystore` and service shape `AWSIdentityStore`,
/// `smithy_query(query="service_info")`). It speaks `awsJson1_1`.
///
/// The signing name is visible to the rest of this service's state because the SDK diagnostic a
/// refused call carries is keyed by it ([`crate::state::provisioning::sdk_diagnostic`]).
pub(in crate::state) const IDENTITYSTORE_SIGNING_NAME: &str = "identitystore";
const IDENTITYSTORE_TARGET_PREFIX: &str = "AWSIdentityStore";

/// The operations this module calls, as that API's own model names them.
const CREATE_GROUP: &str = "CreateGroup";
const UPDATE_GROUP: &str = "UpdateGroup";
const DELETE_GROUP: &str = "DeleteGroup";
const DESCRIBE_GROUP: &str = "DescribeGroup";
const CREATE_GROUP_MEMBERSHIP: &str = "CreateGroupMembership";
const DELETE_GROUP_MEMBERSHIP: &str = "DeleteGroupMembership";
const DESCRIBE_GROUP_MEMBERSHIP: &str = "DescribeGroupMembership";

/// The property every declaration of either type names its identity store in, which is also the
/// member every call of that API takes it as — one spelling on both sides.
const IDENTITY_STORE_ID: &str = "IdentityStoreId";

/// The two attributes of a group a declaration states and `UpdateGroup` takes anew, spelled as
/// the type publishes them.
const DISPLAY_NAME: &str = "DisplayName";
const DESCRIPTION: &str = "Description";

/// The attribute PATHS `UpdateGroup` names those two attributes by: the `Group` member's name
/// in the lower-camel spelling that API's attribute paths use
/// (`smithy_query(query="shape",shape="AttributeOperation")` — `AttributePath` "supports
/// JMESPath", and the group attributes it may name are `displayName` and `description`).
const DISPLAY_NAME_PATH: &str = "displayName";
const DESCRIPTION_PATH: &str = "description";

/// The members `UpdateGroup` takes its change list, and one change, under.
const OPERATIONS_MEMBER: &str = "Operations";
const ATTRIBUTE_PATH_MEMBER: &str = "AttributePath";
const ATTRIBUTE_VALUE_MEMBER: &str = "AttributeValue";

/// The property a membership names the group it is in, and the one it names its member by —
/// each the member of `CreateGroupMembership` under the same name.
const GROUP_ID_PROPERTY: &str = "GroupId";
const MEMBER_ID_PROPERTY: &str = "MemberId";

/// Every property `AWS::IdentityStore::Group` publishes, which are `CreateGroup`'s own members
/// under the same names.
const GROUP_PROPERTIES: &[&str] = &[DESCRIPTION, DISPLAY_NAME, IDENTITY_STORE_ID];

/// Every property `AWS::IdentityStore::GroupMembership` publishes, which are
/// `CreateGroupMembership`'s own members under the same names.
const MEMBERSHIP_PROPERTIES: &[&str] = &[GROUP_ID_PROPERTY, IDENTITY_STORE_ID, MEMBER_ID_PROPERTY];

/// The error code the identity store answers for a group or a membership it does not hold
/// (`ResourceNotFoundException`, the modelled not-found of its reads and deletes), which is
/// what says a delete has nothing left to remove. Judged on the CODE and never on a message
/// carrying the request's own values.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code that API answers for a request that "would violate an existing uniqueness
/// claim in the identity store" — the display name a group is claimed under being the claim
/// either create can violate.
///
/// Visible to the rest of this service's state because the PROVIDER of these types maps it:
/// a uniqueness claim already held is a resource that ALREADY EXISTS, which is the class this
/// provider files that refusal under ([`crate::state::provisioning::Owner::handler_error_class`])
/// and words it in ([`crate::state::provisioning::Owner::handler_message`]).
pub(in crate::state) const CONFLICT: &str = "ConflictException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the same
/// one every other arm of this layer uses for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a refusal carries for a declaration that states none of a required property, or for
/// an answer that identifies nothing.
const MISSING_PROPERTY: &str = "InvalidRequest";

/// Which of the two types one resource is.
///
/// Visible to the whole of this service's state module because it travels with
/// [`super::Owner`]: the algorithm resolves a type's owner once and passes it back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::IdentityStore::Group`.
    Group,
    /// `AWS::IdentityStore::GroupMembership`.
    GroupMembership,
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(super) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        IDENTITYSTORE_GROUP => Some(Kind::Group),
        IDENTITYSTORE_GROUP_MEMBERSHIP => Some(Kind::GroupMembership),
        _ => None,
    }
}

/// The type name one kind is, which is what a provider's own report about the resource names
/// ([`crate::state::provisioning::Owner::handler_message`]).
pub(in crate::state) fn resource_type_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Group => IDENTITYSTORE_GROUP,
        Kind::GroupMembership => IDENTITYSTORE_GROUP_MEMBERSHIP,
    }
}

/// The physical resource id of one of these resources: the identifier the store minted and the
/// store it was minted in, joined as CloudFormation joins the parts of a composite identifier.
///
/// Built here, beside the arms that provision these types, so the stand-in the naming rules
/// compute and the identity a create really answers are the same shape.
pub(in crate::state) fn identity(identifier: &str, identity_store_id: &str) -> String {
    format!(
        "{identifier}{}{identity_store_id}",
        crate::state::template::COMPOSITE_IDENTITY_SEPARATOR
    )
}

/// Create the resource one of the two declarations asks for, in the identity store itself — so a
/// client that deployed the stack can pass `!Ref <resource>` straight to that API, and the
/// handle the stack publishes is the one it answered with.
///
/// The identity the store minted REPLACES the stand-in the naming rules computed: it is what
/// `Ref` and the type's one attribute resolve to, and what every call of that API on the
/// resource takes.
///
/// `Err` is that service's own refusal — a display name the store already holds a group under,
/// a store it does not hold, a group or a user the membership names and it has no record of —
/// which is what the resource fails with.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, &resource.resource_type, kind)?;
    match kind {
        Kind::Group => create_group(ctx, region, resource).await,
        Kind::GroupMembership => create_group_membership(ctx, region, resource).await,
    }
}

/// Create the group an `AWS::IdentityStore::Group` declares.
///
/// `DisplayName` is required by the type, so a declaration stating none is refused naming it
/// rather than sent as a create that would make a group nothing calls it anything; the optional
/// `Description` travels only when the declaration states one.
async fn create_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        IDENTITY_STORE_ID.to_string(),
        Value::String(declared_text(resource, IDENTITY_STORE_ID)?),
    );
    request.insert(
        DISPLAY_NAME.to_string(),
        Value::String(declared_text(resource, DISPLAY_NAME)?),
    );
    if let Some(description) = stated(&resource.properties, DESCRIPTION) {
        request.insert(DESCRIPTION.to_string(), description.clone());
    }
    let answered = call(ctx, region, CREATE_GROUP, &Value::Object(request)).await?;
    let group_id = answered_identifier(&answered, GROUP_ID_ATTRIBUTE, CREATE_GROUP)?;
    identified(resource, GROUP_ID_ATTRIBUTE, group_id)
}

/// Create the membership an `AWS::IdentityStore::GroupMembership` declares.
///
/// Every property of the type is a required member of that create: the store, the group the
/// membership is in and the member it puts in it. `MemberId` is the union that API takes a
/// member's identity as and the template spells its member under the same name, so the declared
/// document travels as written.
async fn create_group_membership(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    for property in [IDENTITY_STORE_ID, GROUP_ID_PROPERTY] {
        request.insert(
            property.to_string(),
            Value::String(declared_text(resource, property)?),
        );
    }
    let member = stated(&resource.properties, MEMBER_ID_PROPERTY).ok_or_else(|| Refusal {
        code: MISSING_PROPERTY.to_string(),
        message: format!("{} declares no {MEMBER_ID_PROPERTY}", resource.resource_type),
    })?;
    request.insert(MEMBER_ID_PROPERTY.to_string(), member.clone());
    let answered = call(
        ctx,
        region,
        CREATE_GROUP_MEMBERSHIP,
        &Value::Object(request),
    )
    .await?;
    let membership_id = answered_identifier(
        &answered,
        MEMBERSHIP_ID_ATTRIBUTE,
        CREATE_GROUP_MEMBERSHIP,
    )?;
    identified(resource, MEMBERSHIP_ID_ATTRIBUTE, membership_id)
}

/// What a create that minted the resource's identity answered: the identifier is the one
/// attribute its type publishes, and the resource's physical id is that identifier joined to the
/// store it was minted in ([`identity`]).
fn identified(
    resource: &StoredResource,
    attribute: &str,
    identifier: String,
) -> Result<Created, Refusal> {
    let identity_store_id = declared_text(resource, IDENTITY_STORE_ID)?;
    let mut attributes = BTreeMap::new();
    attributes.insert(attribute.to_string(), identifier.clone());
    Ok(Created {
        physical_resource_id: Some(identity(&identifier, &identity_store_id)),
        attributes,
    })
}

/// Whether the identity store reports the created resource ready.
///
/// Both creates answer the resource as it exists — that API reports no status for a group or a
/// membership at all, and a `DescribeGroup` issued straight after a create answers the group —
/// so neither waits for anything.
pub(super) fn readiness() -> Readiness {
    Readiness::Ready
}

/// The attributes the identity store publishes for a resource it now reports up: none beyond
/// what the create already answered, which is each type's single published identifier.
pub(super) fn ready_attributes() -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// Whether the identity store has finished removing a deleted resource.
///
/// Each delete takes the resource away as it answers — a read of the handle then answers that
/// API's own not-found — so neither waits for anything.
pub(super) fn removal() -> Removal {
    Removal::Gone
}

/// Apply a CHANGED declaration to the resource the stack already has, through the call the
/// identity store publishes for changing it — so the resource keeps the identifier that store
/// minted and nothing is replaced.
///
/// A GROUP takes its `DisplayName` and its `Description` anew: "Updates the specified group
/// metadata and attributes", through the `Operations` that call states one attribute path each.
/// `Ok(None)` is a change no call of that API can make, which is reported as not applied rather
/// than as a success that dropped the caller's change: a MEMBERSHIP is the binding its three
/// properties name and that API publishes no update of one, so a changed declaration replaces
/// it instead.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    // The DECLARED document, not the record's: by the time this is reached the resource carries
    // the properties it was CREATED with, so a property the new declaration introduces is only
    // in `declared`.
    refuse_unapplied_properties(declared, &resource.resource_type, kind)?;
    if kind == Kind::GroupMembership {
        return Ok(None);
    }
    let restated = StoredResource {
        properties: declared.clone(),
        ..resource.clone()
    };
    // `DisplayName` is required by the type, so the update restates the declared one; a
    // declaration that states none is refused naming it rather than applied as a removal that
    // would leave the group with no name at all. `Description` is optional: a declaration that
    // states one replaces it, and one that states none asks for the attribute to be REMOVED,
    // which is the operation that carries no value ("This operation might add, replace, or
    // remove an attribute").
    let operations = vec![
        attribute_operation(
            DISPLAY_NAME_PATH,
            Some(&Value::String(declared_text(&restated, DISPLAY_NAME)?)),
        ),
        attribute_operation(DESCRIPTION_PATH, stated(declared, DESCRIPTION)),
    ];
    let mut request = Map::new();
    let (group_id, identity_store_id) = addressed_parts(resource)?;
    request.insert(
        IDENTITY_STORE_ID.to_string(),
        Value::String(identity_store_id),
    );
    request.insert(GROUP_ID_PROPERTY.to_string(), Value::String(group_id));
    request.insert(OPERATIONS_MEMBER.to_string(), Value::Array(operations));
    call(ctx, region, UPDATE_GROUP, &Value::Object(request)).await?;
    // The group keeps the identifier and the attribute its create published, so the update
    // reports neither anew.
    Ok(Some(Created::default()))
}

/// One entry of `UpdateGroup`'s change list: the attribute path, and the value it is to take —
/// an entry carrying NO value being the removal of that attribute.
fn attribute_operation(path: &str, value: Option<&Value>) -> Value {
    let mut operation = Map::new();
    operation.insert(
        ATTRIBUTE_PATH_MEMBER.to_string(),
        Value::String(path.to_string()),
    );
    if let Some(value) = value {
        operation.insert(ATTRIBUTE_VALUE_MEMBER.to_string(), value.clone());
    }
    Value::Object(operation)
}

/// Delete the resource a stack created, addressed by the identifier the identity store minted
/// for it beside the store the declaration names.
///
/// A resource that store no longer holds is already in the state the delete asks for, judged on
/// the one not-found CODE its deletes answer and never on a message.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (operation, identifier_member) = match kind {
        Kind::Group => (DELETE_GROUP, GROUP_ID_ATTRIBUTE),
        Kind::GroupMembership => (DELETE_GROUP_MEMBERSHIP, MEMBERSHIP_ID_ATTRIBUTE),
    };
    let request = addressed(resource, identifier_member)?;
    match call(ctx, region, operation, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as the identity store reports it, for drift detection.
///
/// Each read answers the resource's own properties under the names the type publishes them
/// under, so the answer maps onto the property vocabulary by taking the members the type
/// declares ([`reported_configuration`]). A resource that store no longer holds was deleted,
/// which is what `None` says ([`super::ActualConfiguration::read`]).
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (operation, identifier_member) = match kind {
        Kind::Group => (DESCRIBE_GROUP, GROUP_ID_ATTRIBUTE),
        Kind::GroupMembership => (DESCRIBE_GROUP_MEMBERSHIP, MEMBERSHIP_ID_ATTRIBUTE),
    };
    let request = addressed(resource, identifier_member)?;
    match call(ctx, region, operation, &request).await {
        Ok(answered) => Ok(Some(reported_configuration(kind, &answered))),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The request that addresses ONE of these resources: the store the pair names, and the
/// identifier the create answered under the member that call takes it as.
fn addressed(resource: &StoredResource, identifier_member: &str) -> Result<Value, Refusal> {
    let (identifier, identity_store_id) = addressed_parts(resource)?;
    let mut request = Map::new();
    request.insert(
        IDENTITY_STORE_ID.to_string(),
        Value::String(identity_store_id),
    );
    request.insert(identifier_member.to_string(), Value::String(identifier));
    Ok(Value::Object(request))
}

/// The two halves of the resource's physical id: the identifier the identity store minted, and
/// the store it was minted in ([`identity`]).
///
/// A record whose identity carries no store — one whose create never answered, so the handle is
/// still the stand-in the naming rules computed — falls back to the store its own declaration
/// names, and a declaration naming none is refused naming that property: no call of that API
/// addresses a resource without it.
fn addressed_parts(resource: &StoredResource) -> Result<(String, String), Refusal> {
    let separator = crate::state::template::COMPOSITE_IDENTITY_SEPARATOR;
    if let Some((identifier, identity_store_id)) =
        resource.physical_resource_id.split_once(separator)
    {
        if !identifier.is_empty() && !identity_store_id.is_empty() {
            return Ok((identifier.to_string(), identity_store_id.to_string()));
        }
    }
    Ok((
        resource.physical_resource_id.clone(),
        declared_text(resource, IDENTITY_STORE_ID)?,
    ))
}

/// The declaration the identity store's own read reports back, in the property vocabulary: each
/// property of the type whose member the answer carries, under that property's own name. The
/// two sides spell every one of them identically, so nothing is re-cased.
fn reported_configuration(kind: Kind, read: &Value) -> Value {
    let mut configuration = Map::new();
    for property in reported_properties(kind) {
        if let Some(value) = read.get(*property) {
            configuration.insert((*property).to_string(), value.clone());
        }
    }
    Value::Object(configuration)
}

/// The properties one of these resources' declarations may carry, which are the ones its own
/// create took.
fn reported_properties(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Group => GROUP_PROPERTIES,
        Kind::GroupMembership => MEMBERSHIP_PROPERTIES,
    }
}

/// One call to the identity store on the `awsJson1_1` wire its model declares, named as the
/// operation it is ([`call_json_rpc_named`]) so a refusal a failed resource carries is the one
/// that service's own SDK would raise.
///
/// The refusal travels exactly as that service worded it: its resource providers report its own
/// message ([`super::Owner::handler_message`]), so nothing is added around it here either.
async fn call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        IDENTITYSTORE_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{IDENTITYSTORE_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

/// One property of the declaration whose value states something at all: a property declared as
/// `null` states no value, so it is read as absent rather than as a null member.
fn stated<'a>(properties: &'a Value, property: &str) -> Option<&'a Value> {
    properties.get(property).filter(|value| !value.is_null())
}

/// The text a declaration states for a property every call here REQUIRES.
///
/// A declaration stating none is refused naming that property rather than sent without it: the
/// member is required by the calls that address the resource, so a resource reported created or
/// deleted without it would be one nothing created or deleted.
fn declared_text(resource: &StoredResource, property: &str) -> Result<String, Refusal> {
    stated(&resource.properties, property)
        .and_then(Value::as_str)
        .filter(|declared| !declared.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY.to_string(),
            message: format!("{} declares no {property}", resource.resource_type),
        })
}

/// The identifier the identity store minted for the resource it answered with.
///
/// An answer carrying none would leave no handle a client could call that API with and nothing
/// for the stack to publish, so it is a failed create rather than a created resource.
fn answered_identifier(
    answered: &Value,
    member: &str,
    operation: &str,
) -> Result<String, Refusal> {
    answered
        .get(member)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Refusal {
            code: "InternalFailure".to_string(),
            message: format!("the identity store answered {operation} without a {member}"),
        })
}

/// The refusal for the declared properties this module does not apply, naming EVERY one of
/// them: refusing is what keeps a resource from being reported as created — or as updated —
/// with less than its declaration asked for, and naming them all means one deployment tells the
/// caller about every property rather than one per attempt.
fn refuse_unapplied_properties(
    properties: &Value,
    resource_type: &str,
    kind: Kind,
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    let published = reported_properties(kind);
    let unapplied: BTreeSet<&str> = properties
        .keys()
        .map(String::as_str)
        .filter(|property| !published.contains(property))
        .collect();
    if unapplied.is_empty() {
        return Ok(());
    }
    let named = unapplied.iter().copied().collect::<Vec<&str>>().join(", ");
    let noun = if unapplied.len() == 1 {
        "property"
    } else {
        "properties"
    };
    Err(Refusal {
        code: NOT_IMPLEMENTED.to_string(),
        message: format!("this emulator does not apply the {named} {noun} of {resource_type}"),
    })
}
