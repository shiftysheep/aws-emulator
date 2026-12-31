// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch alarms an automation START is held to, end to end through the front door a
//! client uses — `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router (`OPERATIONS.md`, "Wire protocol").
//!
//! RULE under test: **the state of every alarm a start's `AlarmConfiguration` names is polled
//! BEFORE the automation is started, and a start those alarms do not admit is refused HTTP 400
//! `InvalidAutomationExecutionParametersException` naming each alarm as the request wrote it and
//! the state the poll read it at, with no execution created at all.** Which readings admit a
//! start is `IgnorePollAlarmFailure`'s own account of them — "When this value is *true*, your
//! automation or command continues to run in cases where we can't retrieve alarm status
//! information from CloudWatch. In cases where we successfully retrieve an alarm status of OK or
//! INSUFFICIENT_DATA, the automation or command continues to run, regardless of this value." — so
//! an alarm read in its alarming state refuses the start whatever that member says, a reference
//! no alarm status can be retrieved for refuses it only where the member is false, and every
//! other retrieved state admits it. `Alarm$Name` is "the name of your CloudWatch alarm", so a
//! reference written as the alarm's ARN is no alarm name and nothing can be retrieved for it.
//!
//! The precondition belongs to the START and not to one of its forms, so every row is driven
//! through BOTH forms a start takes: one that walks the runbook itself, and a RATE-CONTROLLED one
//! that fans it out over `Targets` bound to a `TargetParameterName` under `MaxConcurrency` and
//! `MaxErrors`. A refused start of either form leaves the runbook with no execution, which is
//! read back through `DescribeAutomationExecutions`.
//!
//! The alarm's state belongs to CloudWatch, which owns it: these cases write it into that
//! service's own store, the way `tests/all/automation_alarm_watch.rs` does and for the reason
//! stated there — what the rule turns on is the state the alarm IS IN, not how it got there.
//!
//! Nothing here sleeps or asserts on the wall clock: every assertion is about the answer to the
//! call that was just made.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;

use crate::automation_alarm_watch::{hold_alarm, AlarmKind};
use crate::parameter_store::{call, error_code, error_message, router_with_engine, ACCOUNT, REGION};

/// The modelled error a start its own inputs do not admit is refused with
/// (`StartAutomationExecution`'s `InvalidAutomationExecutionParametersException`, a client error
/// at HTTP 400).
const REFUSAL_CODE: &str = "InvalidAutomationExecutionParametersException";

/// The fixed text of that refusal when the alarms are what did not admit the start; what follows
/// it is the alarms themselves.
const REFUSAL_PREFIX: &str = "The following Cloudwatch alarm(s) were not in a compliant state: ";

/// What the refusal states the polled state after, between the reference and the state.
const IN_STATE: &str = " in state: ";

/// The two `ExternalAlarmState` values a polled alarm is reported at.
const STATE_ALARM: &str = "ALARM";
const STATE_UNKNOWN: &str = "UNKNOWN";

/// The parameter every runbook of this suite declares, which a rate-controlled start binds its
/// target values to. It carries a default, so the form that names no target supplies nothing.
const TARGET_PARAMETER: &str = "Node";

/// The alarm ARN form CloudWatch reports for an alarm of [`REGION`]: an alarm reference a client
/// writes this way names no alarm NAME.
fn alarm_arn(name: &str) -> String {
    format!("arn:aws:cloudwatch:{REGION}:{ACCOUNT}:alarm:{name}")
}

/// Create an Automation runbook of `name` declaring [`TARGET_PARAMETER`], asserting it was
/// created.
async fn runbook(router: &MultiServiceRouter, name: &str) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "one step, gated on an alarm",
        "parameters": {TARGET_PARAMETER: {"type": "String", "default": "all"}},
        "mainSteps": [
            {"name": "holdOn", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    });
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created}"
    );
}

/// Which FORM the start takes, which the precondition is indifferent to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// A start that walks the runbook itself.
    Plain,
    /// A start that fans the runbook out over the values its targets resolve to.
    RateControlled,
}

impl Form {
    /// The members this form adds to the start, beside the runbook and the configuration.
    fn members(self) -> Value {
        match self {
            Self::Plain => json!({}),
            Self::RateControlled => json!({
                "TargetParameterName": TARGET_PARAMETER,
                "Targets": [{"Key": "ParameterValues", "Values": ["alpha", "beta"]}],
                "MaxConcurrency": "1",
                "MaxErrors": "1",
            }),
        }
    }

    /// How a case names the form in an assertion.
    fn label(self) -> &'static str {
        match self {
            Self::Plain => "a start that walks the runbook itself",
            Self::RateControlled => "a rate-controlled start",
        }
    }
}

/// Start `document` under a configuration naming `reference`, in `form`.
async fn start(
    router: &MultiServiceRouter,
    document: &str,
    reference: &str,
    ignore_poll_alarm_failure: bool,
    form: Form,
) -> (u16, Value) {
    let mut body = json!({
        "DocumentName": document,
        "AlarmConfiguration": {
            "IgnorePollAlarmFailure": ignore_poll_alarm_failure,
            "Alarms": [{"Name": reference}],
        },
    });
    for (member, value) in form.members().as_object().into_iter().flatten() {
        body[member] = value.clone();
    }
    call(router, "StartAutomationExecution", &body).await
}

/// The executions `document` holds, as `DescribeAutomationExecutions` reports them — the read
/// that says whether a refused start left anything behind.
async fn executions_of(router: &MultiServiceRouter, case: &str, document: &str) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "DescribeAutomationExecutions",
        &json!({
            "Filters": [{"Key": "DocumentNamePrefix", "Values": [document]}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationExecutions, got {status} with \
         {listed}"
    );
    listed["AutomationExecutionMetadataList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// ONE row: how the configuration names the alarm, the state the account holds that alarm at,
/// `IgnorePollAlarmFailure`, and the state the refusal is expected to report — `None` for a start
/// the alarms admit.
struct Row {
    case: &'static str,
    kind: AlarmKind,
    /// The `StateValue` the account holds the alarm at, or `None` for an alarm it holds none of.
    held: Option<&'static str>,
    /// Whether the configuration names the alarm by its ARN rather than by its name.
    by_arn: bool,
    ignore_poll_alarm_failure: bool,
    /// The `ExternalAlarmState` the refusal reports, or `None` for an admitted start.
    refused_at: Option<&'static str>,
}

/// The rows span what the rule generalises over: every `StateValue` CloudWatch declares, an alarm
/// the account holds none of, both ways a client writes an alarm reference, both values of
/// `IgnorePollAlarmFailure`, and the kinds of alarm CloudWatch holds under one name space.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an alarm already in its alarming state",
            kind: AlarmKind::Metric,
            held: Some(cloudwatch::ALARM_STATE_ALARM),
            by_arn: false,
            ignore_poll_alarm_failure: false,
            refused_at: Some(STATE_ALARM),
        },
        Row {
            case: "an alarm already in its alarming state, with poll failures ignored",
            kind: AlarmKind::Metric,
            held: Some(cloudwatch::ALARM_STATE_ALARM),
            by_arn: false,
            ignore_poll_alarm_failure: true,
            refused_at: Some(STATE_ALARM),
        },
        Row {
            case: "a LOG alarm already in its alarming state",
            kind: AlarmKind::Log,
            held: Some(cloudwatch::ALARM_STATE_ALARM),
            by_arn: false,
            ignore_poll_alarm_failure: false,
            refused_at: Some(STATE_ALARM),
        },
        Row {
            case: "a healthy alarm named by its ARN rather than by its name",
            kind: AlarmKind::Metric,
            held: Some(cloudwatch::ALARM_STATE_OK),
            by_arn: true,
            ignore_poll_alarm_failure: false,
            refused_at: Some(STATE_UNKNOWN),
        },
        Row {
            case: "the same reference, with poll failures ignored",
            kind: AlarmKind::Metric,
            held: Some(cloudwatch::ALARM_STATE_OK),
            by_arn: true,
            ignore_poll_alarm_failure: true,
            refused_at: None,
        },
        Row {
            case: "a name the account holds no alarm of",
            kind: AlarmKind::Metric,
            held: None,
            by_arn: false,
            ignore_poll_alarm_failure: false,
            refused_at: Some(STATE_UNKNOWN),
        },
        Row {
            case: "a healthy alarm named by its name",
            kind: AlarmKind::Metric,
            held: Some(cloudwatch::ALARM_STATE_OK),
            by_arn: false,
            ignore_poll_alarm_failure: false,
            refused_at: None,
        },
        Row {
            case: "an alarm with not enough data to grade it",
            kind: AlarmKind::Metric,
            held: Some(cloudwatch::ALARM_STATE_INSUFFICIENT_DATA),
            by_arn: false,
            ignore_poll_alarm_failure: false,
            refused_at: None,
        },
    ]
}

/// RULE: the alarms a start's `AlarmConfiguration` names are polled before the automation is
/// started, and a start they do not admit is refused HTTP 400
/// `InvalidAutomationExecutionParametersException` naming each alarm as the request wrote it and
/// the state it polled at, with nothing created for it — whichever form the start takes.
#[tokio::test]
async fn an_automation_start_is_held_to_the_alarms_its_configuration_names() {
    let (router, engine) = router_with_engine();

    for (index, row) in rows().iter().enumerate() {
        for form in [Form::Plain, Form::RateControlled] {
            let case = format!("{} \u{2014} {}", row.case, form.label());
            let case = case.as_str();
            // One alarm and one runbook per leg, so no leg can read or start another's.
            let suffix = match form {
                Form::Plain => "plain",
                Form::RateControlled => "rate",
            };
            let alarm = format!("start-gate-{index}-{suffix}");
            let document = format!("StartGate{index}{suffix}");
            runbook(&router, &document).await;
            if let Some(held) = row.held {
                hold_alarm(&engine, row.kind, &alarm, held);
            }
            let reference = if row.by_arn {
                alarm_arn(&alarm)
            } else {
                alarm.clone()
            };

            let (status, answered) = start(
                &router,
                &document,
                &reference,
                row.ignore_poll_alarm_failure,
                form,
            )
            .await;
            let listed = executions_of(&router, case, &document).await;

            match row.refused_at {
                Some(state) => {
                    assert_eq!(
                        (status, error_code(&answered).as_str()),
                        (400, REFUSAL_CODE),
                        "case {case:?}: expected the start to be refused, got {status} with \
                         {answered}"
                    );
                    assert_eq!(
                        error_message(&answered),
                        format!("{REFUSAL_PREFIX}{reference}{IN_STATE}{state}"),
                        "case {case:?}: expected the refusal to name the alarm as the request \
                         wrote it and the state it polled at, got {answered}"
                    );
                    assert!(
                        listed.is_empty(),
                        "case {case:?}: a refused start leaves the runbook with no execution, \
                         got {listed:?}"
                    );
                }
                None => {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected the start to be admitted, got {status} with \
                         {answered}"
                    );
                    assert!(
                        answered["AutomationExecutionId"].is_string(),
                        "case {case:?}: an admitted start reports the execution it began, got \
                         {answered}"
                    );
                    assert!(
                        !listed.is_empty(),
                        "case {case:?}: an admitted start leaves its execution on the runbook, \
                         got {listed:?}"
                    );
                }
            }
        }
    }
}
