// SPDX-License-Identifier: CC0-1.0

//! What a client WATCHING a rule sees of an AMAZON ECS TASK TARGET's deliveries: the rule's own
//! `AWS/Events` invocation counters, read through CloudWatch, end to end over the wire with
//! Amazon ECS, Amazon EC2, IAM, Amazon SQS and CloudWatch mounted beside EventBridge on one
//! engine.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe, acting as the role the target names — an `ecs:RunTask` on the
//! revision that HANDS Amazon ECS the roles that task acts under, so the invocation is made only
//! where the documents in force on that role allow both the run and `iam:PassRole` on each handed
//! role ("to pass a role to a service, a user must have permission to pass the role to the
//! service"). Each matching event is therefore ONE invocation of that target whose outcome is
//! counted on the rule's own series: a delivery that was made counts on `Invocations`, and one
//! either grant was withheld on counts on `FailedInvocations` and, because it is parked rather
//! than lost, on `InvocationsSentToDlq` — each under every dimension set EventBridge publishes a
//! per-rule series under. So a misconfigured target is not silent: the refusal of its launch is
//! readable off the rule's counters, and granting the missing permission moves the NEXT event to
//! the other counter.
//!
//! The sibling suites pin the LAUNCH this decision governs — `ecs_target_pass_role_gate` how the
//! grant may be written and what the dead letter carries, `ecs_target_pass_role_differential_logs`
//! the container output of the task it allows, `ecs_target_pass_role_in_force_at_each_delivery`
//! that it is re-decided per event. This one pins what the rule REPORTS about those same
//! deliveries, which is the only thing a client that owns the rule rather than the cluster can
//! see.
//!
//! The rows differ along what the rule generalises over: WHICH of the two permissions one
//! delivery needs the target's role carries (both, each alone, neither). No row states its own
//! verdict — whether the delivery is an invocation is DERIVED from the rule, so a row cannot be
//! right for the wrong reason.

use std::time::Instant;

use serde_json::json;
use service_com_amazonaws_eventbridge_awsevents::state::{
    InvocationOutcome, DEFAULT_EVENT_BUS_NAME, FAILED_INVOCATIONS_METRIC,
    INGESTION_TO_INVOCATION_COMPLETE_LATENCY_METRIC, INGESTION_TO_INVOCATION_START_LATENCY_METRIC,
    INGESTION_TO_INVOCATION_SUCCESS_LATENCY_METRIC, INVOCATIONS_CREATED_METRIC, INVOCATIONS_METRIC,
    INVOCATIONS_SENT_TO_DLQ_METRIC, INVOCATION_ATTEMPTS_METRIC, MATCHED_EVENTS_METRIC,
    NO_PERMISSIONS, SERVICE_PRINCIPAL, SUCCESSFUL_INVOCATION_ATTEMPTS_METRIC,
    TRIGGERED_RULES_METRIC,
};

use crate::target_dispatch::{
    drain, ec2, emulator, fargate_parameters, given_cluster, given_queue, given_revision,
    given_role, given_rule, iam, invocations, metric_sum, ordered, published_series, publish,
    rule_series, tasks_started_by, xml_text, Emulator, POLL_INTERVAL, TASK_LAUNCH_BUDGET,
};

/// The two actions one delivery to a task target performs: the run itself, and the hand-over of
/// the roles that run gives Amazon ECS.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key IAM publishes for the hand-over, and the service principal Amazon ECS
/// assumes a task's roles as — the service a run hands them to.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The estate every row stands on: the cluster the run places into, the family it runs, the role
/// the revision declares for its agent, the role the target acts as, and the rule it hangs off.
const CLUSTER: &str = "passrole-accounting";
const FAMILY: &str = "ebecs-passrole-accounting";
const EXECUTION_ROLE: &str = "ecs-accounting-execution";
const TARGET_ROLE: &str = "events-ecs-accounting";
const RULE: &str = "ecs-passrole-accounting";

/// The series a delivery that was MADE leaves on the rule: the invocation it was counted as, the
/// invocation EventBridge created and the attempt it made, the match that created it, and the
/// three spans an accepted handover reports.
const INVOKED_SERIES: &[&str] = &[
    INVOCATIONS_METRIC,
    INVOCATIONS_CREATED_METRIC,
    INVOCATION_ATTEMPTS_METRIC,
    SUCCESSFUL_INVOCATION_ATTEMPTS_METRIC,
    MATCHED_EVENTS_METRIC,
    TRIGGERED_RULES_METRIC,
    INGESTION_TO_INVOCATION_START_LATENCY_METRIC,
    INGESTION_TO_INVOCATION_COMPLETE_LATENCY_METRIC,
    INGESTION_TO_INVOCATION_SUCCESS_LATENCY_METRIC,
];

/// The series a delivery a document WITHHELD leaves instead: the failure, the parking, the same
/// created-invocation and attempt counts, the match — and only the two spans every invocation
/// that was made reports, because this one never succeeded.
const REFUSED_SERIES: &[&str] = &[
    FAILED_INVOCATIONS_METRIC,
    INVOCATIONS_SENT_TO_DLQ_METRIC,
    INVOCATIONS_CREATED_METRIC,
    INVOCATION_ATTEMPTS_METRIC,
    MATCHED_EVENTS_METRIC,
    TRIGGERED_RULES_METRIC,
    INGESTION_TO_INVOCATION_START_LATENCY_METRIC,
    INGESTION_TO_INVOCATION_COMPLETE_LATENCY_METRIC,
];

/// One row: which of the two permissions the target's role carries when the event is delivered.
struct Row {
    case: &'static str,
    /// Whether its documents allow the `ecs:RunTask` the invocation performs.
    runs_granted: bool,
    /// Whether they allow handing Amazon ECS the role the revision declares.
    passes_granted: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a role carrying both the run and the hand-over",
        runs_granted: true,
        passes_granted: true,
    },
    Row {
        case: "a role carrying the run alone",
        runs_granted: true,
        passes_granted: false,
    },
    Row {
        case: "a role carrying the hand-over alone",
        runs_granted: false,
        passes_granted: true,
    },
    Row {
        case: "a role carrying neither",
        runs_granted: false,
        passes_granted: false,
    },
];

/// The first subnet of the account, as a client reads them: the networking an `awsvpc` task of
/// these runs is placed into.
async fn a_subnet(emulator: &Emulator, case: &str) -> String {
    let (status, listed) = ec2(emulator, "DescribeSubnets", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSubnets answered {status}: {listed}"
    );
    xml_text(&listed, "subnetId").unwrap_or_else(|| panic!("case {case:?}: no subnetId in {listed}"))
}

/// The document allowing the HAND-OVER: `iam:PassRole` on the role the run gives Amazon ECS,
/// scoped to the service it is handed to.
fn pass_role_grant(execution_role_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": PASS_ROLE_ACTION,
            "Resource": execution_role_arn,
            "Condition": { "StringLike": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL } },
        }],
    })
    .to_string()
}

/// Write one inline document onto a role.
async fn put_role_policy(emulator: &Emulator, case: &str, role: &str, name: &str, document: &str) {
    let (status, written) = iam(
        emulator,
        "PutRolePolicy",
        &[
            ("RoleName", role),
            ("PolicyName", name),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy answered {status}: {written}"
    );
}

/// The whole estate one row needs, with the target's role carrying what the row says; answers
/// the cluster's ARN, the dead-letter queue's url and the role's ARN.
async fn given_estate(emulator: &Emulator, row: &Row) -> (String, String, String) {
    let case = row.case;
    let subnet = a_subnet(emulator, case).await;
    let cluster = given_cluster(emulator, case, CLUSTER).await;
    let execution_role = given_role(emulator, EXECUTION_ROLE, TASKS_SERVICE_PRINCIPAL, None).await;
    let revision = given_revision(emulator, case, FAMILY, Some(&execution_role)).await;
    let role = given_role(
        emulator,
        TARGET_ROLE,
        SERVICE_PRINCIPAL,
        row.runs_granted.then_some(RUN_TASK_ACTION),
    )
    .await;
    if row.passes_granted {
        put_role_policy(emulator, case, TARGET_ROLE, "pass", &pass_role_grant(&execution_role))
            .await;
    }
    let (dead_letter_url, dead_letter_arn) = given_queue(emulator, "ecs-accounting-dlq").await;
    given_rule(
        emulator,
        RULE,
        json!([{
            "Id": "task",
            "Arn": cluster,
            "RoleArn": role,
            "EcsParameters": fargate_parameters(&revision, &subnet),
            "DeadLetterConfig": { "Arn": dead_letter_arn },
        }]),
    )
    .await;
    (cluster, dead_letter_url, execution_role)
}

/// The `Sum` CloudWatch holds for `metric` of this rule, looked for again until it reaches
/// `wanted` or the budget runs out — the delivery and its datapoint are owed by the clock, so the
/// CONDITION is what is waited for and the budget is only its ceiling.
async fn counted_until(emulator: &Emulator, metric: &str, wanted: f64) -> f64 {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let sum = metric_sum(emulator, metric, DEFAULT_EVENT_BUS_NAME, RULE).await;
        if sum >= wanted || Instant::now() >= deadline {
            return sum;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `Sum` of `metric` for this rule as it stands now.
async fn counted(emulator: &Emulator, metric: &str) -> f64 {
    metric_sum(emulator, metric, DEFAULT_EVENT_BUS_NAME, RULE).await
}

/// The tasks of `cluster` this rule's firings ran, in whichever status they are now: a task that
/// has already ended is one the run still placed.
async fn launched(emulator: &Emulator, case: &str, cluster: &str) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    for desired_status in [None, Some("STOPPED")] {
        for arn in tasks_started_by(emulator, case, cluster, RULE, desired_status).await {
            if !arns.contains(&arn) {
                arns.push(arn);
            }
        }
    }
    arns
}

/// [`launched`] looked for again until it holds `wanted` tasks or the budget runs out.
async fn launched_until(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let seen = launched(emulator, case, cluster).await;
        if seen.len() >= wanted || Instant::now() >= deadline {
            return seen;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: one matching event is one invocation of the ECS target, counted on `Invocations` when
/// the documents in force on its role allow BOTH the run and the hand-over of the roles the run
/// gives Amazon ECS, and on `FailedInvocations` with `InvocationsSentToDlq` when either is
/// withheld — in which case nothing is placed on the cluster.
#[tokio::test]
async fn an_ecs_target_delivery_is_counted_on_the_rules_own_invocation_counters() {
    for row in ROWS {
        let case = row.case;
        let emulator = emulator();
        let (cluster, dead_letter_url, _) = given_estate(&emulator, row).await;

        publish(&emulator).await;

        // DERIVED from the rule, never stated by the row: the invocation is made only when both
        // permissions one delivery performs stand.
        let invoked = row.runs_granted && row.passes_granted;
        let (counter, other) = if invoked {
            (INVOCATIONS_METRIC, FAILED_INVOCATIONS_METRIC)
        } else {
            (FAILED_INVOCATIONS_METRIC, INVOCATIONS_METRIC)
        };
        let sum = counted_until(&emulator, counter, 1.0).await;
        let recorded = invocations(&emulator);
        assert_eq!(
            sum, 1.0,
            "case {case:?}: expected the one matched event to count 1 on {counter}, got {sum}; \
             EventBridge recorded {recorded:?}"
        );
        let crossed = counted(&emulator, other).await;
        assert_eq!(
            crossed, 0.0,
            "case {case:?}: one delivery is counted once, so {other} must hold nothing, got \
             {crossed}; EventBridge recorded {recorded:?}"
        );
        let parked = counted(&emulator, INVOCATIONS_SENT_TO_DLQ_METRIC).await;
        let letters = drain(&emulator, &dead_letter_url).await;
        let expected_parked = if invoked { 0.0 } else { 1.0 };
        assert_eq!(
            parked, expected_parked,
            "case {case:?}: expected {expected_parked} on {INVOCATIONS_SENT_TO_DLQ_METRIC}, got \
             {parked}; the queue holds {letters:?}"
        );
        assert_eq!(
            letters.len(),
            expected_parked as usize,
            "case {case:?}: the counter and the queue say the same thing, got {letters:?}"
        );

        let outcome = recorded
            .first()
            .map(|(_, _, outcome)| outcome.clone())
            .unwrap_or_else(|| panic!("case {case:?}: no handover was recorded"));
        if invoked {
            assert_eq!(
                outcome,
                InvocationOutcome::Invoked,
                "case {case:?}: expected the handover to be recorded as invoked, got {outcome:?}"
            );
            let tasks = launched_until(&emulator, case, &cluster, 1).await;
            assert_eq!(
                tasks.len(),
                1,
                "case {case:?}: expected the counted invocation to have placed one task, got \
                 {tasks:?}"
            );
        } else {
            let InvocationOutcome::Failed { code, .. } = &outcome else {
                panic!("case {case:?}: expected a refused handover, got {outcome:?}");
            };
            assert_eq!(
                code, NO_PERMISSIONS,
                "case {case:?}: expected the condition {NO_PERMISSIONS}, got {outcome:?}"
            );
            let tasks = launched(&emulator, case, &cluster).await;
            assert!(
                tasks.is_empty(),
                "case {case:?}: a refused delivery places nothing, got {tasks:?}"
            );
        }

        let series = published_series(&emulator).await;
        let expected = if invoked { INVOKED_SERIES } else { REFUSED_SERIES };
        assert_eq!(
            ordered(&series),
            ordered(&rule_series(DEFAULT_EVENT_BUS_NAME, RULE, expected)),
            "case {case:?}: expected exactly the series {expected:?} of this rule, each under \
             every dimension set, got {series:?}"
        );
    }
}

/// RULE, the other direction: the decision is taken against the documents as they stand at each
/// delivery, so writing the withheld hand-over moves the NEXT event onto `Invocations` while the
/// event refused before it stays counted as refused.
#[tokio::test]
async fn granting_the_withheld_handover_counts_the_next_event_as_an_invocation() {
    let row = Row {
        case: "one target whose hand-over grant is written between two events",
        runs_granted: true,
        passes_granted: false,
    };
    let case = row.case;
    let emulator = emulator();
    let (cluster, dead_letter_url, execution_role) = given_estate(&emulator, &row).await;

    publish(&emulator).await;
    let refused = counted_until(&emulator, FAILED_INVOCATIONS_METRIC, 1.0).await;
    assert_eq!(
        refused, 1.0,
        "case {case:?}: expected the first event to count 1 on {FAILED_INVOCATIONS_METRIC}, got \
         {refused}; EventBridge recorded {:?}",
        invocations(&emulator)
    );

    put_role_policy(
        &emulator,
        case,
        TARGET_ROLE,
        "pass",
        &pass_role_grant(&execution_role),
    )
    .await;
    publish(&emulator).await;

    let invoked = counted_until(&emulator, INVOCATIONS_METRIC, 1.0).await;
    assert_eq!(
        invoked, 1.0,
        "case {case:?}: expected the event published after the grant to count 1 on \
         {INVOCATIONS_METRIC}, got {invoked}; EventBridge recorded {:?}",
        invocations(&emulator)
    );
    let still_refused = counted(&emulator, FAILED_INVOCATIONS_METRIC).await;
    assert_eq!(
        still_refused, 1.0,
        "case {case:?}: the grant does not un-refuse the event published before it, so \
         {FAILED_INVOCATIONS_METRIC} stays at 1, got {still_refused}"
    );
    let parked = drain(&emulator, &dead_letter_url).await;
    assert_eq!(
        parked.len(),
        1,
        "case {case:?}: exactly the refused event is parked, got {parked:?}"
    );
    let tasks = launched_until(&emulator, case, &cluster, 1).await;
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: exactly the event published after the grant placed a task, got {tasks:?}"
    );
}
