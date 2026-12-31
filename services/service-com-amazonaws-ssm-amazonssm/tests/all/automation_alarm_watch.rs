// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch alarm a RUNNING automation is watched by, end to end through the front door
//! a client uses — `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1`
//! body, dispatched by the multi-service router (`OPERATIONS.md`, "Wire protocol").
//!
//! RULE: while an automation runs, the state of every alarm its `AlarmConfiguration` names is
//! polled between its steps, and what the poll reads decides whether it runs on —
//! `IgnorePollAlarmFailure`'s own documentation states the three readings: "When this value is
//! *true*, your automation or command continues to run in cases where we can't retrieve alarm
//! status information from CloudWatch. In cases where we successfully retrieve an alarm status
//! of OK or INSUFFICIENT_DATA, the automation or command continues to run, regardless of this
//! value." So an alarm read in the alarming state stops the run either way, one whose status
//! cannot be retrieved stops it only where that member is false, and every other retrieved
//! state lets it run on. A stopped run ends `Cancelled` where it stands, with
//! `FailureMessage` naming what stopped it and `TriggeredAlarms` naming the alarm at the state
//! the poll read.
//!
//! The alarm's state belongs to CloudWatch, which owns it: these cases write it into that
//! service's own store — the records `PutMetricAlarm`, `PutCompositeAlarm`, `PutLogAlarm` and
//! `SetAlarmState` write — rather than over a `SetAlarmState` of their own, because a suite
//! that mounts only this service has no CloudWatch front door to call and what the rule turns
//! on is the state the alarm IS IN, not how it got there (the same way
//! `tests/all/automation_instance_state.rs` holds the instances its runbook asks about).
//!
//! Nothing here sleeps or asserts on the wall clock: every automation stands at a wait longer
//! than the service's own clock carries ([`A_LONG_WAIT`]), so it is `InProgress` at its first
//! step for as long as a case needs, and every case reads once per call.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::ops::types as cloudwatch_types;
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request signs for.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "AmazonSSM";

/// A wait no case lets the clock reach, so every execution stands at its first step until the
/// case is done with it: longer than the span the service's own clock carries a walk over
/// (`crate::state::automation::OWN_CLOCK_HORIZON`).
const A_LONG_WAIT: &str = "PT30M";

/// The fixed sentence an automation its monitored alarms stopped reports as its
/// `FailureMessage`.
const CANCELLED_BY_ALARM: &str = "Cancelled due to Alarm(s)";

/// A router with just this service mounted, and the engine it was mounted on — the handle a
/// case writes the account's alarms through.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what these tests are about; the router still reads the SigV4
    // credential scope below, which is where the Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Call `operation` signed for [`REGION`], returning `(status, body)`.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// Create an Automation runbook of `name` whose two steps each wait out [`A_LONG_WAIT`], so
/// the execution stands at the first of them and the second is one no alarm-stopped run ever
/// enters.
async fn two_wait_runbook(router: &MultiServiceRouter, name: &str) {
    let content = json!({
        "schemaVersion": "0.3",
        "mainSteps": [
            {"name": "holdOn", "action": "aws:sleep", "inputs": {"Duration": A_LONG_WAIT}},
            {"name": "thenOn", "action": "aws:sleep", "inputs": {"Duration": A_LONG_WAIT}},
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
        "the runbook {name} must be created first, got {status} with {created:?}"
    );
}

/// Start `document`, optionally under an `AlarmConfiguration` naming `alarm`, answering the id
/// it minted.
async fn started(
    router: &MultiServiceRouter,
    case: &str,
    document: &str,
    alarm: Option<(&str, bool)>,
) -> String {
    let mut body = json!({"DocumentName": document});
    if let Some((name, ignore_poll_alarm_failure)) = alarm {
        body["AlarmConfiguration"] = json!({
            "IgnorePollAlarmFailure": ignore_poll_alarm_failure,
            "Alarms": [{"Name": name}],
        });
    }
    let (status, response) = call(router, "StartAutomationExecution", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from StartAutomationExecution, got {status} with \
         {response:?}"
    );
    response["AutomationExecutionId"]
        .as_str()
        .unwrap_or("<unset>")
        .to_string()
}

/// Read one execution back, asserting the read succeeded.
async fn read(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let (status, response) = call(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAutomationExecution, got {status} with \
         {response:?}"
    );
    response["AutomationExecution"].clone()
}

/// A string member of a body, or `<unset>`.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// The `StepStatus` of the step `name`.
fn step_status(execution: &Value, name: &str) -> String {
    execution["StepExecutions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|step| step["StepName"].as_str() == Some(name))
        .map(|step| text(step, "StepStatus"))
        .unwrap_or_else(|| "<no such step>".to_string())
}

/// Which of CloudWatch's three alarm stores an alarm of a case lives in: a configuration names
/// an alarm and not the kind of alarm behind it, so the rule has to hold of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlarmKind {
    /// The store `PutMetricAlarm` writes.
    Metric,
    /// The store `PutLogAlarm` writes.
    Log,
}

/// Hold `name` in `engine`'s CloudWatch store at `state`, replacing whatever it held before —
/// which is what `PutMetricAlarm` followed by `SetAlarmState` leaves behind for a metric alarm
/// and `PutLogAlarm` followed by one for a log alarm.
pub(crate) fn hold_alarm(
    engine: &Arc<engine::InMemoryEngine>,
    kind: AlarmKind,
    name: &str,
    state: &str,
) {
    let store = cloudwatch::service_state(&**engine)
        .expect("the shared engine must carry the CloudWatch store");
    let mut store = store.lock();
    match kind {
        AlarmKind::Metric => {
            store.alarms.insert(
                name.to_string(),
                cloudwatch::StoredAlarm {
                    alarm: cloudwatch_types::MetricAlarm {
                        alarm_name: Some(name.to_string()),
                        state_value: Some(state.to_string()),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        }
        AlarmKind::Log => {
            store.log_alarms.insert(
                name.to_string(),
                cloudwatch::StoredLogAlarm {
                    alarm: cloudwatch_types::LogAlarm {
                        alarm_name: Some(name.to_string()),
                        state_value: Some(state.to_string()),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        }
    }
}

/// Take `name` out of every one of `engine`'s CloudWatch alarm stores, which is what
/// `DeleteAlarms` leaves behind: no alarm of that name for a poll to read a status from.
fn forget_alarm(engine: &Arc<engine::InMemoryEngine>, name: &str) {
    let store = cloudwatch::service_state(&**engine)
        .expect("the shared engine must carry the CloudWatch store");
    let mut store = store.lock();
    store.alarms.remove(name);
    store.composite_alarms.remove(name);
    store.log_alarms.remove(name);
}

/// What a case does to the alarm its automation is watching once that automation is running.
#[derive(Debug, Clone, Copy)]
enum MidRun {
    /// The alarm is moved to this `StateValue`.
    Moves(&'static str),
    /// The alarm is deleted, so its status can no longer be retrieved at all.
    Vanishes,
    /// Nothing happens to it.
    Stays,
}

/// ONE row of the table below: the case, the kind of alarm, what happens to it mid-run,
/// `IgnorePollAlarmFailure`, whether the automation watches it at all, and the
/// `ExternalAlarmState` the run is expected to be stopped at — `None` for a run that is
/// expected to carry on.
type Row = (&'static str, AlarmKind, MidRun, bool, bool, Option<&'static str>);

/// RULE: a running automation is polled against the alarms its own `AlarmConfiguration` names,
/// and the poll's reading decides its fate — the alarming state cancels it whatever
/// `IgnorePollAlarmFailure` says, a status that cannot be retrieved cancels it only where that
/// member is false, and every other retrieved state lets it run on. A cancelled run ends
/// `Cancelled` where it stands with the fixed `FailureMessage` and `TriggeredAlarms` naming the
/// alarm at the state the poll read; the step it stood at is `Cancelled` and the step after it
/// is never entered.
///
/// The rows span what the rule generalises over: every `StateValue` CloudWatch declares (that
/// service's own `ALARM_STATE_ALARM`, `ALARM_STATE_OK` and `ALARM_STATE_INSUFFICIENT_DATA`
/// constants), an alarm that stops existing, both values of `IgnorePollAlarmFailure`, the kinds
/// of alarm CloudWatch holds under one name space, and an automation that names no alarm at all
/// beside an alarm that is firing.
#[tokio::test]
async fn a_running_automations_monitored_alarm_is_polled_between_its_steps() {
    let (router, engine) = service();

    // One row per reading, as [`Row`] lays them out.
    let rows: &[Row] = &[
        (
            "the watched alarm enters ALARM",
            AlarmKind::Metric,
            MidRun::Moves(cloudwatch::ALARM_STATE_ALARM),
            false,
            true,
            Some("ALARM"),
        ),
        (
            "the watched alarm enters ALARM and poll failures are ignored",
            AlarmKind::Metric,
            MidRun::Moves(cloudwatch::ALARM_STATE_ALARM),
            true,
            true,
            Some("ALARM"),
        ),
        (
            "the watched alarm is deleted",
            AlarmKind::Metric,
            MidRun::Vanishes,
            false,
            true,
            Some("UNKNOWN"),
        ),
        (
            "the watched alarm is deleted and poll failures are ignored",
            AlarmKind::Metric,
            MidRun::Vanishes,
            true,
            true,
            None,
        ),
        (
            "the watched alarm stays healthy",
            AlarmKind::Metric,
            MidRun::Stays,
            false,
            true,
            None,
        ),
        (
            "the watched alarm has not enough data to grade",
            AlarmKind::Metric,
            MidRun::Moves(cloudwatch::ALARM_STATE_INSUFFICIENT_DATA),
            false,
            true,
            None,
        ),
        (
            "the watched alarm returns to OK",
            AlarmKind::Metric,
            MidRun::Moves(cloudwatch::ALARM_STATE_OK),
            true,
            true,
            None,
        ),
        (
            "a watched LOG alarm enters ALARM",
            AlarmKind::Log,
            MidRun::Moves(cloudwatch::ALARM_STATE_ALARM),
            false,
            true,
            Some("ALARM"),
        ),
        (
            "an automation that watches no alarm beside one that is firing",
            AlarmKind::Metric,
            MidRun::Moves(cloudwatch::ALARM_STATE_ALARM),
            false,
            false,
            None,
        ),
    ];

    for (index, (case, kind, mid_run, ignore, watching, stopped_at)) in rows.iter().enumerate() {
        // One alarm and one runbook per row, so no row can read or move another's.
        let alarm = format!("watched-{index}");
        let document = format!("Watched-{index}");
        two_wait_runbook(&router, &document).await;
        // "When this operation creates an alarm, the alarm state is immediately set to
        // INSUFFICIENT_DATA. The alarm is then evaluated and its state is set appropriately."
        // — every row starts from an alarm the account holds in the healthy state, so what it
        // asserts is what the poll makes of the MOVE below and not of the start.
        hold_alarm(&engine, *kind, &alarm, cloudwatch::ALARM_STATE_OK);

        let watched = watching.then_some((alarm.as_str(), *ignore));
        let execution_id = started(&router, case, &document, watched).await;
        let running = read(&router, case, &execution_id).await;
        assert_eq!(
            text(&running, "AutomationExecutionStatus"),
            "InProgress",
            "case {case:?}: expected the automation to be running before its alarm moves, got \
             {running}"
        );
        assert!(
            running["TriggeredAlarms"].is_null(),
            "case {case:?}: expected no alarm to have been invoked before its alarm moves, got \
             {running}"
        );

        match mid_run {
            MidRun::Moves(state) => hold_alarm(&engine, *kind, &alarm, state),
            MidRun::Vanishes => forget_alarm(&engine, &alarm),
            MidRun::Stays => {}
        }

        let after = read(&router, case, &execution_id).await;
        let status = text(&after, "AutomationExecutionStatus");
        match stopped_at {
            Some(state) => {
                assert_eq!(
                    status, "Cancelled",
                    "case {case:?}: expected the automation to be cancelled by its alarm, got \
                     {after}"
                );
                assert_eq!(
                    text(&after, "FailureMessage"),
                    CANCELLED_BY_ALARM,
                    "case {case:?}: expected the alarm cancellation message, got {after}"
                );
                assert_eq!(
                    after["TriggeredAlarms"],
                    json!([{"Name": alarm, "State": state}]),
                    "case {case:?}: expected the configured alarm to be reported as invoked at \
                     {state:?}, got {after}"
                );
                assert_eq!(
                    (
                        step_status(&after, "holdOn"),
                        step_status(&after, "thenOn"),
                    ),
                    ("Cancelled".to_string(), "Pending".to_string()),
                    "case {case:?}: expected the step it stood at to be cancelled and the step \
                     after it never to be entered, got {after}"
                );
                assert!(
                    !after["ExecutionEndTime"].is_null(),
                    "case {case:?}: expected the cancelled automation to carry an end instant, \
                     got {after}"
                );
            }
            None => {
                assert_eq!(
                    status, "InProgress",
                    "case {case:?}: expected the automation to run on, got {after}"
                );
                assert!(
                    after["TriggeredAlarms"].is_null()
                        && after["FailureMessage"].is_null(),
                    "case {case:?}: expected no alarm to have been invoked and no failure \
                     message, got {after}"
                );
            }
        }
    }
}

/// RULE: the cancellation an alarm earned is the automation's own terminal outcome — a later
/// read reports the same status, the same `FailureMessage` and the same `TriggeredAlarms`, the
/// alarm going back to its healthy state moves nothing, and the execution listing reports the
/// run exactly as the execution read does.
#[tokio::test]
async fn an_alarm_cancellation_is_the_automations_terminal_outcome() {
    let (router, engine) = service();
    let case = "an automation cancelled by its alarm";
    let alarm = "terminal-watch";
    two_wait_runbook(&router, "TerminalWatch").await;
    hold_alarm(&engine, AlarmKind::Metric, alarm, cloudwatch::ALARM_STATE_OK);
    let execution_id = started(&router, case, "TerminalWatch", Some((alarm, false))).await;
    let running = read(&router, case, &execution_id).await;
    assert_eq!(
        text(&running, "AutomationExecutionStatus"),
        "InProgress",
        "case {case:?}: expected the automation to be running first, got {running}"
    );

    hold_alarm(
        &engine,
        AlarmKind::Metric,
        alarm,
        cloudwatch::ALARM_STATE_ALARM,
    );
    let cancelled = read(&router, case, &execution_id).await;
    assert_eq!(
        text(&cancelled, "AutomationExecutionStatus"),
        "Cancelled",
        "case {case:?}: expected the alarm to cancel the automation, got {cancelled}"
    );
    let ended_at = cancelled["ExecutionEndTime"].clone();

    // The alarm goes back to the healthy state: an automation that has ended is running
    // nothing for a later poll to change.
    hold_alarm(&engine, AlarmKind::Metric, alarm, cloudwatch::ALARM_STATE_OK);
    let again = read(&router, case, &execution_id).await;
    assert_eq!(
        (
            text(&again, "AutomationExecutionStatus"),
            text(&again, "FailureMessage"),
            again["TriggeredAlarms"].clone(),
            again["ExecutionEndTime"].clone(),
        ),
        (
            "Cancelled".to_string(),
            CANCELLED_BY_ALARM.to_string(),
            json!([{"Name": alarm, "State": "ALARM"}]),
            ended_at,
        ),
        "case {case:?}: expected the terminal outcome to stand, got {again}"
    );

    let (status, listed) = call(
        &router,
        "DescribeAutomationExecutions",
        &json!({
            "Filters": [{"Key": "ExecutionId", "Values": [execution_id]}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationExecutions, got {status} with \
         {listed:?}"
    );
    let row = listed["AutomationExecutionMetadataList"][0].clone();
    assert_eq!(
        (
            text(&row, "AutomationExecutionStatus"),
            text(&row, "FailureMessage"),
            row["TriggeredAlarms"].clone(),
        ),
        (
            "Cancelled".to_string(),
            CANCELLED_BY_ALARM.to_string(),
            json!([{"Name": alarm, "State": "ALARM"}]),
        ),
        "case {case:?}: expected the listing to report the run as the execution read does, got \
         {row}"
    );
}
