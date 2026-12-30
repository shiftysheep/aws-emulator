// SPDX-License-Identifier: CC0-1.0

//! The lifecycle of an alarm MUTED at its creation and un-muted later, end to end over the wire:
//! what it reports while its actions are off, and what the next transition into `ALARM` executes
//! once they are back on.
//!
//! ONE rule, asserted over a table: **an alarm whose `ActionsEnabled` is false EVALUATES exactly
//! like any other — the evaluated range of its sliding window advances with the evaluation, so a
//! datapoint published into the period the clock is in moves the alarm to `ALARM` at the next
//! evaluation, inside the granule that datapoint landed in — while no action of it runs, so its
//! history holds no `Action` item at all; and after `EnableAlarmActions` the NEXT transition into
//! `ALARM` executes the list configured for that state and records one `Action` item per action,
//! whose summary is "Successfully executed action " and the action's own ARN.**
//!
//! Where it comes from. "Indicates whether actions should be executed during any changes to the
//! alarm state" (`smithy_query(query="shape",shape="MetricAlarm")`, member `ActionsEnabled`) is
//! about the ACTIONS and says nothing about the evaluation; `DisableAlarmActions` is documented as
//! "Disables the actions for the specified alarms. When an alarm's actions are disabled, the alarm
//! actions do not execute when the alarm state changes"
//! (`smithy_query(query="operation",operation="DisableAlarmActions")`) — the state changes, the
//! actions do not run. The range that change is computed over is the alarm's evaluation window:
//! "If you don't set `EvaluationWindow`, the alarm uses a `SlidingWindow` by default"
//! (`smithy_query(query="shape",shape="EvaluationWindow")`), which "advances each time the alarm is
//! evaluated, forming a rolling time window … Choose a sliding window when you need the fastest
//! detection", so the period the clock is in is graded as it stands. `EnableAlarmActions` takes
//! `AlarmNames` and answers nothing (`smithy_query(query="operation",operation="EnableAlarmActions")`),
//! and what an executed action leaves behind is an `AlarmHistoryItem` of `HistoryItemType`
//! `Action` ("The type of alarm history item",
//! `smithy_query(query="shape",shape="AlarmHistoryItem")`).
//!
//! Why it matters beyond one request: a client that mutes an alarm for a maintenance window and
//! later calls `EnableAlarmActions` watches exactly these two observations — the muted alarm's own
//! `ALARM` state, and the `Action` item of the execution that resumes. An alarm whose action is a
//! scaling policy is the case this suite drives, because that is the wiring a client watching a
//! scaled resource uses: the policy's ARN is what the summary names, and the hand-over to the
//! service that owns the policy is what the scaled resource then follows.
//!
//! The rows differ along what the rule generalises over: the alarm's `Period` (the minute a client
//! watching a service writes, a multiple of it whose period spans several of the minutes its series
//! is stored at, and the shortest high-resolution cadence there is) and the granularity the series
//! is stored at. Every wait polls for its CONDITION with a generous deadline; the window the
//! verdict was taken over is held against the instant the evaluation queried the series at only
//! when that evaluation ran in the same granule as the publish, which the metric grid decides
//! rather than the speed of the host.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    alarm_history_items, build_router, described_alarm, document_instant_secs, now_secs, ok,
    AlarmKind, LOOK_INTERVAL, REGION, WORK_WAIT,
};

/// The customer namespace every row publishes into, and the metric inside it.
const NAMESPACE: &str = "Custom/MutedAlarmActions";
const METRIC: &str = "IdleSignal";

/// The account the emulator mints its own ARNs under, which an action's ARN names too.
const ACCOUNT: &str = "000000000000";

/// The threshold every row's alarm is compared against, and the value it publishes, which crosses
/// it.
const THRESHOLD: f64 = 1.0;
const BREACHING_VALUE: f64 = 5.0;

/// The granularity a REGULAR-resolution series is stored at, in seconds: "Setting this to 60
/// specifies this metric as regular resolution, which CloudWatch stores at 1-minute resolution."
/// (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`).
const REGULAR_RESOLUTION_SECS: f64 = 60.0;

/// How far apart two instants may read and still be the same instant: a document holds an instant
/// to the MILLISECOND, so one it writes for a computed instant is that instant rounded.
const INSTANT_TOLERANCE_SECS: f64 = 0.0015;

/// One row of the table.
#[derive(Clone, Copy, Debug)]
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The alarm's `Period`, in seconds.
    period: i64,
    /// The `StorageResolution` the row publishes its datapoints at, or `None` for a publish that
    /// names none — "if you do not specify it the default of 60 is used"
    /// (`smithy_query(query="doc",shape="MetricDatum",member="StorageResolution")`).
    storage_resolution: Option<i64>,
}

/// The table: one row per shape the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        // The recorded shape: the cadence a client watching another service's series writes.
        case: "a one-minute alarm over a regular-resolution series",
        period: 60,
        storage_resolution: None,
    },
    Row {
        // A period WIDER than the granule its series is read at, so the granule the range advances
        // into is one of several minutes the period covers.
        case: "a five-minute alarm over a regular-resolution series",
        period: 300,
        storage_resolution: Some(60),
    },
    Row {
        // The shortest cadence an alarm may be evaluated on, over a series stored down to the
        // second ("Valid values are 10, 20, 30, and any multiple of 60",
        // `smithy_query(query="doc",shape="PutMetricAlarmInput",member="Period")`).
        case: "a high-resolution alarm on the shortest cadence there is",
        period: 10,
        storage_resolution: Some(1),
    },
];

impl Row {
    /// The granularity this row's series is read at, in seconds: the minute, or the alarm's own
    /// period where that is finer.
    #[allow(clippy::cast_precision_loss)]
    fn granule_secs(self) -> f64 {
        (self.period as f64).clamp(1.0, REGULAR_RESOLUTION_SECS)
    }

    /// The dimension set this row publishes and watches under: its own, so one row's series is no
    /// other's.
    fn dimensions(self) -> Value {
        json!([{"Name": "Case", "Value": self.case}])
    }
}

/// The Application Auto Scaling policy ARN a row's alarm fires: "Auto Scaling policy:
/// arn:aws:autoscaling:region:account-id:scalingPolicy:policy-id:autoScalingGroupName/group-friendly-name:policyName/policy-friendly-name"
/// (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions")`) is the form such
/// an ARN is written in, with the scalable target in the field the group would name for a policy
/// Application Auto Scaling minted (`scalingPolicy:<policy id>:resource/<service namespace>/<resource
/// id>:policyName/<name>`).
fn policy_arn(index: usize) -> String {
    format!(
        "arn:aws:autoscaling:{REGION}:{ACCOUNT}:scalingPolicy:\
         7bb0e3a5-0000-4000-8000-00000000000{index}:resource/ecs/service/orders/api-{index}:\
         policyName/scale-in"
    )
}

/// The summary the history item of one executed action carries: the fixed text and the action's own
/// ARN.
fn executed_summary(action: &str) -> String {
    format!("Successfully executed action {action}")
}

/// The alarm one row configures: MUTED at its creation, firing `action` on a move into `ALARM`.
///
/// `ignore` is the missing-data arm the recorded client asks for — "the current alarm state is
/// maintained" (`PutMetricAlarmInput$TreatMissingData`) — so nothing but a graded datapoint moves
/// the alarm.
fn muted_alarm(row: &Row, name: &str, action: &str) -> Value {
    json!({
        "AlarmName": name,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": row.dimensions(),
        "Statistic": "Maximum",
        "Period": row.period,
        "EvaluationPeriods": 1,
        "Threshold": THRESHOLD,
        "ComparisonOperator": "GreaterThanOrEqualToThreshold",
        "TreatMissingData": "ignore",
        "ActionsEnabled": false,
        "AlarmActions": [action],
    })
}

/// Publish one breaching datapoint of a row's series with NO time stamp, the way a client
/// publishes what is happening now — "If you do not specify a time stamp, the time stamp of the
/// data point is the time that `PutMetricData` was called"
/// (`smithy_query(query="doc",shape="MetricDatum",member="Timestamp")`) — and answer the instant it
/// was published at.
async fn publish_breaching(router: &MultiServiceRouter, row: &Row) -> f64 {
    let mut datum = json!({
        "MetricName": METRIC,
        "Dimensions": row.dimensions(),
        "Value": BREACHING_VALUE,
        "Unit": "Count",
    });
    if let Some(resolution) = row.storage_resolution {
        datum["StorageResolution"] = json!(resolution);
    }
    let at = now_secs();
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": [datum]}),
    )
    .await;
    at
}

/// The alarm `name` as `DescribeAlarms` reports it.
async fn reported(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    described_alarm(router, AlarmKind::Metric, name)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: DescribeAlarms reports no alarm {name}"))
}

/// Look at `name` until it reports `wanted`, and answer it as it then read — a wait on the
/// CONDITION with a generous deadline, so a row that never reaches the state fails on what it last
/// read instead of hanging.
async fn until_state(router: &MultiServiceRouter, case: &str, name: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let alarm = reported(router, case, name).await;
        if alarm.get("StateValue").and_then(Value::as_str) == Some(wanted)
            || Instant::now() >= deadline
        {
            return alarm;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The decision record a described alarm reports, parsed: it is "an explanation for the alarm
/// state, in JSON format" (`MetricAlarm$StateReasonData`), so a consumer reads it as a document.
fn decision_record(case: &str, alarm: &Value) -> Value {
    let text = alarm
        .get("StateReasonData")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected StateReasonData, got {alarm}"));
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case:?}: StateReasonData is not JSON: {error}"))
}

/// One instant a decision record carries, as epoch seconds.
fn instant_of(case: &str, record: &Value, member: &str) -> f64 {
    record
        .get(member)
        .and_then(Value::as_str)
        .and_then(document_instant_secs)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} instant, got {record}"))
}

/// The instants of the windows the verdict rests on — each the START of the period it was
/// aggregated out of.
fn graded_instants(record: &Value) -> Vec<f64> {
    record
        .get("evaluatedDatapoints")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            entry
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(document_instant_secs)
        })
        .collect()
}

/// The summaries of the `Action` history items recorded for `name`, oldest first.
async fn action_summaries(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    alarm_history_items(router, AlarmKind::Metric, name, "Action")
        .await
        .iter()
        .filter_map(|item| {
            item.get("HistorySummary")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .collect()
}

/// How many times a row looks again for an `Action` item that must NEVER be recorded. Each look is
/// a round trip, and the alarm's own evaluation falls due a short span after every one of them, so
/// the muted alarm is re-graded several times over while its history is watched.
const ABSENCE_LOOKS: usize = 5;

/// Look at `name`'s `Action` history [`ABSENCE_LOOKS`] times over and answer everything it held —
/// which the muted leg expects to be nothing.
async fn nothing_executed(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..ABSENCE_LOOKS {
        seen.extend(action_summaries(router, name).await);
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
    seen
}

/// Look at `name`'s `Action` history until it holds at least one item, and answer the summaries it
/// then held.
async fn until_executed(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let summaries = action_summaries(router, name).await;
        if !summaries.is_empty() || Instant::now() >= deadline {
            return summaries;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE: a muted alarm still evaluates and reaches `ALARM` inside the granule its breach landed in
/// while executing nothing, and the first transition after `EnableAlarmActions` executes its
/// `AlarmActions` and records one `Action` item naming each.
#[tokio::test]
async fn a_muted_alarm_evaluates_and_resumes_its_actions_when_they_are_enabled() {
    let router = build_router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("muted-{index}");
        let action = policy_arn(index);
        ok(&router, "PutMetricAlarm", &muted_alarm(row, &name, &action)).await;

        // The breach: published with no time stamp of its own, into the period the clock is in.
        let granule = row.granule_secs();
        let published_at = publish_breaching(&router, row).await;

        // THE FIRST HALF: the muted alarm evaluates. It reports ALARM over the breach while its
        // switch reads false.
        let alarm = until_state(&router, case, &name, "ALARM").await;
        assert_eq!(
            alarm.get("StateValue").and_then(Value::as_str),
            Some("ALARM"),
            "case {case:?}: an alarm whose actions are off still evaluates its series, got {alarm}"
        );
        assert_eq!(
            alarm.get("ActionsEnabled").and_then(Value::as_bool),
            Some(false),
            "case {case:?}: the alarm reports its actions as off while it reaches that state, got \
             {alarm}"
        );
        // And the window that verdict was taken over was still OPEN when the evaluation queried
        // the series: the rolling range advanced INTO the period the breach landed in rather than
        // waiting for its boundary. Held against the record only where that evaluation ran in the
        // same granule as the publish — on a host so loaded that the granule turned over first, the
        // range had advanced past it and there is nothing for this half to say.
        let record = decision_record(case, &alarm);
        let query_date = instant_of(case, &record, "queryDate");
        if (published_at / granule).floor() == (query_date / granule).floor() {
            #[allow(clippy::cast_precision_loss)]
            let period = row.period as f64;
            let graded = graded_instants(&record);
            let newest = graded.iter().copied().reduce(f64::max).unwrap_or_else(|| {
                panic!("case {case:?}: expected the record to name the window it graded, got {record}")
            });
            assert!(
                newest <= query_date + INSTANT_TOLERANCE_SECS
                    && query_date < newest + period,
                "case {case:?}: the verdict was taken over the window [{newest}, {}) the breach \
                 landed in, which the evaluation queried the series at {query_date} from inside, \
                 got {record}",
                newest + period
            );
        }

        // And nothing of it ran: a muted transition executes no action, so the history holds no
        // Action item however often the alarm is re-graded while it is watched.
        let withheld = nothing_executed(&router, &name).await;
        assert!(
            withheld.is_empty(),
            "case {case:?}: an alarm whose actions are off executes none of them, so its history \
             holds no Action item, got {withheld:?}"
        );

        // THE SECOND HALF: the switch is turned back on, and the alarm says so.
        ok(
            &router,
            "EnableAlarmActions",
            &json!({"AlarmNames": [name.clone()]}),
        )
        .await;
        let enabled = reported(&router, case, &name).await;
        assert_eq!(
            enabled.get("ActionsEnabled").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: EnableAlarmActions must turn the switch back on, got {enabled}"
        );

        // The next transition into ALARM: the alarm is re-armed through OK and the client publishes
        // a fresh breaching datapoint, which is what asks its evaluation for a verdict again.
        ok(
            &router,
            "SetAlarmState",
            &json!({
                "AlarmName": name.clone(),
                "StateValue": "OK",
                "StateReason": "rearm after enabling actions",
            }),
        )
        .await;
        publish_breaching(&router, row).await;
        let fired = until_state(&router, case, &name, "ALARM").await;
        assert_eq!(
            fired.get("StateValue").and_then(Value::as_str),
            Some("ALARM"),
            "case {case:?}: the re-armed alarm must reach ALARM over the fresh breach, got {fired}"
        );

        // And THAT transition executed the action list of the state it moved to, once, recorded
        // with the summary of an execution naming the action's own ARN.
        let executed = until_executed(&router, &name).await;
        assert_eq!(
            executed,
            vec![executed_summary(&action)],
            "case {case:?}: the transition made with the actions enabled must record exactly one \
             Action item naming {action}, got {executed:?}"
        );
    }
}
