// SPDX-License-Identifier: CC0-1.0

//! What EventBridge Scheduler is left holding once a stack that declared an
//! `AWS::Scheduler::ScheduleGroup` reports it deleted.
//!
//! RULE: a resource CloudFormation reports deleted is one the owning service no longer
//! holds, so the deletion of a schedule group is only ACCEPTED while that service still
//! reports it (`DeleteScheduleGroup`: "When you delete a group, it remains in a DELETING
//! state until all of its associated schedules are deleted … This operation is eventually
//! consistent") and the stack rests `DELETE_COMPLETE` only once the group and every schedule
//! it held are gone — a later read of either answering HTTP 404 `ResourceNotFoundException`,
//! the group named by a read addressed at it and the schedule named by one addressed at a
//! schedule of a group that still exists. A group never RESTS in the transient state: no
//! read after the stack is reported deleted reports one.
//!
//! The rows differ along what the rule generalises over: how many schedules the group held
//! when the teardown reached it (none, one, several), where those schedules came from (the
//! stack's own declarations, and one a client of that service created in the group outside
//! the stack, which the cascade takes with the group), whether the stack also declared a
//! schedule in the implicit `default` group — which the group's removal must NOT take with
//! it, and whose own delete names the schedule rather than its group — and the form of the
//! group's name (a plain one, one at the modelled 64-character maximum, one carrying every
//! punctuation `ScheduleGroupName` admits, a digit-led one).
//!
//! Two services have to agree for any of it to hold — CloudFormation decides what is deleted
//! and when the stack is reported deleted, EventBridge Scheduler holds the group and answers
//! for it — so that service is mounted beside CloudFormation on the one engine, as the other
//! suites of this target that deploy another service's resource do.
//!
//! Nothing here waits out a span: every stack is polled until it rests in a terminal status
//! or the shared, generous deadline passes.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_stack, member, settled_stack, xml_text, REGION};

/// The group every schedule lands in when a declaration names none: "if you omit this, the
/// default schedule group is used" (`CreateSchedule$GroupName`).
const DEFAULT_GROUP: &str = "default";

/// The queue a schedule's target names. A value of the caller's: nothing here turns on the
/// queue existing, and every schedule below is `DISABLED` with a month-long expression, so
/// no occurrence of one is ever delivered.
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:orders";

/// The error EventBridge Scheduler answers a read of a group or a schedule it does not hold
/// with (`GetScheduleGroup`/`GetSchedule`: `ResourceNotFoundException`, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, the EventBridge Scheduler that owns
/// both `AWS::Scheduler::*` types, and the IAM a schedule's execution role is resolved
/// against.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_scheduler_awschronosservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One restJson1 call against EventBridge Scheduler's own front door.
async fn scheduler(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = match body {
        Some(json) => bytes::Bytes::from(json.to_string()),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("scheduler.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scheduler/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(payload)
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let code = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (code, parsed)
}

/// The wire error code restJson1 states in `__type`, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `Message` a restJson1 error carries. The envelope spells it `Message`; `message` is
/// read too, so a case asserts the TEXT rather than the casing.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// What a read addressed at a schedule GROUP that does not exist states.
fn group_is_gone(name: &str) -> String {
    format!("Schedule group {name} does not exist.")
}

/// What a read addressed at a SCHEDULE of a group that exists states when the group holds no
/// schedule of that name.
fn schedule_is_gone(name: &str) -> String {
    format!("Schedule {name} does not exist.")
}

/// The execution role every schedule below names, trusted by the service that invokes one.
fn role_declaration() -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"Service": "scheduler.amazonaws.com"},
                    "Action": "sts:AssumeRole",
                }],
            },
        },
    })
}

/// One `AWS::Scheduler::Schedule` declaration. `group` names the group it belongs in — an
/// intrinsic reading the stack's own group, which is what makes the schedule DEPEND on it, so
/// the teardown reaches the schedule before the group it sits in. `None` leaves the schedule
/// in the implicit `default` group.
fn schedule_declaration(name: &str, group: Option<&str>) -> Value {
    let mut properties = json!({
        "Name": name,
        "ScheduleExpression": "rate(30 days)",
        "FlexibleTimeWindow": {"Mode": "OFF"},
        "State": "DISABLED",
        "Target": {
            "Arn": QUEUE,
            "RoleArn": {"Fn::GetAtt": ["LaunchRole", "Arn"]},
        },
    });
    if group.is_some() {
        properties["GroupName"] = json!({"Ref": "Pool"});
    }
    json!({"Type": "AWS::Scheduler::Schedule", "Properties": properties})
}

/// A `CreateSchedule` body for a schedule a CLIENT of EventBridge Scheduler creates in
/// `group` — one the stack never declared, which the group's removal must take with it.
fn client_schedule(group: &str, role_arn: &str) -> Value {
    json!({
        "GroupName": group,
        "ScheduleExpression": "rate(30 days)",
        "FlexibleTimeWindow": {"Mode": "OFF"},
        "State": "DISABLED",
        "Target": {"Arn": QUEUE, "RoleArn": role_arn},
    })
}

/// One row: a stack declaring a schedule group, the schedules that are in it when the
/// teardown reaches it, and the schedule the stack leaves in the `default` group.
struct Row {
    case: &'static str,
    stack: &'static str,
    group: &'static str,
    /// Schedules the stack declares IN the group.
    declared: &'static [&'static str],
    /// Schedules a client of EventBridge Scheduler creates in the group outside the stack.
    client_made: &'static [&'static str],
    /// A schedule the stack declares in the implicit `default` group.
    ungrouped: Option<&'static str>,
}

/// The template `row` deploys: the execution role, the group, and whichever schedules the row
/// declares, publishing the role's ARN so a client of that service can create a schedule in
/// the group with the same role.
fn template(row: &Row) -> String {
    let mut resources = Map::new();
    resources.insert("LaunchRole".to_string(), role_declaration());
    resources.insert(
        "Pool".to_string(),
        json!({
            "Type": "AWS::Scheduler::ScheduleGroup",
            "Properties": {"Name": row.group},
        }),
    );
    for (index, name) in row.declared.iter().enumerate() {
        resources.insert(
            format!("Pooled{index}"),
            schedule_declaration(name, Some(row.group)),
        );
    }
    if let Some(name) = row.ungrouped {
        resources.insert(
            "Ungrouped".to_string(),
            schedule_declaration(name, None),
        );
    }
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {
            "PoolRef": {"Value": {"Ref": "Pool"}},
            "RoleArn": {"Value": {"Fn::GetAtt": ["LaunchRole", "Arn"]}},
        },
    })
    .to_string()
}

/// The outputs of a settled `DescribeStacks` body, keyed by `OutputKey`.
fn outputs_of(described: &str) -> std::collections::BTreeMap<String, String> {
    crate::harness::xml_blocks(described, "member")
        .into_iter()
        .filter_map(|entry| {
            Some((
                xml_text(&entry, "OutputKey")?,
                xml_text(&entry, "OutputValue").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The rows, spanning what the rule generalises over (see this module's docs).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a group holding no schedule at all, its name at the modelled 64-character \
                   maximum",
            stack: "scheduler-teardown-empty",
            // `ScheduleGroupName` is `@length 1..64`
            // (`smithy_query(query="shape", shape="com.amazonaws.scheduler#ScheduleGroupName")`).
            group: "teardown-at-the-sixty-four-character-maximum-for-a-group-name-xy",
            declared: &[],
            client_made: &[],
            ungrouped: None,
        },
        Row {
            case: "a group holding two of the stack's own schedules, beside one the stack left \
                   in the default group; a name carrying every punctuation the pattern admits",
            stack: "scheduler-teardown-pooled",
            // `^[0-9a-zA-Z-_.]+$`, the member's modelled `@pattern`.
            group: "teardown.group-2_x",
            declared: &["first-pooled", "second.pooled_2"],
            client_made: &[],
            ungrouped: Some("ungrouped-teardown"),
        },
        Row {
            case: "a group holding one of the stack's schedules and one a client created in it \
                   outside the stack, under a digit-led name",
            stack: "scheduler-teardown-cascade",
            group: "9teardown-cascade",
            declared: &["pooled-by-the-stack"],
            client_made: &["made-by-a-client"],
            ungrouped: None,
        },
    ]
}

#[tokio::test]
async fn a_deleted_stacks_schedule_group_is_gone_from_the_service_that_held_it() {
    for row in rows() {
        let case = row.case;
        let group = row.group;
        let router = build_router();

        // The stack is deployed, and the group it declared is really there.
        let (status, created) = create_stack(
            &router,
            row.stack,
            &template(&row),
            &[member("Capabilities.member.1", "CAPABILITY_IAM")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {created}"
        );
        // The stack is followed by the id it published, which is what a client reads a
        // deleted stack back by.
        let stack_id = xml_text(&created, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateStack answered no StackId: {created}"));
        let described = settled_stack(case, &router, REGION, &stack_id).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: the stack must deploy, got {described}"
        );

        let (status, read) = scheduler(&router, "GET", &format!("/schedule-groups/{group}"), None)
            .await;
        assert_eq!(
            (status, read.get("State").and_then(Value::as_str)),
            (200, Some("ACTIVE")),
            "case {case:?}: the deployed group must read back ACTIVE, got {status} {read}"
        );

        // ...with whatever schedules the row puts in it, the stack's own and the one a client
        // of that service creates there.
        let role_arn = outputs_of(&described)
            .get("RoleArn")
            .cloned()
            .unwrap_or_default();
        for name in row.client_made {
            let (status, body) = scheduler(
                &router,
                "POST",
                &format!("/schedules/{name}"),
                Some(client_schedule(group, &role_arn)),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateSchedule {name} in {group} must answer 200, got {status} \
                 {body}"
            );
        }
        for name in row.declared.iter().chain(row.client_made) {
            let (status, body) = scheduler(
                &router,
                "GET",
                &format!("/schedules/{name}?groupName={group}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetSchedule {name} in {group} must answer 200 before the \
                 teardown, got {status} {body}"
            );
        }

        // The stack is deleted, and rests DELETE_COMPLETE.
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", &stack_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must answer 200, got {status} {body}"
        );
        let deleted = settled_stack(case, &router, REGION, &stack_id).await;
        assert_eq!(
            xml_text(&deleted, "StackStatus").as_deref(),
            Some("DELETE_COMPLETE"),
            "case {case:?}: the stack must report its resources deleted, got {deleted}"
        );

        // ...so EventBridge Scheduler holds no such group: a read of it is the modelled 404
        // rather than a record resting in the transient state its deletion passed through.
        let (status, read) = scheduler(&router, "GET", &format!("/schedule-groups/{group}"), None)
            .await;
        assert_eq!(
            (status, error_code(&read).as_str(), error_message(&read)),
            (404, NOT_FOUND, group_is_gone(group)),
            "case {case:?}: GetScheduleGroup must report the group gone, got {status} {read}"
        );
        let (status, listed) = scheduler(&router, "GET", "/schedule-groups", None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListScheduleGroups must answer 200, got {status} {listed}"
        );
        let reported = listed.get("ScheduleGroups").and_then(Value::as_array);
        let names: Vec<&str> = reported
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
            .collect();
        assert!(
            !names.contains(&group),
            "case {case:?}: ListScheduleGroups must not report the group, got {names:?}"
        );

        // ...and neither the schedules it held: a read of one names the GROUP, which is the
        // resource the read resolves first and the one the cascade took away.
        for name in row.declared.iter().chain(row.client_made) {
            let (status, read) = scheduler(
                &router,
                "GET",
                &format!("/schedules/{name}?groupName={group}"),
                None,
            )
            .await;
            assert_eq!(
                (status, error_code(&read).as_str(), error_message(&read)),
                (404, NOT_FOUND, group_is_gone(group)),
                "case {case:?}: GetSchedule {name} must report the group gone, got {status} \
                 {read}"
            );
        }

        // The schedule the stack left in the built-in group went with the stack's own delete
        // of it, and that group — which no stack deletes — answers for it by NAME.
        if let Some(name) = row.ungrouped {
            let (status, read) = scheduler(
                &router,
                "GET",
                &format!("/schedules/{name}?groupName={DEFAULT_GROUP}"),
                None,
            )
            .await;
            assert_eq!(
                (status, error_code(&read).as_str(), error_message(&read)),
                (404, NOT_FOUND, schedule_is_gone(name)),
                "case {case:?}: GetSchedule {name} must report the schedule gone, got {status} \
                 {read}"
            );
            let (status, read) = scheduler(
                &router,
                "GET",
                &format!("/schedule-groups/{DEFAULT_GROUP}"),
                None,
            )
            .await;
            assert_eq!(
                (status, read.get("State").and_then(Value::as_str)),
                (200, Some("ACTIVE")),
                "case {case:?}: the built-in group must survive the teardown, got {status} \
                 {read}"
            );
        }
    }
}
