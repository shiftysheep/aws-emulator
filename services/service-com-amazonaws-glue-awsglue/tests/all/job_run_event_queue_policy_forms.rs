// SPDX-License-Identifier: CC0-1.0

//! WHICH SQS target of an EventBridge rule the `Glue Job State Change` event of a job run
//! reaches: the one whose own queue policy admits the delivery, per target.
//!
//! The rule under test: EventBridge invokes an SQS target as its own service principal
//! (`events.amazonaws.com`) and "relies on resource-based policies" (`PutTargets`), so the
//! queue's own `Policy` alone decides that delivery, independently of every other target of
//! the same rule — a policy that allows that principal `sqs:SendMessage` on the queue for the
//! invoking rule admits the event, and one that allows it nothing, allows it another action,
//! denies it, or allows it only under a condition this invocation does not satisfy admits
//! nothing, while the other targets are unaffected. The condition keys such a grant is scoped
//! by are the ones a cross-service call carries: `aws:SourceArn`, the ARN of the rule, and
//! `aws:SourceAccount`, the account that rule belongs to.
//!
//! The rows are the POLICY FORMS a queue target carries, which is what the rule generalises
//! over: an unconditioned grant, grants scoped by each of those two condition keys (holding
//! and not holding), no policy at all, an explicit deny beside a grant, and a grant of another
//! action only. All of them are targets of rules matching ONE run's publication, so a delivery
//! that reached the wrong queue is visible as such.
//!
//! Beside it, [`crate::job_run_event_target_permission`] drives the per-target boundary over
//! the states a run comes to rest in, and [`crate::job_run_state_change_events`] the
//! publication itself. The router crate's suite for these forms is retired: its one
//! integration-test target links every service crate and its compiled code has to stay inside
//! the link budget, and the services this rule spans — Glue, IAM, Amazon S3, EventBridge and
//! Amazon SQS — are all mounted on one engine here.
//!
//! Nothing here waits on the clock: the delivery is polled for until it has arrived against a
//! generous deadline, every absence is read only once every admitted delivery has arrived, and
//! no assertion reads elapsed time.

use serde_json::{json, Value};

use crate::job_run_event_target_permission::{
    delivered_envelope, drain, emulator_with_a_bus_and_iam, given_role, given_rule,
    grant_delivery_from, EVENT_SOURCE, JOB_STATE_CHANGE,
};
use crate::job_run_state_change_events::{given_queue, sqs};
use crate::job_script_execution::{create_bucket, stage_script, SCRIPTS};
use crate::wire::ok;

/// The service principal EventBridge delivers to an SQS target as, and the action such a
/// delivery performs on the queue — spelled out here rather than imported, so a wrong constant
/// in the implementation cannot make this suite pass.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The `JobRunState` a run whose script ran to its end comes to rest in
/// (`smithy_query(query="shape",shape="JobRunState")`).
const SUCCEEDED: &str = "SUCCEEDED";

/// The script the run executes: it runs to its end, which is what a succeeding job does.
const SCRIPT: &str = "print(\"ran\")\n";

/// The job every row's rule narrows its pattern to.
const JOB_NAME: &str = "job_event_queue_policy_forms";

/// The most targets one rule carries: "each rule can have up to five (5) targets associated
/// with it at one time" (`PutTargets`), so the rows are spread over as many rules as that
/// takes.
const TARGETS_PER_RULE: usize = 5;

/// One statement of a queue's policy: the events principal, the send, and the queue it is
/// about, under `condition` when the form carries one.
fn statement(effect: &str, queue_arn: &str, action: &str, condition: Option<Value>) -> Value {
    let mut built = json!({
        "Effect": effect,
        "Principal": { "Service": EVENTS_PRINCIPAL },
        "Action": action,
        "Resource": queue_arn,
    });
    if let Some(condition) = condition {
        built["Condition"] = condition;
    }
    built
}

/// A whole policy document over `statements`.
fn policy(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One row: the policy form one target queue carries, and whether the delivery happens.
struct Row {
    /// The case name every assertion of the row reports.
    case: &'static str,
    /// The queue's own `Policy`, built from the ARN of the queue and the ARN of the invoking
    /// rule — or `None` for a queue that carries no resource policy at all.
    policy: fn(&str, &str) -> Option<Value>,
    /// Whether the event must reach this queue.
    delivered: bool,
}

/// The rows: every policy form a queue target carries, spanning what the rule turns on.
///
/// The ARN of a rule of this account that is NOT the invoking one is built by naming another
/// rule in the invoking rule's own ARN, so that row differs from the one admitting the
/// delivery in the one value its condition compares.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an unconditioned grant to the events principal",
            policy: |queue_arn, _| {
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    SEND_MESSAGE,
                    None,
                )]))
            },
            delivered: true,
        },
        Row {
            case: "a grant scoped by ArnEquals to the invoking rule",
            policy: |queue_arn, rule_arn| {
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    SEND_MESSAGE,
                    Some(json!({ "ArnEquals": { "aws:SourceArn": rule_arn } })),
                )]))
            },
            delivered: true,
        },
        Row {
            case: "a grant scoped by ArnLike to every rule of this account",
            policy: |queue_arn, rule_arn| {
                let every_rule = rule_arn
                    .rsplit_once(':')
                    .map_or_else(String::new, |(account, _)| format!("{account}:rule/*"));
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    SEND_MESSAGE,
                    Some(json!({ "ArnLike": { "aws:SourceArn": every_rule } })),
                )]))
            },
            delivered: true,
        },
        Row {
            case: "a grant scoped by StringEquals to the account the rule belongs to",
            policy: |queue_arn, _| {
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    SEND_MESSAGE,
                    Some(json!({
                        "StringEquals": { "aws:SourceAccount": engine::EMULATOR_ACCOUNT_ID },
                    })),
                )]))
            },
            delivered: true,
        },
        Row {
            case: "no resource policy at all",
            policy: |_, _| None,
            delivered: false,
        },
        Row {
            case: "a grant scoped by ArnEquals to another rule",
            policy: |queue_arn, rule_arn| {
                let another = format!("{rule_arn}-elsewhere");
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    SEND_MESSAGE,
                    Some(json!({ "ArnEquals": { "aws:SourceArn": another } })),
                )]))
            },
            delivered: false,
        },
        Row {
            case: "an explicit deny beside an unconditioned grant",
            policy: |queue_arn, _| {
                Some(policy(vec![
                    statement("Allow", queue_arn, SEND_MESSAGE, None),
                    statement("Deny", queue_arn, SEND_MESSAGE, None),
                ]))
            },
            delivered: false,
        },
        Row {
            case: "a grant of another action only",
            policy: |queue_arn, _| {
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    "sqs:ReceiveMessage",
                    None,
                )]))
            },
            delivered: false,
        },
    ]
}

/// The event pattern every rule of this suite carries: the envelope a job state change is
/// published under, narrowed to this suite's own job.
fn pattern() -> Value {
    json!({
        "source": [EVENT_SOURCE],
        "detail-type": [JOB_STATE_CHANGE],
        "detail": { "jobName": [JOB_NAME] },
    })
}

/// A queue target's own policy decides whether it receives the state change of a run, and the
/// verdict for one target does not change the verdict for any other.
#[tokio::test]
async fn a_queue_targets_own_policy_decides_whether_it_receives_the_job_state_change() {
    let router = emulator_with_a_bus_and_iam();
    create_bucket(&router).await;
    let role = given_role(&router).await;
    let location = stage_script(&router, &format!("{SCRIPTS}{JOB_NAME}.py"), SCRIPT).await;

    // The CONTROL target, whose policy admits its own rule unconditionally: it is what bounds
    // every absence below. A queue that is still empty once the control holds the run's event
    // is one the delivery was WITHHELD from, rather than one the event has not reached yet.
    let (control_url, control_arn) = given_queue(&router, "glue-policy-forms-control").await;
    let control_rule = given_rule(
        &router,
        "glue-policy-forms-control",
        pattern(),
        std::slice::from_ref(&control_arn),
    )
    .await;
    grant_delivery_from(&router, &control_url, &control_arn, &control_rule).await;

    // One queue per row, pointed at by rules carrying at most as many targets as one rule may.
    let rows = rows();
    let mut queues: Vec<(String, String)> = Vec::with_capacity(rows.len());
    for index in 0..rows.len() {
        queues.push(given_queue(&router, &format!("glue-policy-forms-{index}")).await);
    }
    let mut rule_arns: Vec<String> = Vec::new();
    for (chunk, targets) in queues.chunks(TARGETS_PER_RULE).enumerate() {
        let arns: Vec<String> = targets.iter().map(|(_, arn)| arn.clone()).collect();
        rule_arns.push(
            given_rule(
                &router,
                &format!("glue-policy-forms-rule-{chunk}"),
                pattern(),
                &arns,
            )
            .await,
        );
    }
    for (index, (row, (url, queue_arn))) in rows.iter().zip(queues.iter()).enumerate() {
        let rule_arn = &rule_arns[index / TARGETS_PER_RULE];
        if let Some(document) = (row.policy)(queue_arn, rule_arn) {
            sqs(
                &router,
                "SetQueueAttributes",
                json!({
                    "QueueUrl": url,
                    "Attributes": { "Policy": document.to_string() },
                }),
            )
            .await;
        }
    }

    ok(
        &router,
        "CreateJob",
        &json!({
            "Name": JOB_NAME,
            "Role": role,
            "Command": {
                "Name": "pythonshell",
                "PythonVersion": "3.9",
                "ScriptLocation": location,
            },
            "MaxCapacity": 0.0625,
            "Timeout": 5,
        }),
    )
    .await;
    let started = ok(&router, "StartJobRun", &json!({ "JobName": JOB_NAME })).await;
    let run_id = started["JobRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartJobRun must answer a JobRunId, got {started}"))
        .to_string();

    // NOTHING of Glue is called from here on: the run's terminal state and the event reporting
    // it are both the service's own clock's work.
    let control = delivered_envelope(&router, "the control target", &control_url).await;
    let detail = control["detail"].clone();
    assert_eq!(
        detail["jobName"],
        json!(JOB_NAME),
        "the control envelope must name the job, got {detail}"
    );
    assert_eq!(
        detail["jobRunId"],
        json!(run_id),
        "the control envelope must name the run, got {detail}"
    );
    assert_eq!(
        detail["state"],
        json!(SUCCEEDED),
        "the run must come to rest in {SUCCEEDED}, got {detail}"
    );

    // Every target whose policy admits the delivery receives that very envelope …
    for (row, (url, _)) in rows.iter().zip(queues.iter()) {
        if !row.delivered {
            continue;
        }
        let case = row.case;
        let delivered = delivered_envelope(&router, case, url).await;
        assert_eq!(
            delivered["detail"], detail,
            "case {case:?}: the admitted target must receive the run's own state change, got \
             {delivered}"
        );
    }

    // … and every target whose policy does not receives nothing, read once every admitted
    // delivery has arrived.
    for (row, (url, _)) in rows.iter().zip(queues.iter()) {
        if row.delivered {
            continue;
        }
        let case = row.case;
        let withheld = drain(&router, url).await;
        assert!(
            withheld.is_empty(),
            "case {case:?}: a target whose policy does not admit the delivery receives nothing, \
             got {withheld:?}"
        );
    }
}
