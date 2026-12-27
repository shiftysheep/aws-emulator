// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS Systems Manager's Maintenance Windows: the window an
//! `AWS::SSM::MaintenanceWindow` declares, the target an
//! `AWS::SSM::MaintenanceWindowTarget` registers with one and the task an
//! `AWS::SSM::MaintenanceWindowTask` registers with one. One file of [`super`]'s per-type
//! arms, dispatched to by its `Provisioner`.
//!
//! ## What the two types are
//!
//! Neither is a NAMED resource of that service, and both carry an identifier Systems Manager
//! MINTS:
//!
//! * `CreateMaintenanceWindow` takes the window's schedule and duration and answers the
//!   `WindowId` it minted — the `mw-…` value this type's `Ref` returns and the handle
//!   `GetMaintenanceWindow`, `UpdateMaintenanceWindow` and `DeleteMaintenanceWindow` each
//!   address one by. The `Name` a declaration states is what the window is CALLED; no Systems
//!   Manager call on a window takes it.
//! * `RegisterTargetWithMaintenanceWindow` takes the window the target belongs to and the
//!   criteria it selects nodes by, and answers the `WindowTargetId` it minted — the UUID this
//!   type's `Ref` returns and the handle `DescribeMaintenanceWindowTargets` reports a target
//!   under and `DeregisterTargetFromMaintenanceWindow` removes one by.
//! * `RegisterTaskWithMaintenanceWindow` takes the window the task belongs to, what the task
//!   runs and the targets it runs against, and answers the `WindowTaskId` it minted — the UUID
//!   this type's `Ref` returns and the handle `GetMaintenanceWindowTask`,
//!   `UpdateMaintenanceWindowTask` and `DeregisterTaskFromMaintenanceWindow` each address one
//!   by, beside its window.
//!
//! So each create replaces the stand-in the naming rules computed with the id that service
//! answered, which is why `template::identity_is_service_assigned` names all three types
//! (`smithy_query(operation="CreateMaintenanceWindow,RegisterTargetWithMaintenanceWindow,\
//! RegisterTaskWithMaintenanceWindow,GetMaintenanceWindowTask,\
//! DescribeMaintenanceWindowTargets,DeregisterTargetFromMaintenanceWindow",
//! model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/\
//! com-amazonaws-ssm-amazonssm.json")`).
//!
//! ## Why the target's and the task's own providers matter
//!
//! A target and a task are each registered WITH a window, by the id that window carries: a
//! stack declaring both resolves `{"Ref": "<the window>"}` to the `mw-…` id the create
//! answered, and the register is refused `DoesNotExistException` for any other value. A
//! resource only RECORDED would publish an id `DescribeMaintenanceWindowTargets` or
//! `GetMaintenanceWindowTask` reports nothing for, so a client that deployed the stack and then
//! read the window's targets or tasks back would find none.
//!
//! ## Applying a CHANGED declaration
//!
//! All three types have an UPDATE path, because that service publishes one call per type that
//! changes the resource where it stands, addressed by the id its create minted:
//! `UpdateMaintenanceWindow`, `UpdateMaintenanceWindowTarget` and
//! `UpdateMaintenanceWindowTask`, reached through the one entry point the three share
//! ([`update_ssm_maintenance_window_resource`]). So a changed declaration of any of them is
//! carried out on the resource the stack already has, which keeps the id the stack published —
//! the window's `mw-…`, the target's and the task's UUID — and the properties no call of that
//! service can change are create-only, which is why `template::replacement_properties` names
//! the target's `WindowId` and `ResourceType` and the task's `WindowId` and `TaskType`: a
//! declaration restating one of those asks for a different resource and is a replacement rather
//! than a change reaching that path.
//!
//! The WINDOW's own `Tags` member is where the tags CloudFormation gives the resource travel
//! ([`create_ssm_maintenance_window`]); the two registers take no tag member at all, so
//! nothing is propagated to a target or a task — Systems Manager tags the WINDOW.

use super::*;

/// The resource types this module provisions.
pub(in crate::state) const SSM_MAINTENANCE_WINDOW: &str = "AWS::SSM::MaintenanceWindow";
pub(in crate::state) const SSM_MAINTENANCE_WINDOW_TARGET: &str =
    "AWS::SSM::MaintenanceWindowTarget";
pub(in crate::state) const SSM_MAINTENANCE_WINDOW_TASK: &str = "AWS::SSM::MaintenanceWindowTask";

/// The Systems Manager operations this module asks for, by name: the ones that create, read
/// and remove a maintenance window, and the ones that register, read and remove one of its
/// targets.
///
/// Named rather than spelled at each call because the provider REPORTS which of them was
/// refused ([`handler_refusal`]), so the name in the report and the name in the
/// `X-Amz-Target` cannot drift apart.
const CREATE_MAINTENANCE_WINDOW: &str = "CreateMaintenanceWindow";
const GET_MAINTENANCE_WINDOW: &str = "GetMaintenanceWindow";
const UPDATE_MAINTENANCE_WINDOW: &str = "UpdateMaintenanceWindow";
const DELETE_MAINTENANCE_WINDOW: &str = "DeleteMaintenanceWindow";
const REGISTER_TARGET: &str = "RegisterTargetWithMaintenanceWindow";
const DESCRIBE_TARGETS: &str = "DescribeMaintenanceWindowTargets";
const UPDATE_TARGET: &str = "UpdateMaintenanceWindowTarget";
const DEREGISTER_TARGET: &str = "DeregisterTargetFromMaintenanceWindow";
const REGISTER_TASK: &str = "RegisterTaskWithMaintenanceWindow";
const GET_TASK: &str = "GetMaintenanceWindowTask";
const UPDATE_TASK: &str = "UpdateMaintenanceWindowTask";
const DEREGISTER_TASK: &str = "DeregisterTaskFromMaintenanceWindow";

/// The error code Systems Manager answers for a window or a target it does not hold
/// (`DoesNotExistException`: "the specified resource, such as a maintenance window or patch
/// baseline, doesn't exist" — the modelled refusal of every call above).
const DOES_NOT_EXIST: &str = "DoesNotExistException";

/// The members that carry an id Systems Manager minted.
const WINDOW_ID: &str = "WindowId";
const WINDOW_TARGET_ID: &str = "WindowTargetId";
const WINDOW_TASK_ID: &str = "WindowTaskId";

/// The `AWS::SSM::MaintenanceWindow` properties `CreateMaintenanceWindow` takes under the
/// SAME member name.
///
/// Source: AWS's CloudFormation resource reference for the type against
/// `smithy_query(operation="CreateMaintenanceWindow")` — every property of the type is a
/// member of that request, spelled identically.
///
/// The same names are what the window is READ back under: `GetMaintenanceWindow` reports each
/// of them under its own name, which is what the drift read below compares against the
/// declaration.
const WINDOW_MEMBERS: &[&str] = &[
    "AllowUnassociatedTargets",
    "Cutoff",
    "Description",
    "Duration",
    "EndDate",
    "Name",
    "Schedule",
    "ScheduleOffset",
    "ScheduleTimezone",
    "StartDate",
    "Tags",
];

/// The `AWS::SSM::MaintenanceWindowTarget` properties the register takes under the SAME
/// member name, read the same way (`smithy_query(operation=
/// "RegisterTargetWithMaintenanceWindow")`): the window the target belongs to, the type of
/// target it is, the criteria it selects nodes by, and the three values a client may label it
/// with.
const TARGET_MEMBERS: &[&str] = &[
    "Description",
    "Name",
    "OwnerInformation",
    "ResourceType",
    "Targets",
    "WindowId",
];

/// Create the maintenance window an `AWS::SSM::MaintenanceWindow` declares, so a client that
/// deployed the stack and then calls `ssm get-maintenance-window` with the id the stack
/// published reads the window back rather than being refused the value as no window id at all.
///
/// The id Systems Manager minted REPLACES the stand-in the naming rules computed: it is what
/// `Ref` resolves to, and what every Systems Manager call on the window takes — including the
/// register of a target of the same stack.
///
/// The window carries the tags the declaration asks for plus the ones CloudFormation gives the
/// resource ([`tags_of`]), as the list Systems Manager's own `Tag` shape spells: the type
/// publishes a `Tags` property and `CreateMaintenanceWindow` takes that same member, so the
/// stack-level tags a client's operation supplied are propagated to the window it creates and
/// that service's own tag read on the id the stack publishes answers with them.
pub(super) async fn create_ssm_maintenance_window(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = declared_request(&resource.properties, WINDOW_MEMBERS);
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert("Tags".to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    let answered = call_ssm(
        ctx,
        region,
        CREATE_MAINTENANCE_WINDOW,
        &Value::Object(request),
    )
    .await
    .map_err(|refusal| handler_refusal(CREATE_MAINTENANCE_WINDOW, refusal))?;
    let window_id = answered_id(&answered, WINDOW_ID, "maintenance window")?;
    Ok(Created {
        physical_resource_id: Some(window_id),
        attributes: BTreeMap::new(),
    })
}

/// The same properties `UpdateMaintenanceWindow` takes
/// (`smithy_query(operation="UpdateMaintenanceWindow")`), which is every one of the create's
/// but the `Tags`: no member of that call carries a tag, so the labels CloudFormation gives
/// the resource travel on their own ([`super::Provisioner::retag`]) while the window's
/// configuration travels here.
const UPDATED_WINDOW_MEMBERS: &[&str] = &[
    "AllowUnassociatedTargets",
    "Cutoff",
    "Description",
    "Duration",
    "EndDate",
    "Name",
    "Schedule",
    "ScheduleOffset",
    "ScheduleTimezone",
    "StartDate",
];

/// Apply a CHANGED declaration to the maintenance window, to a target registered with one or
/// to a task registered with one — whichever of the three this resource is — through the one
/// call of that service that changes it where it stands: `UpdateMaintenanceWindow`,
/// `UpdateMaintenanceWindowTarget` or `UpdateMaintenanceWindowTask`, each addressed by the id
/// the create minted, so the resource keeps the identity the stack published and everything
/// registered with a window stays registered.
///
/// ONE entry point for the three, because the three changes are one shape — the declared
/// members that call takes, the ids that address the resource, and `Replace` — so the request
/// each describes is built by [`changed_registration`] and this is the only call made of it.
pub(super) async fn update_ssm_maintenance_window_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    provisioner: Provisioner,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let (operation, request) = changed_registration(provisioner, resource, declared)?;
    call_ssm(ctx, region, operation, &Value::Object(request))
        .await
        .map_err(|refusal| handler_refusal(operation, refusal))?;
    Ok(Created::default())
}

/// The call one changed declaration is applied through, and the request it carries: the members
/// that call takes as the declaration now states them, the id (or the pair of ids) that
/// addresses the resource, and `Replace`.
///
/// `Replace` is set for all three: "if True, then all fields that are required by the
/// `Create`/`Register` operation are also required for this API request" — and the members each
/// of those calls requires are exactly the properties the matching resource TYPE requires a
/// declaration to state — so what the resource carries is what the declaration now states
/// rather than the declaration merged over what it had, which is what the stack's record of it
/// then means.
///
/// A target and a task are each addressed by the WINDOW they belong to beside the id the
/// register minted, and only the resource's own record carries both; a record naming no window
/// names no resource of that window to change either, which is what the refusal reports. The
/// WINDOW itself is addressed by its own physical id, which is the arm every other
/// `Provisioner` falls into — unreachable, since [`super::Provisioner::update`] reaches this
/// for the three maintenance-window types alone.
fn changed_registration(
    provisioner: Provisioner,
    resource: &StoredResource,
    declared: &Value,
) -> Result<(&'static str, Map<String, Value>), Refusal> {
    let window_of = |for_what: &str| {
        declared_window_id(resource).ok_or_else(|| Refusal {
            code: DOES_NOT_EXIST.to_string(),
            message: format!(
                "the maintenance window {for_what}'s record carries no {WINDOW_ID} to address it \
                 by"
            ),
        })
    };
    let (operation, mut request) = match provisioner {
        Provisioner::SsmMaintenanceWindowTarget => {
            let mut request = declared_request(declared, UPDATED_TARGET_MEMBERS);
            request.insert(WINDOW_ID.to_string(), Value::String(window_of("target")?));
            request.insert(
                WINDOW_TARGET_ID.to_string(),
                Value::String(resource.physical_resource_id.clone()),
            );
            (UPDATE_TARGET, request)
        }
        Provisioner::SsmMaintenanceWindowTask => {
            let mut request = task_request(declared, UPDATED_TASK_MEMBERS);
            request.insert(WINDOW_ID.to_string(), Value::String(window_of("task")?));
            request.insert(
                WINDOW_TASK_ID.to_string(),
                Value::String(resource.physical_resource_id.clone()),
            );
            (UPDATE_TASK, request)
        }
        _ => {
            let mut request = declared_request(declared, UPDATED_WINDOW_MEMBERS);
            request.insert(
                WINDOW_ID.to_string(),
                Value::String(resource.physical_resource_id.clone()),
            );
            (UPDATE_MAINTENANCE_WINDOW, request)
        }
    };
    request.insert("Replace".to_string(), Value::Bool(true));
    Ok((operation, request))
}

/// Delete the maintenance window a stack created, by the id it was created under — this
/// resource's physical id, which is what `Ref` returns for the type.
///
/// One Systems Manager no longer holds (`DOES_NOT_EXIST`, judged on the CODE and never on a
/// message that carries the request's own values) is already in the state the delete asks for.
pub(super) async fn delete_ssm_maintenance_window(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({ WINDOW_ID: physical_resource_id });
    match call_ssm(ctx, region, DELETE_MAINTENANCE_WINDOW, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == DOES_NOT_EXIST => Ok(()),
        Err(refusal) => Err(handler_refusal(DELETE_MAINTENANCE_WINDOW, refusal)),
    }
}

/// The window's configuration as Systems Manager reports it, for drift detection: the members
/// `GetMaintenanceWindow` answers for the id that is this resource's physical id, under the
/// property names the type declares — which are the same names. One that service no longer
/// holds was deleted, which is what `None` reports.
pub(super) async fn describe_ssm_maintenance_window(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({ WINDOW_ID: physical_resource_id });
    match call_ssm(ctx, region, GET_MAINTENANCE_WINDOW, &request).await {
        Ok(answer) => {
            let reported: Vec<(&str, &str)> = WINDOW_MEMBERS
                .iter()
                .map(|member| (*member, *member))
                .collect();
            Ok(Some(reported_as_properties(&answer, &reported)))
        }
        Err(refusal) if refusal.code == DOES_NOT_EXIST => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Register the target an `AWS::SSM::MaintenanceWindowTarget` declares with the window its
/// `WindowId` names, so a client that deployed the stack and then calls
/// `ssm describe-maintenance-window-targets` for that window reads the target back.
///
/// The id Systems Manager minted for the target REPLACES the stand-in the naming rules
/// computed, the same way the window's does.
pub(super) async fn create_ssm_maintenance_window_target(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = declared_request(&resource.properties, TARGET_MEMBERS);
    let answered = call_ssm(ctx, region, REGISTER_TARGET, &Value::Object(request))
        .await
        .map_err(|refusal| handler_refusal(REGISTER_TARGET, refusal))?;
    let window_target_id = answered_id(&answered, WINDOW_TARGET_ID, "maintenance window target")?;
    Ok(Created {
        physical_resource_id: Some(window_target_id),
        attributes: BTreeMap::new(),
    })
}

/// The same properties `UpdateMaintenanceWindowTarget` takes
/// (`smithy_query(operation="UpdateMaintenanceWindowTarget")`), which is every one of the
/// register's but the two that ADDRESS the target rather than being values of it: `WindowId`
/// is the window it belongs to and `ResourceType` the kind of target it is, neither a member
/// of that call, which is why `template::replacement_properties` names both for this type.
const UPDATED_TARGET_MEMBERS: &[&str] = &["Description", "Name", "OwnerInformation", "Targets"];

/// Deregister the target a stack registered, addressed the way that service addresses one: by
/// the WINDOW it belongs to and the id the register minted for it. Only the resource's own
/// record carries both — the physical id is the target id alone — so the delete takes the
/// record.
///
/// A target that service no longer holds, and a window it no longer holds, each answer
/// `DOES_NOT_EXIST`, which is already the state the delete asks for.
pub(super) async fn delete_ssm_maintenance_window_target(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let Some(window_id) = declared_window_id(resource) else {
        // The window the target belongs to is the one its own declaration names, and a
        // resource whose declaration names none names no target to deregister either.
        return Ok(());
    };
    let request = serde_json::json!({
        WINDOW_ID: window_id,
        WINDOW_TARGET_ID: resource.physical_resource_id.clone(),
    });
    match call_ssm(ctx, region, DEREGISTER_TARGET, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == DOES_NOT_EXIST => Ok(()),
        Err(refusal) => Err(handler_refusal(DEREGISTER_TARGET, refusal)),
    }
}

/// The target's configuration as Systems Manager reports it, for drift detection.
///
/// That service publishes no read of ONE target, so the target is read out of its WINDOW's own
/// listing, by the id the register minted — the same position Amazon Braket's spending limits
/// and X-Ray's sampling rules are in. A window that service no longer holds, and a window that
/// holds no such target, each report the target as deleted (`None`).
pub(super) async fn describe_ssm_maintenance_window_target(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Some(window_id) = declared_window_id(resource) else {
        return Ok(None);
    };
    let request = serde_json::json!({ WINDOW_ID: window_id });
    let answered = match call_ssm(ctx, region, DESCRIBE_TARGETS, &request).await {
        Ok(answer) => answer,
        Err(refusal) if refusal.code == DOES_NOT_EXIST => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(held) = answered
        .get("Targets")
        .and_then(Value::as_array)
        .and_then(|targets| {
            targets.iter().find(|target| {
                reported_text(target, WINDOW_TARGET_ID).as_deref()
                    == Some(resource.physical_resource_id.as_str())
            })
        })
    else {
        return Ok(None);
    };
    let reported: Vec<(&str, &str)> = TARGET_MEMBERS
        .iter()
        .map(|member| (*member, *member))
        .collect();
    Ok(Some(reported_as_properties(held, &reported)))
}

/// The `WindowId` a target's own declaration states: the window it was registered with, which
/// is the other half of its address.
fn declared_window_id(resource: &StoredResource) -> Option<String> {
    reported_text(&resource.properties, WINDOW_ID).filter(|id| !id.is_empty())
}

/// The `AWS::SSM::MaintenanceWindowTask` properties the register takes under the SAME member
/// name (`smithy_query(operation="RegisterTaskWithMaintenanceWindow")`): the window the task
/// belongs to, what it runs and how, the targets it runs against, the role it runs under and
/// the concurrency it is held to.
///
/// `TaskInvocationParameters` and `LoggingInfo` are the two properties whose own MEMBERS are
/// spelled differently on the two sides, which [`TASK_INVOCATION_PARAMETERS`] and
/// [`LOGGING_INFO_MEMBERS`] map; every other property is a member of the same name.
const TASK_MEMBERS: &[&str] = &[
    "AlarmConfiguration",
    "CutoffBehavior",
    "Description",
    "LoggingInfo",
    "MaxConcurrency",
    "MaxErrors",
    "Name",
    "Priority",
    "ServiceRoleArn",
    "Targets",
    "TaskArn",
    "TaskInvocationParameters",
    "TaskParameters",
    "TaskType",
    "WindowId",
];

/// The same properties `UpdateMaintenanceWindowTask` takes, which is every one of the
/// register's but two: `TaskType` is a member of the register alone — no call of that service
/// turns a `RUN_COMMAND` task into an `AUTOMATION` one — and `WindowId` addresses the task
/// rather than travelling as a change to it, which is why
/// `template::replacement_properties` names both for this type.
const UPDATED_TASK_MEMBERS: &[&str] = &[
    "AlarmConfiguration",
    "CutoffBehavior",
    "Description",
    "LoggingInfo",
    "MaxConcurrency",
    "MaxErrors",
    "Name",
    "Priority",
    "ServiceRoleArn",
    "Targets",
    "TaskArn",
    "TaskInvocationParameters",
    "TaskParameters",
];

/// The property `LoggingInfo`, whose three members the type spells with the S3 noun each one
/// is and the API with the member of its own shape, as
/// `(the property's member, the request's member)`.
///
/// Source: the type's `LoggingInfo` against
/// `smithy_query(query="shape", shape="LoggingInfo",
/// model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/\
/// com-amazonaws-ssm-amazonssm.json")`, which takes the bucket as `S3BucketName`, its
/// subfolder as `S3KeyPrefix` and the Region as `S3Region` and REQUIRES the first and the
/// last, while the type publishes the three as `S3Bucket`, `S3Prefix` and `Region` — so a
/// declaration carried through unmapped is one that service refuses for the two members it
/// requires.
const LOGGING_INFO_MEMBERS: &[(&str, &str)] = &[
    ("Region", "S3Region"),
    ("S3Bucket", "S3BucketName"),
    ("S3Prefix", "S3KeyPrefix"),
];

/// The property `TaskInvocationParameters`, whose members a template spells with the resource
/// noun of the shape each one is and the API with the TASK TYPE it belongs to, as
/// `(the property's member, the request's member)`.
///
/// Source: the type's `TaskInvocationParameters` against
/// `MaintenanceWindowTaskInvocationParameters`
/// (`smithy_query(query="shape", shape="MaintenanceWindowTaskInvocationParameters")`), whose
/// four members are the four task types a maintenance window runs. The members INSIDE each one
/// are spelled identically on both sides, so only the four outer names are mapped.
const TASK_INVOCATION_PARAMETERS: &[(&str, &str)] = &[
    ("MaintenanceWindowAutomationParameters", "Automation"),
    ("MaintenanceWindowLambdaParameters", "Lambda"),
    ("MaintenanceWindowRunCommandParameters", "RunCommand"),
    ("MaintenanceWindowStepFunctionsParameters", "StepFunctions"),
];

/// Register the task an `AWS::SSM::MaintenanceWindowTask` declares with the window its
/// `WindowId` names, so a client that deployed the stack and then calls
/// `ssm get-maintenance-window-task` with the ids the stack published reads the task back.
///
/// The id Systems Manager minted for the task REPLACES the stand-in the naming rules computed,
/// the same way the window's and the target's do: it is what `Ref` resolves to, and the handle
/// every Systems Manager call on the task takes beside its window.
pub(super) async fn create_ssm_maintenance_window_task(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let request = task_request(&resource.properties, TASK_MEMBERS);
    let answered = call_ssm(ctx, region, REGISTER_TASK, &Value::Object(request))
        .await
        .map_err(|refusal| handler_refusal(REGISTER_TASK, refusal))?;
    let window_task_id = answered_id(&answered, WINDOW_TASK_ID, "maintenance window task")?;
    Ok(Created {
        physical_resource_id: Some(window_task_id),
        attributes: BTreeMap::new(),
    })
}

/// Deregister the task a stack registered, addressed the way that service addresses one: by
/// the WINDOW it belongs to and the id the register minted for it. Only the resource's own
/// record carries both — the physical id is the task id alone — so the delete takes the record.
///
/// A task that service no longer holds, and a window it no longer holds, each answer
/// `DOES_NOT_EXIST`, which is already the state the delete asks for.
pub(super) async fn delete_ssm_maintenance_window_task(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let Some(window_id) = declared_window_id(resource) else {
        return Ok(());
    };
    let request = serde_json::json!({
        WINDOW_ID: window_id,
        WINDOW_TASK_ID: resource.physical_resource_id.clone(),
    });
    match call_ssm(ctx, region, DEREGISTER_TASK, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == DOES_NOT_EXIST => Ok(()),
        Err(refusal) => Err(handler_refusal(DEREGISTER_TASK, refusal)),
    }
}

/// The task's configuration as Systems Manager reports it, for drift detection: what
/// `GetMaintenanceWindowTask` answers for the window-and-task pair the record carries, under
/// the property names the type declares — which are the same names. A task that service no
/// longer holds, and a window it no longer holds, each report the task as deleted (`None`).
pub(super) async fn describe_ssm_maintenance_window_task(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let Some(window_id) = declared_window_id(resource) else {
        return Ok(None);
    };
    let request = serde_json::json!({
        WINDOW_ID: window_id,
        WINDOW_TASK_ID: resource.physical_resource_id.clone(),
    });
    match call_ssm(ctx, region, GET_TASK, &request).await {
        Ok(answer) => {
            let reported: Vec<(&str, &str)> = TASK_MEMBERS
                .iter()
                // The read answers the task's invocation parameters under the API's own
                // member names, which are not the ones the type declares
                // ([`TASK_INVOCATION_PARAMETERS`]), so that property is left out of the
                // comparison rather than reported under a shape the declaration never had.
                .filter(|member| **member != "TaskInvocationParameters")
                .map(|member| (*member, *member))
                .collect();
            let mut properties = reported_as_properties(&answer, &reported);
            // ...and it answers the logging destination under that API's own member names
            // too, which ARE the three the type publishes under other names
            // ([`LOGGING_INFO_MEMBERS`]): reported under the names the DECLARATION states, so
            // a task carrying exactly what the template asked for is not read back as drifted.
            if let Some(logging) = properties.get("LoggingInfo").cloned() {
                if let Some(members) = properties.as_object_mut() {
                    members.insert(
                        "LoggingInfo".to_string(),
                        as_declared_members(&logging, LOGGING_INFO_MEMBERS),
                    );
                }
            }
            Ok(Some(properties))
        }
        Err(refusal) if refusal.code == DOES_NOT_EXIST => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The request one task declaration describes: the members named identically on both sides,
/// each exactly as the declaration resolved it, with the two properties whose own MEMBERS the
/// two sides spell differently carried under the names that request takes them by
/// ([`TASK_INVOCATION_PARAMETERS`], [`LOGGING_INFO_MEMBERS`]).
fn task_request(properties: &Value, members: &[&str]) -> Map<String, Value> {
    let mut request = declared_request(properties, members);
    for (property, table) in [
        ("TaskInvocationParameters", TASK_INVOCATION_PARAMETERS),
        ("LoggingInfo", LOGGING_INFO_MEMBERS),
    ] {
        if let Some(declared) = request.get(property).cloned() {
            request.insert(property.to_string(), as_request_members(&declared, table));
        }
    }
    request
}

/// One declared document under the member names the REQUEST spells them with: each member the
/// table names carried under its counterpart there.
fn as_request_members(declared: &Value, table: &'static [(&'static str, &'static str)]) -> Value {
    renamed_members(declared, |property| {
        table
            .iter()
            .find(|(declared_member, _)| *declared_member == property)
            .map(|(_, member)| *member)
    })
}

/// ...and the way back: one ANSWERED document under the member names the TYPE spells them
/// with, which is what a declaration states and so what a drift read has to compare against.
fn as_declared_members(
    answered: &Value,
    table: &'static [(&'static str, &'static str)],
) -> Value {
    renamed_members(answered, |member| {
        table
            .iter()
            .find(|(_, request_member)| *request_member == member)
            .map(|(property, _)| *property)
    })
}

/// One document with each member the lookup renames carried under the name it answers, in the
/// order the document states them.
///
/// A member the lookup does not know is carried through untouched: it is the declaration's (or
/// that service's), and a value one side refuses is reported as its own refusal rather than
/// silently dropped. A value that is not a structure at all is left exactly as it stands.
fn renamed_members(document: &Value, renamed: impl Fn(&str) -> Option<&'static str>) -> Value {
    let Some(members) = document.as_object() else {
        return document.clone();
    };
    let mut mapped = Map::new();
    for (name, value) in members {
        let under = renamed(name).unwrap_or(name.as_str());
        mapped.insert(under.to_string(), value.clone());
    }
    Value::Object(mapped)
}
