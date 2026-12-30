// SPDX-License-Identifier: CC0-1.0

//! The same rule as [`crate::composite_rule_over_published_children`] — a composite alarm's
//! state is its `AlarmRule` over the current states of the alarms it references, re-derived
//! whenever one of those alarms changes state — driven the way a CLIENT drives it: datapoints
//! published with no time stamp of their own, so each lands in the period window the clock is
//! in and is graded once that window is inside its alarm's evaluation range, and the whole
//! ALARM/OK cycle of the rule is reached without the publisher placing anything.
//!
//! What this adds to the table suite is that no step of the cycle depends on where the
//! publisher put its data: the sibling suite places each datapoint in a window the evaluation
//! already grades, which makes the rows fast and the windows exact; here the clock has to carry
//! each child's transition, and the parent follows its children whenever their own evaluation
//! moves them. That is how the recorded scenario reaches the rule, and it is the only way the
//! wait between a publish and the parent's transition is exercised at all.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::composite_rule_over_published_children::{
    alarm_of, assert_transition, await_state, awaited_notifications, child_alarm, cw,
    given_topic_with_subscribed_queue, Child, ALARM, BREACHING, CLEARING, COMPOSITE,
    INSUFFICIENT_DATA, METRIC, NAMESPACE, OK,
};
use crate::harness::{emulator, now_secs, Emulator};

/// The children's `Period`, in seconds: the shortest the documentation allows, which is also
/// the recorded one — "Specifying 10, 20, or 30 also sets this alarm as a high-resolution
/// alarm" (`PutMetricAlarmInput$Period`).
const PERIOD_SECS: f64 = 10.0;

/// The rule under test: both children have to be in ALARM.
fn rule() -> String {
    format!(
        "ALARM(\"{}\") AND ALARM(\"{}\")",
        Child::A.name(),
        Child::B.name()
    )
}

/// Publish `value` for `child` with no time stamp, the way a client publishes what is happening
/// now: "If you omit Timestamp, CloudWatch uses the time the data was received."
/// (`smithy_query(query="doc",shape="MetricDatum",member="Timestamp")`) The resolution is the
/// one a sub-minute period needs, so the datapoint keeps the instant it was published at.
///
/// Answers the instant it was published at, which is what says WHICH period window it landed in.
async fn publish(emulator: &Emulator, child: Child, value: f64) -> f64 {
    let at = now_secs();
    cw(
        emulator,
        "PutMetricData",
        &json!({
            "Namespace": NAMESPACE,
            "MetricData": [{
                "MetricName": METRIC,
                "Dimensions": [{"Name": "Child", "Value": child.name()}],
                "Value": value,
                "StorageResolution": 1,
            }],
        }),
    )
    .await;
    at
}

/// How long a wait for the clock to leave a period window keeps looking: many times the window
/// itself, so a stalled host fails the case instead of hanging it. Nothing is asserted about how
/// long it really took.
const WINDOW_TURNOVER_DEADLINE: Duration = Duration::from_secs(60);

/// How often that wait looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// Which period window of a child's grid `instant` falls in.
fn window_of(instant: f64) -> f64 {
    (instant / PERIOD_SECS).floor()
}

/// Wait until the clock has left the window the datapoint published at `published_at` landed in.
///
/// A window is aggregated into ONE datapoint with the alarm's `Statistic` — "CloudWatch
/// aggregates all data points with time stamps that fall within each one-hour period"
/// (`smithy_query(query="doc",shape="GetMetricStatistics")`) — so a second value a client
/// publishes for the same child inside that window would be folded together with the first (here,
/// under `Maximum`, hidden by it). A client whose next reading means to be graded on its own waits
/// for the window to turn over, which is a CONDITION of the metric grid rather than a span of this
/// host's clock.
async fn until_a_later_window_than(case: &str, published_at: f64) {
    let deadline = Instant::now() + WINDOW_TURNOVER_DEADLINE;
    while window_of(now_secs()) <= window_of(published_at) && Instant::now() < deadline {
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
    assert!(
        window_of(now_secs()) > window_of(published_at),
        "case {case:?}: the clock must leave the {PERIOD_SECS}-second window the datapoint \
         published at {published_at} landed in"
    );
}

/// The runtime flavour the booted emulator serves on, so the evaluation pass and the alarm
/// clock run the way they do in production rather than inline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_conjunction_completes_its_cycle_over_datapoints_published_as_they_happen() {
    let case = "two children published as they happen";
    let reads = [Child::A, Child::B];
    let emulator = emulator();
    let (topic, url) = given_topic_with_subscribed_queue(&emulator, "composite-live").await;

    for child in reads {
        cw(
            &emulator,
            "PutMetricAlarm",
            &child_alarm(PERIOD_SECS, child.name()),
        )
        .await;
    }
    let rule = rule();
    cw(
        &emulator,
        "PutCompositeAlarm",
        &json!({
            "AlarmName": COMPOSITE,
            "AlarmRule": rule,
            "AlarmActions": [topic.clone()],
            "OKActions": [topic.clone()],
        }),
    )
    .await;
    // Both children are in INSUFFICIENT_DATA, so the conjunction is false and the first
    // evaluation puts the parent in OK and executes the actions of that state.
    await_state(&emulator, case, "CompositeAlarms", COMPOSITE, OK).await;
    awaited_notifications(&emulator, case, &url, 1).await;

    // Only one child breaches: the conjunction stays false, so the parent holds OK and
    // executes nothing.
    let breached_at = publish(&emulator, Child::A, BREACHING).await;
    await_state(&emulator, case, "MetricAlarms", Child::A.name(), ALARM).await;
    let held = await_state(&emulator, case, "CompositeAlarms", COMPOSITE, OK).await;
    assert_eq!(
        alarm_of(&emulator, "MetricAlarms", Child::B.name()).await["StateValue"].as_str(),
        Some(INSUFFICIENT_DATA),
        "case {case:?}: the child nothing was published for must still report insufficient data"
    );
    awaited_notifications(&emulator, case, &url, 0).await;

    // The second child breaches: the conjunction becomes true and the parent transitions once,
    // attributing the change to the child that completed the rule.
    publish(&emulator, Child::B, BREACHING).await;
    await_state(&emulator, case, "MetricAlarms", Child::B.name(), ALARM).await;
    let fired = await_state(&emulator, case, "CompositeAlarms", COMPOSITE, ALARM).await;
    assert_ne!(
        fired["StateTransitionedTimestamp"], held["StateTransitionedTimestamp"],
        "case {case:?}: the transition must move the alarm's transition instant, got {fired}"
    );
    assert_transition(
        &emulator,
        case,
        &reads,
        &fired,
        Child::B,
        ALARM,
        OK,
        &rule,
        &url,
    )
    .await;

    // The first child clears: its next reading is published once the window its breach landed in
    // has turned over, so the clearing value is a datapoint of its own rather than one folded
    // together with the breach. The conjunction is false again, so the parent returns to OK and
    // the actions of THAT state are executed once.
    until_a_later_window_than(case, breached_at).await;
    publish(&emulator, Child::A, CLEARING).await;
    await_state(&emulator, case, "MetricAlarms", Child::A.name(), OK).await;
    let cleared = await_state(&emulator, case, "CompositeAlarms", COMPOSITE, OK).await;
    assert_transition(
        &emulator,
        case,
        &reads,
        &cleared,
        Child::A,
        OK,
        ALARM,
        &rule,
        &url,
    )
    .await;
}
