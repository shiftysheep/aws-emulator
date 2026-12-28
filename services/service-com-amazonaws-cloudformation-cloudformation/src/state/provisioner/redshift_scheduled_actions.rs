// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arm of Amazon Redshift's SCHEDULED ACTION: the action an
//! `AWS::Redshift::ScheduledAction` declares. One file of [`super`]'s per-type arms, dispatched
//! to by its `Provisioner`.
//!
//! "Ref returns the scheduled action name", and the type states that name itself
//! (`ScheduledActionName`, which the conventional `<last segment>Name` reading of
//! `super::template::physical_name` finds), so the resource's physical id is the name the
//! template asked for and the action is created in Amazon Redshift under exactly it. That is
//! the handle every call of that service on an action takes — `DescribeScheduledActions`,
//! `ModifyScheduledAction` and `DeleteScheduledAction` each address one by its name — so the
//! name a stack publishes resolves in the service that owns the resource.
//!
//! The type's remaining properties are `CreateScheduledAction`'s own members
//! ([`CREATE_SCHEDULED_ACTION_MEMBERS`]): the API operation the action runs (`TargetAction`, a
//! structure naming exactly one of the operations that service's scheduler supports), the
//! `at`/`cron` expression it runs on, the IAM role it assumes, its description, the window it
//! is active in and whether it is enabled. The role is resolved by Amazon Redshift against IAM
//! exactly as it is for a client's own call, so a role that service cannot assume is its
//! refusal on this resource rather than an action that could never run.
//!
//! Everything the action carries beside its name is a member of `ModifyScheduledAction`, so a
//! changed declaration reaches the action the stack already has through that one call
//! ([`update_scheduled_action`]) rather than replacing it.
//!
//! What the owning service DECIDES for an action — the state it is in and the times it will
//! next run at — are read off its own answer ([`reported_attributes`]) rather than computed
//! here: neither is a value these naming rules could produce.

use super::*;

/// `AWS::Redshift::ScheduledAction`: the registration that "trigger[s] some Amazon Redshift API
/// operations on a schedule", which `CreateScheduledAction` creates under the name the
/// declaration states — the name this type's `Ref` returns — `DescribeScheduledActions`
/// reports, `ModifyScheduledAction` changes and `DeleteScheduledAction` removes.
pub(crate) const REDSHIFT_SCHEDULED_ACTION: &str = "AWS::Redshift::ScheduledAction";

/// The member every call below addresses the action by, which the type states as its own
/// property and which is this resource's physical id.
const SCHEDULED_ACTION_NAME_MEMBER: &str = "ScheduledActionName";

/// The error code Amazon Redshift answers for a scheduled action it does not hold:
/// `ScheduledActionNotFoundFault`'s own `awsQueryError` code
/// (`smithy_query(query="operation", operation="DeleteScheduledAction")`), which is what an
/// awsQuery client branches on.
const SCHEDULED_ACTION_NOT_FOUND: &str = "ScheduledActionNotFound";

/// The members `CreateScheduledAction` takes, from Amazon Redshift's own model
/// (`smithy_query(query="operation", operation="CreateScheduledAction")`).
///
/// `TargetAction` is a STRUCTURE (`smithy_query(query="shape", shape="ScheduledActionType")`),
/// whose own members name the operation the action runs and its parameters, so it is walked to
/// its leaves rather than flattened ([`QueryMember::Structure`]).
///
/// This is the catalogue the declaration of the type is walked against: every property of the
/// type is one of these members' own names, so a property the catalogue does not carry is
/// refused rather than dropped ([`query_members`]).
const CREATE_SCHEDULED_ACTION_MEMBERS: &[(&str, QueryMember)] = &[
    ("Enable", QueryMember::Scalar),
    ("EndTime", QueryMember::Scalar),
    ("IamRole", QueryMember::Scalar),
    ("Schedule", QueryMember::Scalar),
    ("ScheduledActionDescription", QueryMember::Scalar),
    (SCHEDULED_ACTION_NAME_MEMBER, QueryMember::Scalar),
    ("StartTime", QueryMember::Scalar),
    ("TargetAction", QueryMember::Structure),
];

/// The members `ModifyScheduledAction` takes
/// (`smithy_query(query="operation", operation="ModifyScheduledAction")`): every member of the
/// create but the name that identifies the action.
const MODIFY_SCHEDULED_ACTION_MEMBERS: &[(&str, QueryMember)] = &[
    ("Enable", QueryMember::Scalar),
    ("EndTime", QueryMember::Scalar),
    ("IamRole", QueryMember::Scalar),
    ("Schedule", QueryMember::Scalar),
    ("ScheduledActionDescription", QueryMember::Scalar),
    ("StartTime", QueryMember::Scalar),
    ("TargetAction", QueryMember::Structure),
];

/// The declared property neither call's walk turns into a member: the name this arm pushes, it
/// being the resource's physical id. The type carries no tag list at all — that service holds
/// no tags on a scheduled action.
const SCHEDULED_ACTION_PROPERTIES_NOT_SENT: &[&str] = &[SCHEDULED_ACTION_NAME_MEMBER];

/// The SCALAR value Amazon Redshift reports for an action that this resource publishes: the
/// state it is in, read off the record that service answered with under the name its own
/// `ScheduledAction` structure spells
/// (`smithy_query(query="shape", shape="ScheduledAction")`).
const SCHEDULED_ACTION_REPORTED_ATTRIBUTES: &[&str] = &["State"];

/// The LIST value the same record carries, with the element name its list shape's member
/// `@xmlName` gives it (`smithy_query(query="shape", shape="ScheduledActionTimeList")`): the
/// times that service decided the action will next run at.
///
/// A list reaches the resource's string-valued attribute map one element per indexed key
/// ([`list_attribute_element`]), the one carrier such a map has for one, so a template reads
/// the whole list through `Fn::GetAtt` and one element through the dotted notation.
const SCHEDULED_ACTION_REPORTED_LISTS: &[(&str, &str)] =
    &[("NextInvocations", "ScheduledActionTime")];

/// The attributes one answered action record gives the resource, read off the owning service's
/// own report of it.
///
/// Read by MEMBER rather than out of a wrapper element: `CreateScheduledAction` and
/// `ModifyScheduledAction` answer the action's members as the result's own
/// (`smithy_query(query="operation", operation="CreateScheduledAction")` gives the operation
/// the `ScheduledAction` output shape itself), while the describe wraps each record in a
/// `<ScheduledAction>` element — so one reader serves both answers.
///
/// A value an answer does not carry gives no attribute at all, so the resource publishes what
/// that service reported rather than an empty value standing in for it.
fn reported_attributes(answered: &str) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for attribute in SCHEDULED_ACTION_REPORTED_ATTRIBUTES {
        if let Some(value) = xml_element(answered, attribute).filter(|value| !value.is_empty()) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    for (attribute, element) in SCHEDULED_ACTION_REPORTED_LISTS {
        for (index, value) in xml_elements(answered, element).into_iter().enumerate() {
            attributes.insert(list_attribute_element(attribute, index), value);
        }
    }
    attributes
}

/// Create the scheduled action an `AWS::Redshift::ScheduledAction` declares, under the name the
/// declaration states — this resource's physical id, which is what its `Ref` returns.
///
/// The action is created in the service that OWNS it, so the `IamRole` the declaration names is
/// resolved by Amazon Redshift against IAM, and the `TargetAction` and `Schedule` are read,
/// exactly as they are for a client's own call: a role that service cannot assume, an operation
/// its scheduler does not support or an expression that states no schedule is its refusal,
/// which fails the resource and rolls the stack back rather than publishing an action that
/// never runs.
pub(crate) async fn create_redshift_scheduled_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut parameters = query_members(
        &resource.properties,
        CREATE_SCHEDULED_ACTION_MEMBERS,
        // Every property of this type is its member's own name.
        &[],
        SCHEDULED_ACTION_PROPERTIES_NOT_SENT,
        REDSHIFT_SCHEDULED_ACTION,
    )?;
    parameters.push((
        SCHEDULED_ACTION_NAME_MEMBER.to_string(),
        resource.physical_resource_id.clone(),
    ));
    let answered = call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "CreateScheduledAction",
        &parameters,
    )
    .await?;
    Ok(Created::attributes(reported_attributes(&answered)))
}

/// The first member a CHANGED declaration DROPS, which `ModifyScheduledAction` has no way to
/// unset — a member a request omits leaves the action's own value in place — or `None` where
/// every change the declaration states is one that call can make.
fn dropped_member(resource: &StoredResource, declared: &Value) -> Option<&'static str> {
    MODIFY_SCHEDULED_ACTION_MEMBERS
        .iter()
        .map(|(member, _)| *member)
        .find(|member| {
            resource.properties.get(*member).is_some() && declared.get(*member).is_none()
        })
}

/// Apply a CHANGED declaration of the type to the action the stack already has.
///
/// Everything the action carries beside its name is a member of `ModifyScheduledAction` — the
/// operation it runs, the schedule it runs on, the role it assumes, its description, its window
/// and whether it is enabled — so a deployment that states one of them differently reaches that
/// service as that one call, on the action the stack created, and the action keeps the name its
/// `Ref` publishes.
///
/// A member the new declaration DROPS is REFUSED rather than quietly dropped
/// ([`dropped_member`]): the stack never reports an action configured differently from its
/// declaration. The attributes the modify's own answer carries replace the ones the create
/// reported, so a resource whose state or next invocations changed publishes what that service
/// reports now.
pub(crate) async fn update_redshift_scheduled_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    if let Some(dropped) = dropped_member(resource, declared) {
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the removal of the {dropped} property of an \
                 existing {REDSHIFT_SCHEDULED_ACTION}, which Amazon Redshift's \
                 ModifyScheduledAction has no member to unset; the resource was left as it is."
            ),
        });
    }
    let mut parameters = query_members(
        declared,
        MODIFY_SCHEDULED_ACTION_MEMBERS,
        &[],
        SCHEDULED_ACTION_PROPERTIES_NOT_SENT,
        REDSHIFT_SCHEDULED_ACTION,
    )?;
    parameters.push((
        SCHEDULED_ACTION_NAME_MEMBER.to_string(),
        resource.physical_resource_id.clone(),
    ));
    let answered = call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "ModifyScheduledAction",
        &parameters,
    )
    .await?;
    Ok(Some(Created::attributes(reported_attributes(&answered))))
}

/// Delete the scheduled action a stack created, addressed by its name — this resource's
/// physical id. An action Amazon Redshift no longer holds (`ScheduledActionNotFound`) is
/// already in the state the delete asks for.
pub(crate) async fn delete_redshift_scheduled_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let parameters = vec![(
        SCHEDULED_ACTION_NAME_MEMBER.to_string(),
        physical_resource_id.to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DeleteScheduledAction",
        &parameters,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SCHEDULED_ACTION_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The action's configuration as Amazon Redshift reports it, for drift detection. An action it
/// no longer holds (`ScheduledActionNotFound`) was deleted, as is an answer that carries no
/// record of one at all.
///
/// Its scalar members are read the way every other awsQuery record's are, which covers the
/// properties a declaration can drift in under the same name (`Schedule`, `IamRole`,
/// `ScheduledActionDescription`, `StartTime`, `EndTime`); `TargetAction` is reported as a
/// STRUCTURE, which is not that property's scalar form, so it takes no part in the comparison
/// — the position every other arm whose composite members are reported that way is in, and
/// what [`super::drift`] documents.
pub(crate) async fn describe_redshift_scheduled_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let parameters = vec![(
        SCHEDULED_ACTION_NAME_MEMBER.to_string(),
        physical_resource_id.to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DescribeScheduledActions",
        &parameters,
    )
    .await
    {
        Ok(answered) => {
            let reported = xml_scalar_children(&answered, "ScheduledAction");
            Ok((!reported.is_empty()).then(|| Value::Object(reported)))
        }
        Err(refusal) if refusal.code == SCHEDULED_ACTION_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}
