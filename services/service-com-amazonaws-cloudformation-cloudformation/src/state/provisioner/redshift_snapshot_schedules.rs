// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arm of Amazon Redshift's SNAPSHOT SCHEDULE: the schedule an
//! `AWS::Redshift::SnapshotSchedule` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! The type states the snapshot's own identifier (`SnapshotIdentifier`, read through
//! `super::template::declared_name_property`), so the identifier the schedule is created under
//! is the one CloudFormation generated for a declaration that states none. What identifies the
//! RESOURCE is the ARN Amazon Redshift holds the schedule under
//! (`arn:aws:redshift:<region>:<account>:snapshotschedule:<identifier>`), which is what this
//! type's `Ref` returns, so that ARN is this resource's physical id and the calls that address
//! the schedule read the identifier back out of it by the helper every ARN-identified family
//! of this front door shares ([`super::addressed_identifier`]). That identifier is the handle
//! every call of that service on a schedule takes: `DescribeSnapshotSchedules`,
//! `ModifySnapshotSchedule` and `DeleteSnapshotSchedule` each address one by it, as does the
//! cluster-side association that puts a cluster on the schedule.
//!
//! The type's remaining properties are `CreateSnapshotSchedule`'s own members
//! ([`CREATE_SNAPSHOT_SCHEDULE_MEMBERS`]): the rate or cron definitions the schedule fires on,
//! its description, how many upcoming invocations that service reports, whether the create is a
//! dry run, and the tag list this arm merges with the tags CloudFormation propagates. A
//! definition that states no schedule is that service's own refusal on this resource rather
//! than a schedule that never fires.
//!
//! What the owning service REPORTS for a schedule — how many clusters are on it — is read off
//! its own answer ([`reported_attributes`]) rather than computed here: it is not a value these
//! naming rules could produce.

use super::*;

/// `AWS::Redshift::SnapshotSchedule`: the "regular interval for creating snapshots of a
/// cluster" that `CreateSnapshotSchedule` creates under the identifier the declaration states,
/// `DescribeSnapshotSchedules` reports, `ModifySnapshotSchedule` changes and
/// `DeleteSnapshotSchedule` removes — identified by the ARN that service holds it under, which
/// is what this type's `Ref` returns.
pub(crate) const REDSHIFT_SNAPSHOT_SCHEDULE: &str = "AWS::Redshift::SnapshotSchedule";

/// The ARN Amazon Redshift holds a snapshot schedule under:
/// `arn:aws:redshift:<region>:<account>:snapshotschedule:<identifier>`.
///
/// The resource-type segment is the one the Amazon Redshift Cluster Management Guide's ARN
/// construction reference gives a snapshot schedule, beside the `cluster`, `snapshot`,
/// `parametergroup` and `subnetgroup` segments that service's other named resources carry; the
/// account and the partition are the emulator's own, from the one helper every ARN this
/// emulator mints is built by.
fn snapshot_schedule_arn(region: &str, identifier: &str) -> String {
    ::emulator_server::emulator_arn(
        // Amazon Redshift's own ARN namespace, which its model carries as
        // `awsService.arnNamespace` and which is its signing name too.
        REDSHIFT_SIGNING_NAME,
        region,
        &format!("snapshotschedule:{identifier}"),
    )
}

/// The property the type states the schedule's own identifier in, which is this resource's
/// physical id and the member every call below addresses the schedule by.
pub(crate) const SCHEDULE_IDENTIFIER_PROPERTY: &str = "ScheduleIdentifier";

/// The error code Amazon Redshift answers for a schedule it does not hold:
/// `SnapshotScheduleNotFoundFault`'s own `awsQueryError` code
/// (`smithy_query(query="operation", operation="DeleteSnapshotSchedule")`), which is what an
/// awsQuery client branches on.
const SNAPSHOT_SCHEDULE_NOT_FOUND: &str = "SnapshotScheduleNotFound";

/// The property the type carries its own tag list in, which travels as the merged set this arm
/// pushes rather than as a member of the walk.
const TAGS_PROPERTY: &str = "Tags";

/// The property the type states the schedule's firing rule in, which is the one member
/// `ModifySnapshotSchedule` carries beside the identifier.
const SCHEDULE_DEFINITIONS_PROPERTY: &str = "ScheduleDefinitions";

/// The members `CreateSnapshotSchedule` takes, from Amazon Redshift's own model
/// (`smithy_query(query="operation", operation="CreateSnapshotSchedule")`), with each list's
/// element name from its list shape's member `@xmlName`
/// (`smithy_query(query="shape", shape="ScheduleDefinitionList,TagList")`).
///
/// This is the catalogue the declaration of the type is walked against: every property of the
/// type is one of these members' own names, so a property the catalogue does not carry is
/// refused rather than dropped ([`query_members`]).
const CREATE_SNAPSHOT_SCHEDULE_MEMBERS: &[(&str, QueryMember)] = &[
    ("DryRun", QueryMember::Scalar),
    ("NextInvocations", QueryMember::Scalar),
    (SCHEDULE_DEFINITIONS_PROPERTY, QueryMember::List("ScheduleDefinition")),
    ("ScheduleDescription", QueryMember::Scalar),
    (SCHEDULE_IDENTIFIER_PROPERTY, QueryMember::Scalar),
    (TAGS_PROPERTY, QueryMember::List("Tag")),
];

/// The members `ModifySnapshotSchedule` takes
/// (`smithy_query(query="operation", operation="ModifySnapshotSchedule")`): the identifier that
/// names the schedule and the definitions it fires on, which is the ONLY part of a schedule
/// that service can change where it stands.
const MODIFY_SNAPSHOT_SCHEDULE_MEMBERS: &[(&str, QueryMember)] = &[(
    SCHEDULE_DEFINITIONS_PROPERTY,
    QueryMember::List("ScheduleDefinition"),
)];

/// The declared properties neither call's walk turns into a member: the identifier this arm
/// pushes (it is the resource's physical id) and the tag list this arm merges with the ones
/// CloudFormation propagates.
const SNAPSHOT_SCHEDULE_PROPERTIES_NOT_SENT: &[&str] =
    &[SCHEDULE_IDENTIFIER_PROPERTY, TAGS_PROPERTY];

/// The SCALAR value Amazon Redshift reports for a schedule that this resource publishes: how
/// many clusters are associated with it, read off the record that service answered with under
/// the name its own `SnapshotSchedule` structure spells
/// (`smithy_query(query="shape", shape="SnapshotSchedule")`).
///
/// The clusters themselves are reported as a list of STRUCTURES
/// (`AssociatedClusters`/`ClusterAssociatedToSchedule`), which a string-valued attribute map
/// has no carrier for, so they take no part in what the resource publishes.
const SNAPSHOT_SCHEDULE_REPORTED_ATTRIBUTES: &[&str] = &["AssociatedClusterCount"];

/// The attributes one answered schedule record gives the resource, read off the owning
/// service's own report of it.
///
/// Read by MEMBER rather than out of a wrapper element: `CreateSnapshotSchedule` and
/// `ModifySnapshotSchedule` answer the schedule's members as the result's own
/// (`smithy_query(query="operation", operation="CreateSnapshotSchedule")` gives the operation
/// the `SnapshotSchedule` output shape itself), while the describe wraps each record in a
/// `<SnapshotSchedule>` element — so one reader serves both answers.
///
/// A value an answer does not carry gives no attribute at all, so the resource publishes what
/// that service reported rather than an empty value standing in for it.
fn reported_attributes(answered: &str) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for attribute in SNAPSHOT_SCHEDULE_REPORTED_ATTRIBUTES {
        if let Some(value) = xml_element(answered, attribute).filter(|value| !value.is_empty()) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    attributes
}

/// Create the snapshot schedule an `AWS::Redshift::SnapshotSchedule` declares, under the
/// identifier the declaration states.
///
/// The schedule is created in the service that OWNS it, so each `ScheduleDefinitions` entry is
/// read by Amazon Redshift exactly as it is for a client's own call: an expression that states
/// no schedule is that service's refusal, which fails the resource and rolls the stack back
/// rather than publishing a schedule that fires at no time.
///
/// The ARN that service holds the schedule under is what this type's `Ref` returns, so it
/// becomes this resource's physical id — and the calls that address the schedule afterwards
/// read the identifier back out of it ([`super::addressed_identifier`]).
pub(crate) async fn create_snapshot_schedule(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut parameters = query_members(
        &resource.properties,
        CREATE_SNAPSHOT_SCHEDULE_MEMBERS,
        // Every property of this type is its member's own name.
        &[],
        SNAPSHOT_SCHEDULE_PROPERTIES_NOT_SENT,
        REDSHIFT_SNAPSHOT_SCHEDULE,
    )?;
    let identifier = addressed_identifier(&resource.physical_resource_id).to_string();
    parameters.push((SCHEDULE_IDENTIFIER_PROPERTY.to_string(), identifier.clone()));
    push_tag_list(
        &mut parameters,
        TAGS_PROPERTY,
        "Tag",
        &tags_of(&resource.properties, propagated),
    );
    let answered = call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "CreateSnapshotSchedule",
        &parameters,
    )
    .await?;
    Ok(Created {
        physical_resource_id: Some(snapshot_schedule_arn(region, &identifier)),
        attributes: reported_attributes(&answered),
    })
}

/// The first part of a CHANGED declaration `ModifySnapshotSchedule` cannot carry, or `None`
/// where every change it states is one that call carries.
///
/// That call takes the definitions alone, so everything else a schedule carries — its
/// description, the number of invocations it reports, and the tag list, which that call has no
/// member for — would otherwise be applied by nothing while the stack reported the update as
/// complete.
fn change_the_modify_cannot_carry(
    resource: &StoredResource,
    declared: &Value,
) -> Option<&'static str> {
    CREATE_SNAPSHOT_SCHEDULE_MEMBERS
        .iter()
        .map(|(member, _)| *member)
        .find(|member| {
            *member != SCHEDULE_DEFINITIONS_PROPERTY
                && *member != SCHEDULE_IDENTIFIER_PROPERTY
                && resource.properties.get(*member) != declared.get(*member)
        })
}

/// Apply a CHANGED declaration of the type to the schedule the stack already has.
///
/// `ModifySnapshotSchedule` "modifies a snapshot schedule for a cluster" by replacing its
/// definitions, so a deployment that states those differently reaches that service as that one
/// call, on the schedule the stack created, and the schedule keeps the identifier its `Ref`
/// publishes. A change that call cannot express is REFUSED rather than quietly dropped
/// ([`change_the_modify_cannot_carry`]): the stack never reports a schedule configured
/// differently from its declaration.
pub(crate) async fn update_snapshot_schedule(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    if let Some(unchangeable) = change_the_modify_cannot_carry(resource, declared) {
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply a change to the {unchangeable} property of an \
                 existing {REDSHIFT_SNAPSHOT_SCHEDULE}, which Amazon Redshift's \
                 ModifySnapshotSchedule carries no member for; the resource was left as it is."
            ),
        });
    }
    let mut parameters = query_members(
        declared,
        MODIFY_SNAPSHOT_SCHEDULE_MEMBERS,
        &[],
        // Everything the modify does not carry is left out of the walk rather than refused:
        // the check above has already decided that none of it CHANGED.
        &[
            SCHEDULE_IDENTIFIER_PROPERTY,
            TAGS_PROPERTY,
            "DryRun",
            "NextInvocations",
            "ScheduleDescription",
        ],
        REDSHIFT_SNAPSHOT_SCHEDULE,
    )?;
    parameters.push((
        SCHEDULE_IDENTIFIER_PROPERTY.to_string(),
        addressed_identifier(&resource.physical_resource_id).to_string(),
    ));
    let answered = call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "ModifySnapshotSchedule",
        &parameters,
    )
    .await?;
    Ok(Some(Created::attributes(reported_attributes(&answered))))
}

/// Delete the schedule a stack created, addressed by the identifier inside this resource's
/// physical id. A schedule Amazon Redshift no longer holds (`SnapshotScheduleNotFound`) is
/// already in the state the delete asks for.
pub(crate) async fn delete_snapshot_schedule(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let parameters = vec![(
        SCHEDULE_IDENTIFIER_PROPERTY.to_string(),
        addressed_identifier(physical_resource_id).to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DeleteSnapshotSchedule",
        &parameters,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SNAPSHOT_SCHEDULE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The schedule's configuration as Amazon Redshift reports it, for drift detection. A schedule
/// it no longer holds was deleted, as is an answer that carries no record of one at all:
/// `DescribeSnapshotSchedules` models no not-found fault, so an empty answer is how that
/// service says it holds nothing under the identifier.
///
/// Its scalar members are read the way every other awsQuery record's are, which covers the one
/// property a declaration can drift in under the same name (`ScheduleDescription`); the
/// definitions are reported as a LIST under a name of their own, so they take no part in the
/// comparison — the position every other arm whose list members are reported under another
/// name is in, and what [`super::drift`] documents.
pub(crate) async fn describe_snapshot_schedule(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let parameters = vec![(
        SCHEDULE_IDENTIFIER_PROPERTY.to_string(),
        addressed_identifier(physical_resource_id).to_string(),
    )];
    match call_query(
        ctx,
        REDSHIFT_SIGNING_NAME,
        region,
        REDSHIFT_API_VERSION,
        "DescribeSnapshotSchedules",
        &parameters,
    )
    .await
    {
        Ok(answered) => {
            let reported = xml_scalar_children(&answered, "SnapshotSchedule");
            Ok((!reported.is_empty()).then(|| Value::Object(reported)))
        }
        Err(refusal) if refusal.code == SNAPSHOT_SCHEDULE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}
