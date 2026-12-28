// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares Amazon Redshift's SCHEDULE, LIMIT, ACTION and SNAPSHOT
//! types deploys: each resource is created in Amazon Redshift's own control plane under the
//! handle the stack publishes, deleting the stack takes it away — and a declaration carrying a
//! value that service refuses fails the RESOURCE with its own refusal and rolls the stack back.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so the handle the
//! stack publishes (`Ref`) resolves in that service, and what that service refuses is a FAILED
//! RESOURCE rather than a template-format error.** Two crates have to agree for that to hold
//! (CloudFormation submits the template and makes the call, Amazon Redshift serves it), so the
//! suite lives here: a crate-local test can only ever see one side of it.
//!
//! The types covered are the four this suite's stacks declare beside the cluster they are
//! about: `AWS::Redshift::SnapshotSchedule`, `AWS::Redshift::UsageLimit`,
//! `AWS::Redshift::ScheduledAction` and `AWS::Redshift::Snapshot`. The deploy rows differ along
//! what the rule generalises over: whether the declaration NAMES each resource or leaves the
//! name to CloudFormation, and — for the usage limit and the snapshot — which of the owning
//! service's own values the declaration states.
//!
//! The refusal row differs in kind, not in degree: a schedule definition written in no
//! published expression type is Amazon Redshift's own refusal, reported on the resource that
//! failed — never the `Template format error: Unrecognized resource types` a type
//! CloudFormation does not know is refused with, which no row of either table may ever see.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{block_of, elements, form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stack's resources belong
/// to.
const REGION: &str = "us-east-1";

/// How long the suite is willing to wait for a stack operation to settle, and how often it
/// looks again. Generous next to the spans in play — the stack's own clock-owed transition, a
/// created cluster's provisioning span and the span a snapshot is taken over — so a loaded
/// runner costs a loop more polls rather than failing it. Every wait below is for a CONDITION,
/// never for a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);
/// The gap between two polls of the same loop.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The admin password the cluster declares. It must never be echoed by either service.
const PASSWORD: &str = "Cfn-Redsh1ft-Pass";

/// The IAM role a scheduled action runs as. No IAM is mounted here, so nothing resolves it:
/// what this suite is about is the call CloudFormation makes, and the role is one of its
/// members.
const SCHEDULER_ROLE: &str = "arn:aws:iam::000000000000:role/RedshiftScheduler";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_redshift_redshiftserviceversion20121201::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one query-protocol operation of `service`, at `version`, with these form members.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "cloudformation", "2010-05-15", action, members).await
}

/// Call one Amazon Redshift operation over its awsQuery wire.
async fn redshift(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "redshift", "2012-12-01", action, members).await
}

/// The `DescribeStacks` body once the stack rests in a status that is not in progress, or the
/// last one read when the deadline passes. Waits for the CONDITION, looking again until the
/// stack has settled.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        let settled = opt_element(&body, "StackStatus")
            .is_some_and(|stack_status| !stack_status.ends_with("_IN_PROGRESS"));
        if settled || std::time::Instant::now() >= deadline {
            return body;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Create the stack `stack_name` from `template` and answer its settled `DescribeStacks` body.
///
/// The create itself is the first half of the rule: a template declaring these types is
/// ACCEPTED, so the types are registered ones.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every type the template declares \
         is one a template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every declared type to be recognised, got {body}"
    );
    settled_stack(router, case, stack_name).await
}

/// Why a stack's resources failed, as CloudFormation records it on the stack's own events.
async fn failure_reasons(router: &MultiServiceRouter, stack_name: &str) -> Vec<String> {
    let (_, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    elements(&body, "ResourceStatusReason")
}

/// The schedule definition every deploying row declares: "rate(12 hours)" is the very example
/// `CreateSnapshotSchedule$ScheduleDefinitions` publishes.
const SCHEDULE_DEFINITION: &str = "rate(12 hours)";

/// The schedule a deploying row's scheduled action runs on: a daily cron expression, whose
/// invocations are further apart than the hour Amazon Redshift requires between two.
const ACTION_SCHEDULE: &str = "cron(0 22 * * ? *)";

/// The ARN Amazon Redshift holds a snapshot schedule under, which is what that type's `Ref`
/// returns: `arn:aws:redshift:<region>:<account>:snapshotschedule:<identifier>`.
fn schedule_arn(identifier: &str) -> String {
    format!("arn:aws:redshift:{REGION}:{ACCOUNT}:snapshotschedule:{identifier}")
}

/// The identifier inside such an ARN — the handle every Amazon Redshift call on a schedule
/// takes.
fn schedule_identifier_of(reference: &str) -> &str {
    reference.rsplit(':').next().unwrap_or(reference)
}

/// The ARN Amazon Redshift holds a usage limit under, which is what that type's `Ref` returns:
/// `arn:aws:redshift:<region>:<account>:usagelimit:<identifier>`.
fn usage_limit_arn(identifier: &str) -> String {
    format!("arn:aws:redshift:{REGION}:{ACCOUNT}:usagelimit:{identifier}")
}

/// The ARN Amazon Redshift mints for a manual snapshot, which is what that type's `Ref`
/// returns: `arn:aws:redshift:<region>:<account>:snapshot:<cluster>/<identifier>`.
fn snapshot_arn(cluster: &str, identifier: &str) -> String {
    format!("arn:aws:redshift:{REGION}:{ACCOUNT}:snapshot:{cluster}/{identifier}")
}

/// The account every ARN this emulator mints carries (`engine::mock_account_id`).
const ACCOUNT: &str = "000000000000";

/// One row of the deploy table: a stack declaring a cluster and the four types this suite is
/// about over it.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    /// The names the declaration STATES for the schedule, the action and the snapshot, or
    /// `None` where it leaves each name to CloudFormation.
    declared_names: Option<DeclaredNames>,
    /// The `Amount` the usage limit declares, in the unit its limit type is measured in.
    amount: &'static str,
    /// The `ManualSnapshotRetentionPeriod` the snapshot declares.
    retention: &'static str,
}

/// The names one row's declaration states for the three NAMED types it declares.
struct DeclaredNames {
    schedule: &'static str,
    action: &'static str,
    snapshot: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "every resource named by the declaration",
        stack_name: "redshift-schedules-named",
        declared_names: Some(DeclaredNames {
            schedule: "StackSchedule1",
            action: "stack-pause-action",
            snapshot: "stack-snapshot-one",
        }),
        amount: "1",
        retention: "7",
    },
    Row {
        case: "every name left to CloudFormation",
        stack_name: "redshift-schedules-generated",
        declared_names: None,
        amount: "4",
        retention: "14",
    },
];

/// The logical ids every template here declares its resources under.
const CLUSTER: &str = "Warehouse";
const SCHEDULE: &str = "BackupSchedule";
const LIMIT: &str = "SpectrumLimit";
const ACTION: &str = "PauseAction";
const SNAPSHOT: &str = "Backup";

/// The template one row deploys: a cluster, a snapshot schedule, a usage limit on the
/// cluster's Redshift Spectrum usage, a scheduled action that pauses it and a manual snapshot
/// of it. Every handle is published as an output, which is what `Ref` returns for it.
fn template_of(row: &Row) -> String {
    let named = |property: &str, value: Option<&str>| match value {
        Some(value) => format!(r#","{property}":"{value}""#),
        None => String::new(),
    };
    let schedule_name = row.declared_names.as_ref().map(|names| names.schedule);
    let action_name = row.declared_names.as_ref().map(|names| names.action);
    let snapshot_name = row.declared_names.as_ref().map(|names| names.snapshot);
    format!(
        r#"{{"AWSTemplateFormatVersion":"2010-09-09","Resources":{{
          "{CLUSTER}":{{"Type":"AWS::Redshift::Cluster","Properties":{{
            "ClusterType":"single-node","NodeType":"ra3.xlplus",
            "MasterUsername":"admin","MasterUserPassword":"{PASSWORD}"}}}},
          "{SCHEDULE}":{{"Type":"AWS::Redshift::SnapshotSchedule","Properties":{{
            "ScheduleDefinitions":["{SCHEDULE_DEFINITION}"],
            "ScheduleDescription":"Twice a day"{schedule}
            ,"Tags":[{{"Key":"team","Value":"analytics"}}]}}}},
          "{LIMIT}":{{"Type":"AWS::Redshift::UsageLimit","Properties":{{
            "ClusterIdentifier":{{"Ref":"{CLUSTER}"}},"FeatureType":"spectrum",
            "LimitType":"data-scanned","Amount":"{amount}","Period":"monthly",
            "BreachAction":"log"}}}},
          "{ACTION}":{{"Type":"AWS::Redshift::ScheduledAction","Properties":{{
            "Schedule":"{ACTION_SCHEDULE}","IamRole":"{SCHEDULER_ROLE}",
            "ScheduledActionDescription":"Pause overnight"{action},
            "TargetAction":{{"PauseCluster":{{"ClusterIdentifier":{{"Ref":"{CLUSTER}"}}}}}}}}}},
          "{SNAPSHOT}":{{"Type":"AWS::Redshift::Snapshot","Properties":{{
            "ClusterIdentifier":{{"Ref":"{CLUSTER}"}},
            "ManualSnapshotRetentionPeriod":"{retention}"{snapshot}}}}}
        }},"Outputs":{{
          "ClusterId":{{"Value":{{"Ref":"{CLUSTER}"}}}},
          "ScheduleId":{{"Value":{{"Ref":"{SCHEDULE}"}}}},
          "LimitId":{{"Value":{{"Ref":"{LIMIT}"}}}},
          "LimitIdAttribute":{{"Value":{{"Fn::GetAtt":["{LIMIT}","UsageLimitId"]}}}},
          "LimitArn":{{"Value":{{"Fn::GetAtt":["{LIMIT}","Arn"]}}}},
          "ActionName":{{"Value":{{"Ref":"{ACTION}"}}}},
          "ActionState":{{"Value":{{"Fn::GetAtt":["{ACTION}","State"]}}}},
          "SnapshotId":{{"Value":{{"Ref":"{SNAPSHOT}"}}}},
          "SnapshotStatus":{{"Value":{{"Fn::GetAtt":["{SNAPSHOT}","Status"]}}}}
        }}}}"#,
        schedule = named("ScheduleIdentifier", schedule_name),
        action = named("ScheduledActionName", action_name),
        snapshot = named("SnapshotIdentifier", snapshot_name),
        amount = row.amount,
        retention = row.retention,
    )
}

#[tokio::test]
async fn a_completed_stack_has_created_each_redshift_schedule_limit_action_and_snapshot() {
    let router = build_router();

    for row in ROWS {
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &template_of(row)).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to complete, got {body} with reasons {:?}",
            failure_reasons(&router, row.stack_name).await
        );
        let outputs = outputs_of(&body);
        let output = |key: &str| {
            outputs
                .get(key)
                .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
                .clone()
        };
        let cluster_id = output("ClusterId");
        let schedule_id = output("ScheduleId");
        let limit_id = output("LimitId");
        let action_name = output("ActionName");
        let snapshot_id = output("SnapshotId");

        // A declaration that STATES a name is deployed under exactly it — and the schedule's
        // and the snapshot's own `Ref`s are the ARNs Amazon Redshift holds them under, built
        // around those names.
        if let Some(names) = row.declared_names.as_ref() {
            assert_eq!(
                (
                    schedule_id.as_str(),
                    action_name.as_str(),
                    snapshot_id.as_str()
                ),
                (
                    schedule_arn(names.schedule).as_str(),
                    names.action,
                    snapshot_arn(&cluster_id, names.snapshot).as_str()
                ),
                "case {case:?}: expected each Ref to be the declared name, got {outputs:?}"
            );
        }
        // Whatever the declaration stated, the schedule's `Ref` is an ARN of that form.
        let schedule_identifier = schedule_identifier_of(&schedule_id).to_string();
        assert_eq!(
            schedule_id,
            schedule_arn(&schedule_identifier),
            "case {case:?}: expected the schedule's Ref to be the ARN that service holds it \
             under, got {schedule_id}"
        );

        // THE RULE, type by type: what the stack claims to have created is what Amazon
        // Redshift holds, with the configuration the template declared.
        let (status, reported) = redshift(
            &router,
            "DescribeSnapshotSchedules",
            &[("ScheduleIdentifier", schedule_identifier.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Redshift to report the schedule the stack created, got \
             {status} with body {reported}"
        );
        assert_eq!(
            elements(&reported, "ScheduleIdentifier"),
            vec![schedule_identifier.clone()],
            "case {case:?}: expected exactly the stack's own schedule, got {reported}"
        );
        assert_eq!(
            elements(&reported, "ScheduleDefinition"),
            vec![SCHEDULE_DEFINITION.to_string()],
            "case {case:?}: expected the declared definitions, got {reported}"
        );

        let (status, reported) = redshift(
            &router,
            "DescribeUsageLimits",
            &[("UsageLimitId", output("LimitIdAttribute").as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Redshift to report the usage limit the stack created, got \
             {status} with body {reported}"
        );
        // One record per limit, each a `<member>`: that list carries no member `@xmlName`, so
        // the awsQuery default is what a record is written under.
        let limit = block_of(&reported, "member")
            .unwrap_or_else(|| panic!("case {case:?}: no usage limit in {reported}"));
        assert_eq!(
            (
                opt_element(limit, "ClusterIdentifier").as_deref(),
                opt_element(limit, "FeatureType").as_deref(),
                opt_element(limit, "LimitType").as_deref(),
                opt_element(limit, "Amount").as_deref(),
                opt_element(limit, "BreachAction").as_deref(),
            ),
            (
                Some(cluster_id.as_str()),
                Some("spectrum"),
                Some("data-scanned"),
                Some(row.amount),
                Some("log"),
            ),
            "case {case:?}: expected the limit the template declared, got {limit}"
        );
        // The id Amazon Redshift minted is what the type publishes under the name it spells it
        // by, and the ARN that service holds the limit under is what its `Ref` returns — so a
        // read of the resource's ARN and its `Ref` name ONE thing.
        assert_eq!(
            limit_id,
            usage_limit_arn(&output("LimitIdAttribute")),
            "case {case:?}: expected the limit's Ref to be the ARN that service holds it under, \
             got {outputs:?}"
        );
        assert_eq!(
            output("LimitArn"),
            limit_id,
            "case {case:?}: expected Fn::GetAtt Arn and Ref to name one thing, got {outputs:?}"
        );

        let (status, reported) = redshift(
            &router,
            "DescribeScheduledActions",
            &[("ScheduledActionName", action_name.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Redshift to report the scheduled action the stack created, \
             got {status} with body {reported}"
        );
        let action = block_of(&reported, "ScheduledAction")
            .unwrap_or_else(|| panic!("case {case:?}: no ScheduledAction in {reported}"));
        assert_eq!(
            (
                opt_element(action, "ScheduledActionName").as_deref(),
                opt_element(action, "Schedule").as_deref(),
                opt_element(action, "IamRole").as_deref(),
            ),
            (
                Some(action_name.as_str()),
                Some(ACTION_SCHEDULE),
                Some(SCHEDULER_ROLE),
            ),
            "case {case:?}: expected the action the template declared, got {action}"
        );
        // The target the declaration's nested structure stated reached that service whole: the
        // action pauses the cluster the stack created.
        assert_eq!(
            elements(action, "ClusterIdentifier"),
            vec![cluster_id.clone()],
            "case {case:?}: expected the action to target the stack's own cluster, got {action}"
        );
        assert_eq!(
            output("ActionState"),
            opt_element(action, "State").unwrap_or_default(),
            "case {case:?}: expected Fn::GetAtt State to be the state that service reports, got \
             {outputs:?}"
        );

        let snapshot_identifier = snapshot_id
            .rsplit('/')
            .next()
            .unwrap_or(snapshot_id.as_str())
            .to_string();
        let (status, reported) = redshift(
            &router,
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", snapshot_identifier.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Redshift to report the snapshot the stack took, got \
             {status} with body {reported}"
        );
        let snapshot = block_of(&reported, "Snapshot")
            .unwrap_or_else(|| panic!("case {case:?}: no Snapshot in {reported}"));
        assert_eq!(
            (
                opt_element(snapshot, "SnapshotIdentifier").as_deref(),
                opt_element(snapshot, "ClusterIdentifier").as_deref(),
                opt_element(snapshot, "ManualSnapshotRetentionPeriod").as_deref(),
                opt_element(snapshot, "Status").as_deref(),
                // The snapshot's own `Ref` is the ARN that service minted for it, which is the
                // ARN it reports.
                opt_element(snapshot, "SnapshotArn").as_deref(),
            ),
            (
                Some(snapshot_identifier.as_str()),
                Some(cluster_id.as_str()),
                Some(row.retention),
                // The resource is held open until the backup has run, so a completed stack's
                // snapshot is one a restore would be accepted from.
                Some("available"),
                Some(snapshot_id.as_str()),
            ),
            "case {case:?}: expected the snapshot the template declared, got {snapshot}"
        );
        // What that service decided about the snapshot once the backup was done is what the
        // resource publishes: its status is read again then rather than left as the create
        // answered it.
        assert_eq!(
            output("SnapshotStatus"),
            "available",
            "case {case:?}: expected Fn::GetAtt Status to be the settled status, got {outputs:?}"
        );

        assert!(
            !reported.contains(PASSWORD),
            "case {case:?}: the admin password must never reach the wire, got {reported}"
        );
    }
}

#[tokio::test]
async fn deleting_the_stack_deletes_the_resources_it_created() {
    let case = "delete the stack that created the schedule, limit, action and snapshot";
    let stack_name = "redshift-schedules-deleted";
    let router = build_router();

    let row = Row {
        case,
        stack_name,
        declared_names: Some(DeclaredNames {
            schedule: "DoomedSchedule",
            action: "doomed-action",
            snapshot: "doomed-snapshot",
        }),
        amount: "2",
        retention: "1",
    };
    let body = create_and_settle(&router, case, stack_name, &template_of(&row)).await;
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the stack to complete, got {body} with reasons {:?}",
        failure_reasons(&router, stack_name).await
    );

    let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );

    // Each resource the stack created is gone from Amazon Redshift, which is what makes the
    // stack's resources the stack's own rather than leftovers. The stack's delete drains
    // asynchronously, so each read is looked at again until the resource has gone rather than
    // after a fixed wait.
    for (resource, action, member, identifier) in [
        (
            "the snapshot schedule",
            "DescribeSnapshotSchedules",
            "ScheduleIdentifier",
            "DoomedSchedule",
        ),
        (
            "the scheduled action",
            "DescribeScheduledActions",
            "ScheduledActionName",
            "doomed-action",
        ),
        (
            "the manual snapshot",
            "DescribeClusterSnapshots",
            "SnapshotIdentifier",
            "doomed-snapshot",
        ),
    ] {
        let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
        let (status, reported) = loop {
            let answered = redshift(&router, action, &[(member, identifier)]).await;
            let gone = answered.0 != 200 || elements(&answered.1, member).is_empty();
            if gone || std::time::Instant::now() >= deadline {
                break answered;
            }
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        };
        assert!(
            status != 200 || elements(&reported, member).is_empty(),
            "case {case:?}: expected {resource} to be gone with the stack, got {status} with \
             body {reported}"
        );
    }
}

/// A definition written in no published expression type: `ScheduleDefinitions` states either a
/// `rate(...)` or a `cron(...)` expression, so this one names no schedule at all and is what
/// Amazon Redshift itself refuses.
const UNSUPPORTED_DEFINITION: &str = "every twelve hours";

#[tokio::test]
async fn a_value_the_owning_service_refuses_fails_the_resource_and_rolls_the_stack_back() {
    let case = "a snapshot schedule whose definition names no published expression type";
    let stack_name = "redshift-schedule-rejected";
    let router = build_router();

    let template = format!(
        r#"{{"Resources":{{"{SCHEDULE}":{{"Type":"AWS::Redshift::SnapshotSchedule","Properties":{{
          "ScheduleIdentifier":"RejectedSchedule",
          "ScheduleDefinitions":["{UNSUPPORTED_DEFINITION}"]}}}}}}}}"#
    );
    let body = create_and_settle(&router, case, stack_name, &template).await;
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the rejected stack to roll back, got {body}"
    );

    // The reason is the owning service's own account of what it refused, reported on the
    // resource that failed — not a template-format error.
    let reasons = failure_reasons(&router, stack_name).await;
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains(UNSUPPORTED_DEFINITION)),
        "case {case:?}: expected a resource failure naming the definition Amazon Redshift \
         refused, got {reasons:?}"
    );
    assert!(
        !reasons
            .iter()
            .any(|reason| reason.contains(UNRECOGNIZED_TYPES)),
        "case {case:?}: expected the type to be recognised, got {reasons:?}"
    );

    // And nothing was left behind: the schedule the rolled-back stack declared does not exist.
    let (status, reported) = redshift(
        &router,
        "DescribeSnapshotSchedules",
        &[("ScheduleIdentifier", "RejectedSchedule")],
    )
    .await;
    assert!(
        status != 200 || elements(&reported, "ScheduleIdentifier").is_empty(),
        "case {case:?}: expected no schedule to have been left behind, got {status} with body \
         {reported}"
    );
}
