// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon MemoryDB's ACCESS CONTROL pair: the user an
//! `AWS::MemoryDB::User` declares and the access control list an `AWS::MemoryDB::ACL`
//! declares. One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`,
//! beside the two configuration groups' arms ([`super::memorydb_groups`]).
//!
//! "Ref returns the name" for each, and each type states that name itself (`UserName` /
//! `ACLName`, which the conventional `<last segment>Name` reading of
//! `super::template::name_property_candidates` finds), so the resource's physical id is the
//! name the template asked for and the resource is created in Amazon MemoryDB under exactly
//! it. That name is the handle every call of that service on one takes —
//! `DescribeUsers$UserName`, `DescribeACLs$ACLName`, `UpdateUser`, `UpdateACL` and the two
//! deletes each address one by its name — so a client that reads a user's or an ACL's name
//! out of the stack it deployed resolves it in the service that owns the resource, and the
//! ARN the stack publishes is the ARN that service reports in the resource's own `ARN`
//! member.
//!
//! Each type's properties are its create's own members, spelled identically on both sides
//! ([`USER_PROPERTIES`] / [`ACL_PROPERTIES`]), with two exceptions: the name CloudFormation
//! decides, which these arms push, and the tag list, which is a set the declaration and the
//! stack both contribute to ([`tags_of`]).
//!
//! A CHANGED declaration reaches the resource through that service's own update: a user's
//! `AccessString` and `AuthenticationMode` are `UpdateUser`'s own members, and an ACL's
//! membership is `UpdateACL`'s two difference lists (`UserNamesToAdd`/`UserNamesToRemove`),
//! so a re-declared member list is applied to the ACL the stack already has rather than
//! replacing it.

use super::*;

/// The two Amazon MemoryDB ACCESS CONTROL types a template declares (that model's
/// `awsService.cloudFormationName: MemoryDB`): the user credentials are issued to and the
/// access control list that groups users.
///
/// Neither identity is service-assigned: "Ref returns the name" for each, which is the
/// `UserName`/`ACLName` the declaration states.
pub(crate) const MEMORYDB_USER: &str = "AWS::MemoryDB::User";
pub(crate) const MEMORYDB_ACL: &str = "AWS::MemoryDB::ACL";

/// The member Amazon MemoryDB reports a user's and an ACL's STATUS under (`User$Status`:
/// "Indicates the user status. Can be \"active\", \"modifying\" or \"deleting\"";
/// `ACL$Status`: "Indicates ACL status. Can be \"creating\", \"active\", \"modifying\",
/// \"deleting\""), which is also the attribute name each type publishes it as.
const STATUS_MEMBER: &str = "Status";

/// The status Amazon MemoryDB reports a user and an ACL in once it is serving — the one
/// state in which that service takes an update of or a delete of either, which is what makes
/// it the state the resource's creation is finished in.
const ACTIVE_STATUS: &str = "active";

/// The error codes Amazon MemoryDB answers a refused REQUEST under — a member whose value it
/// cannot serve, and members it cannot combine — which both access-control types' creates and
/// updates declare in that service's own model.
///
/// Read by [`super::Provisioner::handler_error_class`]: neither type's provider maps either of
/// them, so a refusal carrying one is reported under the plugin's class for a service that
/// failed rather than the class the code's own spelling falls in.
pub(crate) const MEMORYDB_PARAMETER_REFUSAL_CODES: &[&str] = &[
    "InvalidParameterValueException",
    "InvalidParameterCombinationException",
];

/// Which of the two access-control types an arm is working on, so the one set of
/// create/update/delete/read arms serves both rather than two copies of each. Which it is,
/// is decided once by [`super::provisioner_for`] and travels with the `Provisioner` variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    User,
    Acl,
}

impl Access {
    /// Which of the two this resource type is, or `None` for a type that is neither.
    pub(crate) fn of(resource_type: &str) -> Option<Self> {
        match resource_type {
            MEMORYDB_USER => Some(Self::User),
            MEMORYDB_ACL => Some(Self::Acl),
            _ => None,
        }
    }

    /// The member every call of that service carries this kind of resource's NAME in
    /// (`CreateUser$UserName`, `CreateACL$ACLName`), which is also the type's own name
    /// property.
    fn name_member(self) -> &'static str {
        match self {
            Self::User => "UserName",
            Self::Acl => "ACLName",
        }
    }

    /// The operation that makes one, and the one that removes it.
    fn create_operation(self) -> &'static str {
        match self {
            Self::User => "CreateUser",
            Self::Acl => "CreateACL",
        }
    }

    fn delete_operation(self) -> &'static str {
        match self {
            Self::User => "DeleteUser",
            Self::Acl => "DeleteACL",
        }
    }

    /// The operation that reports one, and the member its answer carries the list under —
    /// the list each describe's `@paginated` trait names (`DescribeUsers$Users`,
    /// `DescribeACLs$ACLs`).
    fn describe_operation(self) -> &'static str {
        match self {
            Self::User => "DescribeUsers",
            Self::Acl => "DescribeACLs",
        }
    }

    fn described_list(self) -> &'static str {
        match self {
            Self::User => "Users",
            Self::Acl => "ACLs",
        }
    }

    /// The member a create's and an update's answer carries the resource itself under
    /// (`CreateUser$User`, `CreateACL$ACL`).
    fn reported_member(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Acl => "ACL",
        }
    }

    /// The error code Amazon MemoryDB answers for a resource of this kind it does not hold
    /// (`UserNotFoundFault` / `ACLNotFoundFault`), which is what an awsJson client branches
    /// on.
    fn not_found_code(self) -> &'static str {
        match self {
            Self::User => "UserNotFoundFault",
            Self::Acl => "ACLNotFoundFault",
        }
    }

    /// The members the create takes beside the name and the tags, each the declared property
    /// of the same name.
    fn create_members(self) -> &'static [&'static str] {
        match self {
            Self::User => &["AccessString", "AuthenticationMode"],
            Self::Acl => &["UserNames"],
        }
    }

    /// Every property the type publishes, which is what a declaration may state: a property
    /// no arm here maps onto the create's request is refused rather than dropped silently.
    fn properties(self) -> &'static [&'static str] {
        match self {
            Self::User => USER_PROPERTIES,
            Self::Acl => ACL_PROPERTIES,
        }
    }

    /// The properties of the type a read of the resource REPORTS, as `(property, member)`
    /// pairs: what drift detection compares the declaration against.
    ///
    /// A user's `AccessString` is reported under its own name (`User$AccessString`, "access
    /// permissions string used for this user") and an ACL's membership under its own
    /// (`ACL$UserNames`, "the list of user names that belong to the ACL"). The name and the
    /// ARN are the resource's identity rather than a property a declaration can drift in, and
    /// a user's `AuthenticationMode` carries PASSWORDS, which that service reports nothing of
    /// beyond their count — so neither is comparable and neither is reported.
    fn reported_properties(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::User => &[("AccessString", "AccessString")],
            Self::Acl => &[("UserNames", "UserNames")],
        }
    }
}

/// The properties of `AWS::MemoryDB::User`: the name CloudFormation decides, the access
/// permissions string the user's rules are stated as, the authentication mode its
/// credentials are issued under, and its tags.
const USER_PROPERTIES: &[&str] = &["UserName", "AccessString", "AuthenticationMode", "Tags"];

/// The properties of `AWS::MemoryDB::ACL`: the name CloudFormation decides, the users that
/// belong to it, and its tags.
const ACL_PROPERTIES: &[&str] = &["ACLName", "UserNames", "Tags"];

/// Create the user or the ACL a declaration asks for, under the name the naming rules
/// settled — the declared name, or the generated one where the template states none, which
/// is this resource's physical id and what the type's `Ref` returns.
///
/// What the create ANSWERS is the resource's own ARN and the status that service reports it
/// in, which are the resource's: the attributes the type publishes them under are re-pointed
/// at the ones Amazon MemoryDB reported ([`reported_access_attributes`]), so the ARN a
/// stack's output carries is the ARN that service's own describe reports for it.
pub(crate) async fn create_memorydb_access(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access: Access,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, access.properties())?;
    let mut request = Map::new();
    if let Value::Object(properties) = &resource.properties {
        for member in access.create_members() {
            if let Some(value) = properties.get(*member) {
                request.insert((*member).to_string(), value.clone());
            }
        }
    }
    request.insert(
        access.name_member().to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert("Tags".to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    let reported = call_memorydb(
        ctx,
        region,
        access.create_operation(),
        &Value::Object(request),
    )
    .await?;
    Ok(Created::attributes(reported_access_attributes(
        &resource.resource_type,
        access,
        &reported,
    )))
}

/// Apply a CHANGED declaration to the user or the ACL the stack already has.
///
/// What each type's own service can change is what reaches it:
///
/// * a user's `AccessString` and `AuthenticationMode`, which are `UpdateUser`'s own members
///   ("Changes user password(s) and/or access string"), sent as the declaration now states
///   them;
/// * an ACL's MEMBERSHIP, which `UpdateACL` takes as the two difference lists
///   `UserNamesToAdd` and `UserNamesToRemove` rather than as the whole set — so what is sent
///   is the difference between the membership the stack recorded and the one the declaration
///   now states ([`membership_of`]).
///
/// A declaration whose only change is its tags reaches this with nothing to do.
pub(crate) async fn update_memorydb_access(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access: Access,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    refuse_unmapped_properties_of(&resource.resource_type, declared, access.properties())?;
    let mut request = Map::new();
    let operation = match access {
        Access::User => {
            for member in access.create_members() {
                if let Some(value) = declared.get(*member) {
                    if resource.properties.get(*member) != Some(value) {
                        request.insert((*member).to_string(), value.clone());
                    }
                }
            }
            "UpdateUser"
        }
        Access::Acl => {
            let held = membership_of(&resource.properties);
            let asked = membership_of(declared);
            let added: Vec<Value> = asked
                .iter()
                .filter(|name| !held.iter().any(|held| same_name(held, name)))
                .map(|name| Value::String(name.clone()))
                .collect();
            let removed: Vec<Value> = held
                .iter()
                .filter(|name| !asked.iter().any(|asked| same_name(asked, name)))
                .map(|name| Value::String(name.clone()))
                .collect();
            if !added.is_empty() {
                request.insert("UserNamesToAdd".to_string(), Value::Array(added));
            }
            if !removed.is_empty() {
                request.insert("UserNamesToRemove".to_string(), Value::Array(removed));
            }
            "UpdateACL"
        }
    };
    if request.is_empty() {
        return Ok(Some(Created::attributes(BTreeMap::new())));
    }
    request.insert(
        access.name_member().to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let reported = call_memorydb(ctx, region, operation, &Value::Object(request)).await?;
    Ok(Some(Created::attributes(reported_access_attributes(
        &resource.resource_type,
        access,
        &reported,
    ))))
}

/// Delete the user or the ACL a stack created, addressed by its name — this resource's
/// physical id. One Amazon MemoryDB no longer holds (that kind's own not-found fault) is
/// already in the state the delete asks for.
pub(crate) async fn delete_memorydb_access(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access: Access,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ access.name_member(): physical_resource_id });
    match call_memorydb(ctx, region, access.delete_operation(), &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == access.not_found_code() => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Amazon MemoryDB reports it, for drift detection. One it
/// no longer holds (that kind's own not-found fault) was deleted.
pub(crate) async fn describe_memorydb_access(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access: Access,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_memorydb_access(ctx, region, access, physical_resource_id)
        .await?
        .map(|reported| reported_as_properties(&reported, access.reported_properties())))
}

/// Whether Amazon MemoryDB reports the user or the ACL this stack created or changed as
/// serving.
///
/// `CreateACL` answers an ACL `creating` and `UpdateACL` answers it `modifying` — in neither
/// does the ACL hold the membership the declaration asked for, since that service reports
/// the change as `ACL$PendingChanges` until it has settled — and `UpdateUser` answers a user
/// `modifying`, in which that service refuses a delete of it and a further update. So either
/// resource's work is finished once that service reports it [`ACTIVE_STATUS`]. A created
/// USER is answered `active` outright, which is what this reports for it without waiting.
pub(crate) async fn memorydb_access_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access: Access,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(reported) = read_memorydb_access(ctx, region, access, physical_resource_id).await?
    else {
        return Ok(Readiness::Failed(format!(
            "Amazon MemoryDB no longer holds the {} {physical_resource_id} this stack created",
            access.reported_member()
        )));
    };
    let status = reported
        .get(STATUS_MEMBER)
        .and_then(Value::as_str)
        .unwrap_or_default();
    if status == ACTIVE_STATUS {
        return Ok(Readiness::Ready);
    }
    Ok(Readiness::Pending(status.to_string()))
}

/// The attributes Amazon MemoryDB publishes for the resource now that it reports it serving:
/// its `Status` is not the one the create or the update answered with any more, so a stack
/// output reading it publishes the status in force rather than the transient one.
pub(crate) async fn memorydb_access_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access: Access,
    resource_type: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(read_memorydb_access(ctx, region, access, physical_resource_id)
        .await?
        .map(|reported| published_attributes(resource_type, &reported))
        .unwrap_or_default())
}

/// The resource Amazon MemoryDB holds under this name, or `None` for one it does not hold.
///
/// A describe of either kind answers a LIST (`Users` / `ACLs`) carrying the one resource the
/// request named, so the resource is the first entry of that list.
async fn read_memorydb_access(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access: Access,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ access.name_member(): physical_resource_id });
    let reported = match call_memorydb(ctx, region, access.describe_operation(), &request).await {
        Ok(reported) => reported,
        Err(refusal) if refusal.code == access.not_found_code() => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    Ok(reported
        .get(access.described_list())
        .and_then(Value::as_array)
        .and_then(|reported| reported.first())
        .cloned())
}

/// The attributes a create's or an update's answer carries for the resource: the ARN Amazon
/// MemoryDB built for it, under every name the type's return values spell an ARN with
/// ([`super::template::arn_attributes`]), and the status that service reports it in.
fn reported_access_attributes(
    resource_type: &str,
    access: Access,
    reported: &Value,
) -> BTreeMap<String, String> {
    reported
        .get(access.reported_member())
        .map(|record| published_attributes(resource_type, record))
        .unwrap_or_default()
}

/// The attributes one reported record publishes: its `ARN`, under every name the type's
/// return values spell an ARN with ([`super::template::arn_attributes`]), and its `Status`.
///
/// A member the answer does not carry, or carries empty, contributes nothing — the resource
/// keeps whatever value CloudFormation's naming rules computed for that attribute rather than
/// taking an empty one.
fn published_attributes(resource_type: &str, record: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    if let Some(arn) = record
        .get(super::template::UPPER_CASE_ARN_ATTRIBUTE)
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
    {
        attributes.extend(super::template::arn_attributes(resource_type, arn));
    }
    if let Some(status) = record
        .get(STATUS_MEMBER)
        .and_then(Value::as_str)
        .filter(|status| !status.is_empty())
    {
        attributes.insert(STATUS_MEMBER.to_string(), status.to_string());
    }
    attributes
}

/// The names the ACL's membership is stated as, in the order the document writes them: the
/// `UserNames` property, whose entries are user names.
fn membership_of(properties: &Value) -> Vec<String> {
    properties
        .get("UserNames")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(scalar_text).collect())
        .unwrap_or_default()
}

/// Whether two user names name the SAME user: a MemoryDB resource name is a case-insensitive
/// identifier, so a member re-declared in another letter case is the member the ACL already
/// has rather than one to add and one to drop.
fn same_name(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}
