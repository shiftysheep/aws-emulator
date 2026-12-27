// SPDX-License-Identifier: CC0-1.0

//! What a stack does with the AWS Systems Manager MAINTENANCE WINDOW types a CHANGED
//! declaration names, and with the one task property whose members that service spells its own
//! way, end to end over the awsQuery wire.
//!
//! RULE (the declaration reaches that service as it spells it): every property of a maintenance
//! window, of a target registered with one and of a task registered with one is carried to AWS
//! Systems Manager under the member name THAT service's own call takes — including the members
//! INSIDE a property whose structure the two sides spell differently — so the resource the
//! stack reports created carries what the declaration asked for and is never failed over a
//! member the template never had.
//!
//! RULE (a change reaches the resource the stack already has): a type whose owning service
//! publishes a call that changes the resource where it stands has a changed declaration applied
//! through that call — `UpdateMaintenanceWindow` for the window, `UpdateMaintenanceWindowTarget`
//! for the target, `UpdateMaintenanceWindowTask` for the task — so the stack reaches
//! `UPDATE_COMPLETE`, the resource keeps the identifier the stack published (`Ref` and
//! `Fn::GetAtt` answer the same value after the change as before), and that service's own read
//! reports the changed value. Only a property no call of that service can change is create-only,
//! which CloudFormation applies by REPLACING the resource.
//!
//! The rows of [`a_changed_declaration_is_carried_to_the_resource_the_stack_has`] differ along
//! what the second rule generalises over: WHICH of the three types the changed property belongs
//! to, and what KIND of member it is — a label the resource carried nothing for, a label it
//! already had, a member the create REQUIRES (so the whole declaration has to be restated for
//! it), a scalar, and the criteria LIST a target selects nodes by.
//!
//! [`every_read_of_the_stack_reports_a_status_until_it_settles`] holds the pair of rules to what
//! a client waiting on such a deploy sees: every `DescribeStacks` read of the stack carries a
//! `StackStatus`, from the first read after the call to the TERMINAL one each operation reaches.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router_with_engine, settled_stack, xml_text, xml_texts, REGION,
};
use crate::update_rollback_recovery::ssm;

/// The stack-level logical ids every template below declares.
const WINDOW: &str = "Window";
const TARGET: &str = "Target";
const TASK: &str = "Task";

/// The statuses a stack operation of this suite must settle in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The managed node a target of this suite selects, and the one a changed declaration selects
/// instead: a target's criteria are a LIST, so changing it is a change of the list's own
/// contents rather than of a scalar.
const FIRST_NODE: &str = "i-0123456789abcdef0";
const SECOND_NODE: &str = "i-0fedcba9876543210";

/// One declaration of the three resources, in the revision a row asks for.
///
/// Every member a row varies is a parameter of this one template, so the rows differ by the
/// property under test alone.
struct Declaration {
    window_description: Option<&'static str>,
    window_schedule: &'static str,
    window_duration: u32,
    window_timezone: Option<&'static str>,
    target_name: &'static str,
    target_description: Option<&'static str>,
    target_owner: Option<&'static str>,
    target_node: &'static str,
    task_priority: u32,
}

impl Declaration {
    /// The revision every row starts from: the stack as it was CREATED.
    fn deployed() -> Self {
        Self {
            window_description: None,
            window_schedule: "cron(0 3 ? * SUN *)",
            window_duration: 2,
            window_timezone: None,
            target_name: "patch-estate",
            target_description: None,
            target_owner: None,
            target_node: FIRST_NODE,
            task_priority: 1,
        }
    }

    /// The template this revision describes.
    fn template(&self) -> String {
        let mut window = json!({
            "Name": "weekly-patch-window",
            "Schedule": self.window_schedule,
            "Duration": self.window_duration,
            "Cutoff": 1,
            "AllowUnassociatedTargets": true,
        });
        if let Some(description) = self.window_description {
            window["Description"] = json!(description);
        }
        if let Some(timezone) = self.window_timezone {
            window["ScheduleTimezone"] = json!(timezone);
        }
        let mut target = json!({
            "WindowId": {"Ref": WINDOW},
            "ResourceType": "INSTANCE",
            "Name": self.target_name,
            "Targets": [{"Key": "InstanceIds", "Values": [self.target_node]}],
        });
        if let Some(description) = self.target_description {
            target["Description"] = json!(description);
        }
        if let Some(owner) = self.target_owner {
            target["OwnerInformation"] = json!(owner);
        }
        json!({
            "Resources": {
                WINDOW: {"Type": "AWS::SSM::MaintenanceWindow", "Properties": window},
                TARGET: {"Type": "AWS::SSM::MaintenanceWindowTarget", "Properties": target},
                TASK: {
                    "Type": "AWS::SSM::MaintenanceWindowTask",
                    "Properties": {
                        "WindowId": {"Ref": WINDOW},
                        "Name": "weekly-patch-task",
                        "TaskArn": "AWS-RunPatchBaseline",
                        "TaskType": "RUN_COMMAND",
                        "Priority": self.task_priority,
                        "MaxConcurrency": "2",
                        "MaxErrors": "1",
                        "Targets": [{"Key": "WindowTargetIds", "Values": [{"Ref": TARGET}]}],
                    }
                }
            },
            "Outputs": {
                "WindowId": {"Value": {"Ref": WINDOW}},
                "TargetId": {"Value": {"Fn::GetAtt": [TARGET, "Id"]}},
                "TaskId": {"Value": {"Fn::GetAtt": [TASK, "Id"]}},
            }
        })
        .to_string()
    }
}

/// One row: the revision it deploys over the created stack, and what AWS Systems Manager must
/// then report for the resource the change was about.
struct Row {
    case: &'static str,
    /// The revision, built by changing the deployed one.
    revise: fn(&mut Declaration),
    /// Where the changed value must show up, as the read that reports it and the
    /// `(member, value)` pair it must carry.
    reported: fn(&Reported) -> Vec<(&'static str, Value)>,
}

/// What the three reads of that service answered for the stack's three resources, so a row
/// states which of them carries its changed value.
struct Reported {
    window: Value,
    target: Value,
    task: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // A label the window carried nothing for at all.
            case: "the window's description, which the create stated none of",
            revise: |declared| declared.window_description = Some("the weekly patch window"),
            reported: |reported| {
                vec![(
                    "Description",
                    reported.window.get("Description").cloned().unwrap_or_default(),
                )]
            },
        },
        Row {
            // Two members the create REQUIRES, so the change is only applied if the whole
            // declaration is restated to that service.
            case: "the window's schedule and duration, which the create requires",
            revise: |declared| {
                declared.window_schedule = "cron(0 5 ? * SAT *)";
                declared.window_duration = 6;
            },
            reported: |reported| {
                vec![
                    (
                        "Schedule",
                        reported.window.get("Schedule").cloned().unwrap_or_default(),
                    ),
                    (
                        "Duration",
                        reported.window.get("Duration").cloned().unwrap_or_default(),
                    ),
                ]
            },
        },
        Row {
            case: "the time zone the window's schedule is read in",
            revise: |declared| declared.window_timezone = Some("America/Los_Angeles"),
            reported: |reported| {
                vec![(
                    "ScheduleTimezone",
                    reported
                        .window
                        .get("ScheduleTimezone")
                        .cloned()
                        .unwrap_or_default(),
                )]
            },
        },
        Row {
            case: "the target's name, a label it already carried",
            revise: |declared| declared.target_name = "renamed-patch-estate",
            reported: |reported| {
                vec![(
                    "Name",
                    reported.target.get("Name").cloned().unwrap_or_default(),
                )]
            },
        },
        Row {
            case: "the target's description and owner information, which it carried none of",
            revise: |declared| {
                declared.target_description = Some("every node of the estate");
                declared.target_owner = Some("platform-team");
            },
            reported: |reported| {
                vec![
                    (
                        "Description",
                        reported
                            .target
                            .get("Description")
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    (
                        "OwnerInformation",
                        reported
                            .target
                            .get("OwnerInformation")
                            .cloned()
                            .unwrap_or_default(),
                    ),
                ]
            },
        },
        Row {
            // The criteria are a LIST of structures, which the register requires: the change is
            // the list's own contents.
            case: "the criteria list the target selects its nodes by",
            revise: |declared| declared.target_node = SECOND_NODE,
            reported: |reported| {
                vec![(
                    "Targets",
                    reported.target.get("Targets").cloned().unwrap_or_default(),
                )]
            },
        },
        Row {
            // The TASK, whose own update arm this suite drives through the same path.
            case: "the priority the task runs at",
            revise: |declared| declared.task_priority = 7,
            reported: |reported| {
                vec![(
                    "Priority",
                    reported.task.get("Priority").cloned().unwrap_or_default(),
                )]
            },
        },
    ]
}

/// The three ids the stack published: `(window, target, task)`, read off the settled stack's
/// outputs.
fn published_ids(described: &str) -> (String, String, String) {
    let keys = xml_texts(described, "OutputKey");
    let values = xml_texts(described, "OutputValue");
    let of = |wanted: &str| {
        keys.iter()
            .zip(values.iter())
            .find(|(key, _)| key.as_str() == wanted)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    (of("WindowId"), of("TargetId"), of("TaskId"))
}

/// What AWS Systems Manager reports for the three resources the stack created, each read
/// through that service's own wire by the ids the stack published.
async fn reported(
    router: &MultiServiceRouter,
    case: &str,
    ids: &(String, String, String),
) -> Reported {
    let (window_id, target_id, task_id) = ids;
    let (code, window) = ssm(router, "GetMaintenanceWindow", &json!({"WindowId": window_id})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetMaintenanceWindow({window_id}) must answer 200, got {code} {window}"
    );
    let (code, targets) = ssm(
        router,
        "DescribeMaintenanceWindowTargets",
        &json!({"WindowId": window_id}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeMaintenanceWindowTargets({window_id}) must answer 200, got \
         {code} {targets}"
    );
    let target = targets
        .get("Targets")
        .and_then(Value::as_array)
        .and_then(|held| {
            held.iter()
                .find(|held| {
                    held.get("WindowTargetId").and_then(Value::as_str) == Some(target_id.as_str())
                })
                .cloned()
        })
        .unwrap_or_default();
    assert!(
        target.is_object(),
        "case {case:?}: expected the window to hold the target {target_id}, got {targets}"
    );
    let (code, task) = ssm(
        router,
        "GetMaintenanceWindowTask",
        &json!({"WindowId": window_id, "WindowTaskId": task_id}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetMaintenanceWindowTask({task_id}) must answer 200, got {code} {task}"
    );
    Reported {
        window,
        target,
        task,
    }
}

#[tokio::test]
async fn a_changed_declaration_is_carried_to_the_resource_the_stack_has() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let stack = format!("mw-change-{index}");
        let (router, _engine) = router_with_engine();

        let (code, created) = create_stack(
            &router,
            &stack,
            &Declaration::deployed().template(),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, &stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled, CREATE_COMPLETE,
            "case {case:?}: expected {CREATE_COMPLETE}, got {settled:?} with the events \
             {:?}",
            failure_reasons(&router, &stack).await
        );
        let created_ids = published_ids(&described);
        assert!(
            created_ids.0.starts_with("mw-") && !created_ids.1.is_empty(),
            "case {case:?}: expected the window and target ids that service minted, got \
             {created_ids:?}"
        );

        let mut revised = Declaration::deployed();
        (row.revise)(&mut revised);
        let (code, updated) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &stack),
                member("TemplateBody", &revised.template()),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
        );
        let described = settled_stack(case, &router, REGION, &stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled, UPDATE_COMPLETE,
            "case {case:?}: expected {UPDATE_COMPLETE}, got {settled:?} with the events {:?}",
            failure_reasons(&router, &stack).await
        );

        // The resources the change was applied to are the ones the stack already had: the
        // identifiers it publishes for them did not move.
        let updated_ids = published_ids(&described);
        assert_eq!(
            updated_ids, created_ids,
            "case {case:?}: expected the stack to keep the ids it published, got {updated_ids:?}"
        );

        // ...and that service reports the changed value for them.
        let held = reported(&router, case, &updated_ids).await;
        for (reported_member, value) in (row.reported)(&held) {
            let expected = declared_value(&revised, reported_member);
            assert_eq!(
                value, expected,
                "case {case:?}: expected Systems Manager to report {reported_member} as \
                 {expected}, got {value}"
            );
        }
    }
}

/// The value the revision under test declares for `member`, as that service reports it.
fn declared_value(revised: &Declaration, member: &str) -> Value {
    match member {
        "Description" => json!(revised
            .window_description
            .or(revised.target_description)
            .unwrap_or_default()),
        "Schedule" => json!(revised.window_schedule),
        "Duration" => json!(revised.window_duration),
        "ScheduleTimezone" => json!(revised.window_timezone.unwrap_or_default()),
        "Name" => json!(revised.target_name),
        "OwnerInformation" => json!(revised.target_owner.unwrap_or_default()),
        "Targets" => json!([{"Key": "InstanceIds", "Values": [revised.target_node]}]),
        "Priority" => json!(revised.task_priority),
        other => panic!("the row names a member this table does not state: {other}"),
    }
}

/// Every `ResourceStatusReason` the stack recorded on a FAILED event, which is what says why an
/// operation of this suite did not settle where it had to.
async fn failure_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, events) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    crate::harness::xml_blocks(&events, "member")
        .into_iter()
        .filter(|event| {
            xml_text(event, "ResourceStatus")
                .unwrap_or_default()
                .ends_with("_FAILED")
        })
        .filter_map(|event| xml_text(&event, "ResourceStatusReason"))
        .collect()
}

/// The bucket the task's logs are written to, and the subfolder inside it: the three members of
/// the type's `LoggingInfo` are spelled `S3Bucket`, `S3Prefix` and `Region`, and the three of
/// the API's own `LoggingInfo` shape `S3BucketName`, `S3KeyPrefix` and `S3Region`.
const LOG_BUCKET: &str = "maintenance-window-task-logs";
const LOG_PREFIX: &str = "weekly/patch";

/// How long [`every_read_of_the_stack_reports_a_status_until_it_settles`] waits for the stack to
/// settle, and how often it looks: the same generous deadline the shared waiter allows, since
/// what it asserts is the CONDITION — a status that is not an operation in flight — and never
/// the time it took.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
const SETTLE_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// Poll `DescribeStacks` the way a client's waiter does and answer every `StackStatus` it
/// reported, in order, up to and including the one the operation settled on.
async fn statuses_until_settled(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<String> {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (code, described) =
            call(router, "DescribeStacks", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: every read of a stack that exists must answer 200, got {code} \
             {described}"
        );
        let reported = xml_text(&described, "StackStatus").unwrap_or_default();
        assert!(
            !reported.is_empty(),
            "case {case:?}: every read of a stack that exists must report a StackStatus, got \
             {described}"
        );
        if seen.last() != Some(&reported) {
            seen.push(reported.clone());
        }
        if !reported.ends_with("_IN_PROGRESS") {
            return seen;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, saw {seen:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn every_read_of_the_stack_reports_a_status_until_it_settles() {
    const CASE: &str = "a stack of a window, a target and a task, created and then changed";
    const STACK: &str = "mw-stack-status";
    let (router, _engine) = router_with_engine();

    let (code, created) = create_stack(
        &router,
        STACK,
        &Declaration::deployed().template(),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: CreateStack must answer 200, got {code} {created}"
    );
    // Every read from the first one on carries a status, and the sequence ENDS in a terminal
    // one: a stack operation is always driven to a conclusion a client can branch on.
    let through_the_create = statuses_until_settled(&router, CASE, STACK).await;
    assert_eq!(
        through_the_create.last().map(String::as_str),
        Some(CREATE_COMPLETE),
        "case {CASE:?}: expected the create to end in {CREATE_COMPLETE}, saw \
         {through_the_create:?} with the events {:?}",
        failure_reasons(&router, STACK).await
    );

    let mut revised = Declaration::deployed();
    revised.window_description = Some("the window the change describes");
    revised.target_description = Some("the target the change describes");
    let (code, updated) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", STACK),
            member("TemplateBody", &revised.template()),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: UpdateStack must answer 200, got {code} {updated}"
    );
    let through_the_update = statuses_until_settled(&router, CASE, STACK).await;
    assert_eq!(
        through_the_update.last().map(String::as_str),
        Some(UPDATE_COMPLETE),
        "case {CASE:?}: expected the change to end in {UPDATE_COMPLETE}, saw \
         {through_the_update:?} with the events {:?}",
        failure_reasons(&router, STACK).await
    );
}

#[tokio::test]
async fn the_logging_destination_a_task_declares_reaches_systems_manager() {
    const CASE: &str = "a task writing its execution logs to a bucket";
    const STACK: &str = "mw-task-logging";
    let (router, _engine) = router_with_engine();

    let template = json!({
        "Resources": {
            WINDOW: {
                "Type": "AWS::SSM::MaintenanceWindow",
                "Properties": {
                    "Name": "logged-patch-window",
                    "Schedule": "cron(0 3 ? * SUN *)",
                    "Duration": 2,
                    "Cutoff": 1,
                    "AllowUnassociatedTargets": true,
                }
            },
            TASK: {
                "Type": "AWS::SSM::MaintenanceWindowTask",
                "Properties": {
                    "WindowId": {"Ref": WINDOW},
                    "Name": "logged-patch-task",
                    "TaskArn": "AWS-RunPatchBaseline",
                    "TaskType": "RUN_COMMAND",
                    "Priority": 1,
                    "MaxConcurrency": "1",
                    "MaxErrors": "1",
                    "Targets": [{"Key": "InstanceIds", "Values": [FIRST_NODE]}],
                    "LoggingInfo": {
                        "S3Bucket": LOG_BUCKET,
                        "S3Prefix": LOG_PREFIX,
                        "Region": REGION,
                    },
                }
            }
        },
        "Outputs": {
            "WindowId": {"Value": {"Ref": WINDOW}},
            "TaskId": {"Value": {"Fn::GetAtt": [TASK, "Id"]}},
        }
    })
    .to_string();

    let (code, created) = create_stack(&router, STACK, &template, &[]).await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: CreateStack must answer 200, got {code} {created}"
    );
    let described = settled_stack(CASE, &router, REGION, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {CASE:?}: expected {CREATE_COMPLETE} — every member of the declaration is one \
         that service's own call takes — got {settled:?} with the events {:?}",
        failure_reasons(&router, STACK).await
    );

    let (window_id, _, task_id) = published_ids(&described);
    let (code, task) = ssm(
        &router,
        "GetMaintenanceWindowTask",
        &json!({"WindowId": window_id, "WindowTaskId": task_id}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {CASE:?}: GetMaintenanceWindowTask({task_id}) must answer 200, got {code} {task}"
    );
    // The destination reached that service under ITS member names, which is what the read
    // reports it under.
    for (api_member, declared) in [
        ("S3BucketName", LOG_BUCKET),
        ("S3KeyPrefix", LOG_PREFIX),
        ("S3Region", REGION),
    ] {
        let held = task
            .pointer(&format!("/LoggingInfo/{api_member}"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            held, declared,
            "case {CASE:?}: expected LoggingInfo.{api_member} to be {declared:?}, got \
             {held:?} in {task}"
        );
    }
}
