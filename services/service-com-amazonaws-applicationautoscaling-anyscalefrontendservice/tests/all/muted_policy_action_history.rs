// SPDX-License-Identifier: CC0-1.0

//! What an alarm's HISTORY accounts for when its action switch withheld the step scaling policies
//! it names, and when the next transition executed them.
//!
//! RULE: an alarm's history is the account of the actions its transitions EXECUTED — each
//! execution records one `Action` item ("the type of alarm history item",
//! `AlarmHistoryItem$HistoryItemType`) whose `HistorySummary` ("a summary of the alarm history, in
//! text format") names the action it executed — and `ActionsEnabled` decides whether a transition
//! executes its list at all: "indicates whether actions should be executed during any changes to
//! the alarm state" (`MetricAlarm$ActionsEnabled`), over "the actions to execute when this alarm
//! transitions to the ALARM state from any other state. Each action is specified as an Amazon
//! Resource Name (ARN)" (`PutMetricAlarmInput$AlarmActions`). So a transition made while the
//! switch is off accounts for nothing — no `Action` item, no scaling activity on any target a
//! named policy scales, and no movement of the capacity those targets hold — and the transition
//! made once `EnableAlarmActions` has turned it back on accounts for exactly ONE `Action` item per
//! action it executed, each naming its own action, with the policies those actions named moving
//! the capacity of the resources they scale.
//!
//! What this suite covers that the sibling [`crate::muted_alarm_activity_log`] does not: the
//! alarm's own ACCOUNT of the hand-over, which is what a client reads when it asks whether a muted
//! policy was really withheld and whether enabling the actions resumed it — the activity log
//! answers what the scaling service then did, and the history answers what the alarm executed. The
//! rows span what the rule generalises over: HOW MANY actions the executed list carries (one, and
//! two naming policies of two scalable targets in different namespaces, so the account is one item
//! per action rather than one per transition), how the switch came to be off (the create states
//! it, and `DisableAlarmActions` turns it off on an alarm created with it on), the scalable
//! dimension, and the direction of the step.
//!
//! The dimensions and the scaling property each one names are read off
//! `RegisterScalableTarget$ScalableDimension` ("ecs:service:DesiredCount - The task count of an
//! ECS service", "dynamodb:table:ReadCapacityUnits - The provisioned read capacity for a DynamoDB
//! table").

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::emulator::{resource_id_for, Emulator};

/// The metric the rows' alarms watch, in a customer namespace so a published datapoint goes over
/// the wire exactly as a client's does.
const METRIC_NAMESPACE: &str = "Emulator/MutedPolicyActionHistory";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "Load";
/// The threshold the rows' alarms compare against, and a value that breaches it.
const THRESHOLD: f64 = 50.0;
/// See [`THRESHOLD`].
const BREACHING_VALUE: f64 = 100.0;

/// The alarm's evaluation cadence, in seconds: the shortest regular-resolution period, which is
/// what a client writes when it watches a per-minute series (`PutMetricAlarmInput$Period`: "Valid
/// values are 10, 20, 30, and any multiple of 60").
const ALARM_PERIOD_SECS: i32 = 60;

/// The `HistoryItemType` an execution of an action is recorded under
/// (`smithy_query(query="shape",shape="HistoryItemType")`: `ConfigurationUpdate | StateUpdate |
/// Action | AlarmContributorStateUpdate | AlarmContributorAction`).
const ACTION_ITEM: &str = "Action";

/// The opening text of the summary of an execution that SUCCEEDED, which the action's own ARN
/// completes.
const EXECUTED: &str = "Successfully executed action";

/// The terminal `ScalingActivityStatusCode` of a movement whose capacity took effect.
const SUCCESSFUL: &str = "Successful";

/// How long a poll keeps looking for what the CLOCK performs, and how long it sleeps between
/// looks.
///
/// Generous: every leg of this chain is owed by a clock — the evaluation that grades a published
/// datapoint, the evaluation that takes a forced state back, the execution the transition raises
/// and the fulfilment that ends the activity — and each poll stops the instant its own condition
/// holds, so the deadline only turns a failure into a failure rather than a hang. Nothing in the
/// emulator is slept for.
const POLL_FOR: Duration = Duration::from_secs(90);
/// See [`POLL_FOR`].
const POLL_EVERY: Duration = Duration::from_millis(200);

/// How many rounds the muted leg is WATCHED over before the actions are called withheld.
///
/// A watch and not a sleep: every round re-reads the alarm's history, the activity log of each
/// target and the capacity each scaled resource holds, and fails on the first round that shows a
/// withheld action accounted for. The alarm has already graded the breach and moved into `ALARM`
/// before the watch begins, so what the rounds look for is the execution that transition would
/// have raised: they span many passes of the SCALING clock — the one that performs an execution an
/// alarm has raised, which looks again about four times a second
/// (`state::policy_execution::SCALING_CLOCK_WAIT`) — rather than a further alarm evaluation.
const WITHHELD_ROUNDS: usize = 12;

/// One scalable target a row's alarm drives, and what the single step of its policy moves it to.
struct Scaled {
    /// The dimension the target is registered on, which decides the namespace the scaled resource
    /// lives in, the resource id that names it ([`resource_id_for`]) and the property phrasing its
    /// activities use.
    dimension: &'static str,
    /// The policy put on that target, whose `PolicyARN` the alarm names as one of its actions.
    policy: &'static str,
    /// The window the target is registered with; its floor is the capacity the resource is created
    /// holding.
    window: (i64, i64),
    /// The capacity the resource holds going in.
    starting: i64,
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// The capacity the delivered movement sets: the adjustment applied to `starting`, clamped
    /// into the registered window.
    delivered: i64,
    /// The scaling property that capacity is named by, in the words that namespace's own
    /// activities use.
    property: &'static str,
    /// Which capacity of a DynamoDB table this one scales, for reading the movement back in the
    /// service that OWNS the resource: `Some(true)` the read capacity, and `None` for the ECS task
    /// count.
    reads_capacity: Option<bool>,
}

/// One row: how the switch came to be off, and the targets the muted alarm's actions name.
struct Row {
    case: &'static str,
    /// Whether the create states the switch off, as against `DisableAlarmActions` turning it off
    /// on an alarm created with it on.
    muted_at_creation: bool,
    /// The targets this row's one alarm drives, one policy each.
    scaled: &'static [Scaled],
}

const CATALOG: &[Row] = &[
    Row {
        // The recorded shape: an alarm created with its actions off over a service of one task,
        // which scales in to none once they are on.
        case: "one step policy named by an alarm created with its actions off",
        muted_at_creation: true,
        scaled: &[Scaled {
            dimension: "ecs:service:DesiredCount",
            policy: "withheld-scale-in",
            window: (0, 1),
            starting: 1,
            adjustment: -1,
            delivered: 0,
            property: "desired count",
            reads_capacity: None,
        }],
    },
    Row {
        // The other way the switch comes off, the other direction, and TWO actions in the one list
        // — policies of two targets in different namespaces, so the account is one item per
        // action.
        case: "two step policies named by an alarm DisableAlarmActions switched off",
        muted_at_creation: false,
        scaled: &[
            Scaled {
                dimension: "ecs:service:DesiredCount",
                policy: "withheld-scale-out",
                window: (1, 4),
                starting: 1,
                adjustment: 2,
                delivered: 3,
                property: "desired count",
                reads_capacity: None,
            },
            Scaled {
                dimension: "dynamodb:table:ReadCapacityUnits",
                policy: "withheld-read-units",
                window: (1, 10),
                starting: 1,
                adjustment: 6,
                delivered: 7,
                property: "read capacity units",
                reads_capacity: Some(true),
            },
        ],
    },
];

#[tokio::test]
async fn the_history_accounts_for_the_executed_actions_and_for_nothing_the_switch_withheld() {
    for row in CATALOG {
        drive(row).await;
    }
}

/// Drive ONE row end to end and assert the rule on it.
async fn drive(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let mut targets: Vec<(Value, String)> = Vec::new();
    for scaled in row.scaled {
        let target = emulator
            .given_target(scaled.dimension, scaled.window.0, scaled.window.1)
            .await;
        let held = held_capacity(&emulator, scaled).await;
        assert_eq!(
            held, scaled.starting,
            "case {case:?}: expected the {} target to start at {} unit(s), got {held}",
            scaled.dimension, scaled.starting
        );
        let policy_arn = given_policy(&emulator, &target, scaled, case).await;
        targets.push((target, policy_arn));
    }
    let actions: Vec<String> = targets.iter().map(|(_, arn)| arn.clone()).collect();
    let alarm_name = given_muted_alarm(&emulator, row, &actions).await;

    // The MUTED leg: the alarm reaches `ALARM` and its history accounts for no execution at all.
    breach(&emulator, case).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the muted alarm to reach ALARM over its breach, got {state:?}"
    );
    for round in 0..WITHHELD_ROUNDS {
        let executed = action_history(&emulator, &alarm_name, case).await;
        assert!(
            executed.is_empty(),
            "case {case:?}: round {round}: expected an alarm whose actions are switched off to \
             record no {ACTION_ITEM} history item, got {executed:?}"
        );
        for (index, scaled) in row.scaled.iter().enumerate() {
            let (target, _) = &targets[index];
            let withheld = activities(&emulator, target, case).await;
            assert!(
                withheld.is_empty(),
                "case {case:?}: round {round}: expected the {} target to record no scaling \
                 activity while the actions are switched off, got {withheld:?}",
                scaled.dimension
            );
            let held = held_capacity(&emulator, scaled).await;
            assert_eq!(
                held, scaled.starting,
                "case {case:?}: round {round}: expected the {} resource to keep its {} unit(s), \
                 got {held}",
                scaled.dimension, scaled.starting
            );
        }
        tokio::time::sleep(POLL_EVERY).await;
    }

    // The switch goes back ON, which carries out nothing that was withheld — the actions belong to
    // the transition — so the alarm is re-armed and the NEXT transition into `ALARM` is the one the
    // policies owe.
    let (status, body) = emulator
        .call_cloudwatch("EnableAlarmActions", json!({"AlarmNames": [&alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected EnableAlarmActions to answer 200, got {status} {body:?}"
    );
    let switch = reported_alarm(&emulator, &alarm_name, case).await["ActionsEnabled"].clone();
    assert_eq!(
        switch,
        json!(true),
        "case {case:?}: expected the alarm to report its actions switched on, got {switch:?}"
    );
    emulator.set_alarm_state(&alarm_name, "OK").await;
    breach(&emulator, case).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the re-armed alarm to transition back into ALARM, got {state:?}"
    );

    // Every policy that transition executed moved the capacity of the target it scales, and
    // recorded the one movement that did it.
    for (index, scaled) in row.scaled.iter().enumerate() {
        let (target, _) = &targets[index];
        let moved = awaited_capacity(&emulator, scaled).await;
        assert_eq!(
            moved, scaled.delivered,
            "case {case:?}: expected the service owning the {} resource to hold the {} unit(s) \
             the step resolves to, got {moved} (activities {:?})",
            scaled.dimension,
            scaled.delivered,
            activities(&emulator, target, case).await
        );
        let listed = awaited_settled(&emulator, target, case).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: expected the {} target to record exactly one scaling activity for the \
             transition made with the actions enabled, got {listed:?}",
            scaled.dimension
        );
        let expected_description = format!("Setting {} to {}.", scaled.property, scaled.delivered);
        assert_eq!(
            listed[0]["Description"],
            json!(expected_description),
            "case {case:?}: expected Description {expected_description:?}, got {:?}",
            listed[0]
        );
    }

    // And the alarm's own history accounts for exactly one execution per action, each naming the
    // action it executed — read LAST, so the count is what the whole chain left behind rather than
    // what it had reached when the first poll looked.
    let recorded = awaited_action_history(&emulator, &alarm_name, actions.len(), case).await;
    let mut summaries: Vec<String> = recorded.iter().map(summary).collect();
    summaries.sort();
    let mut expected: Vec<String> = actions
        .iter()
        .map(|action| format!("{EXECUTED} {action}"))
        .collect();
    expected.sort();
    assert_eq!(
        summaries, expected,
        "case {case:?}: expected one {ACTION_ITEM} item per executed action, got {recorded:?}"
    );
    for item in &recorded {
        assert_eq!(
            item["HistoryItemType"],
            json!(ACTION_ITEM),
            "case {case:?}: expected every item read under {ACTION_ITEM} to report that type, got \
             {item:?}"
        );
        assert_eq!(
            item["AlarmName"],
            json!(&alarm_name),
            "case {case:?}: expected every item to name the alarm it was recorded for, got {item:?}"
        );
    }
}

/// Put the step scaling policy of one target and answer the `PolicyARN` the alarm names as an
/// action.
async fn given_policy(emulator: &Emulator, target: &Value, scaled: &Scaled, case: &str) -> String {
    let mut request = target.clone();
    request["PolicyName"] = json!(scaled.policy);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // "The amount of time, in seconds, to wait for a previous scaling activity to take
        // effect": each row drives one movement per target, so nothing waits on another.
        "Cooldown": 0,
        // "If the metric value is above the breach threshold, the lower bound is inclusive"
        // (`StepAdjustment$MetricIntervalLowerBound`): the breach is above the threshold, so the
        // step is the interval that opens at it whichever direction the adjustment moves capacity.
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0,
            "ScalingAdjustment": scaled.adjustment,
        }],
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200 for {}, got {status} {body:?}",
        scaled.policy
    );
    body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string()
}

/// Create the alarm whose `AlarmActions` name every policy of the row with its action switch OFF,
/// the way the row states — in the create, or by `DisableAlarmActions` afterwards — and answer its
/// name.
async fn given_muted_alarm(emulator: &Emulator, row: &Row, actions: &[String]) -> String {
    let case = row.case;
    let alarm_name = format!("{}-alarm", case.replace(' ', "-"));
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": &alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Statistic": "Maximum",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanOrEqualToThreshold",
                // "ignore - the current alarm state is maintained": the state this suite watches
                // for is one a graded datapoint decided rather than one an empty window stood in
                // for.
                "TreatMissingData": "ignore",
                "ActionsEnabled": !row.muted_at_creation,
                "AlarmActions": actions,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
    if !row.muted_at_creation {
        let (status, body) = emulator
            .call_cloudwatch("DisableAlarmActions", json!({"AlarmNames": [&alarm_name]}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DisableAlarmActions to answer 200, got {status} {body:?}"
        );
    }
    alarm_name
}

/// Publish the breaching datapoint the rows' alarms grade.
async fn breach(emulator: &Emulator, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Value": BREACHING_VALUE,
                    "Timestamp": graded_window_stamp(),
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// A time stamp inside the newest period an evaluation GRADES: the middle of the newest window
/// that has already closed.
///
/// An evaluation grades the periods that have CLOSED, so a datapoint meant to be graded at the
/// next evaluation is stamped here rather than inside the period still being published into —
/// which is what keeps these rows about the ACTION SWITCH rather than about where in a period they
/// happen to run.
fn graded_window_stamp() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    let period = f64::from(ALARM_PERIOD_SECS);
    (now / period).floor() * period - period / 2.0
}

/// The alarm as `DescribeAlarms` reports it.
async fn reported_alarm(emulator: &Emulator, alarm_name: &str, case: &str) -> Value {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    body["MetricAlarms"][0].clone()
}

/// Re-read the alarm until it reports `wanted`, and answer what it last reported.
async fn awaited_alarm_state(
    emulator: &Emulator,
    alarm_name: &str,
    wanted: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let reported = reported_alarm(emulator, alarm_name, case).await["StateValue"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if reported == wanted || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The `Action` items the alarm's history holds: the account of the executions it has made.
async fn action_history(emulator: &Emulator, alarm_name: &str, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call_cloudwatch(
            "DescribeAlarmHistory",
            json!({"AlarmName": alarm_name, "HistoryItemType": ACTION_ITEM}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarmHistory to answer 200, got {status} {body:?}"
    );
    body["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Poll until the alarm's history holds at least `wanted` `Action` items, and answer what it last
/// held — a wait on that CONDITION, bounded so a failure is a failure rather than a hang.
async fn awaited_action_history(
    emulator: &Emulator,
    alarm_name: &str,
    wanted: usize,
    case: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let recorded = action_history(emulator, alarm_name, case).await;
        if recorded.len() >= wanted || Instant::now() >= deadline {
            return recorded;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The `HistorySummary` of one history item.
fn summary(item: &Value) -> String {
    item["HistorySummary"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The capacity the service that OWNS the scaled resource reports for it.
async fn held_capacity(emulator: &Emulator, scaled: &Scaled) -> i64 {
    let resource_id = resource_id_for(scaled.dimension);
    match scaled.reads_capacity {
        Some(reads) => emulator.provisioned_capacity(&resource_id, reads).await,
        None => {
            let (cluster, service) = resource_id
                .strip_prefix("service/")
                .and_then(|rest| rest.split_once('/'))
                .unwrap_or_else(|| {
                    panic!("expected an ECS resource id for {}", scaled.dimension)
                });
            emulator.ecs_desired_count(cluster, service).await
        }
    }
}

/// Poll until the owning service holds the capacity the step resolves to, answering what it last
/// reported.
async fn awaited_capacity(emulator: &Emulator, scaled: &Scaled) -> i64 {
    let deadline = Instant::now() + POLL_FOR;
    let mut last = held_capacity(emulator, scaled).await;
    while last != scaled.delivered && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        last = held_capacity(emulator, scaled).await;
    }
    last
}

/// Poll until the movement of `target` has settled in its terminal status, and answer the whole
/// log.
async fn awaited_settled(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, case).await;
        let settled = listed
            .first()
            .is_some_and(|activity| activity["StatusCode"] == json!(SUCCESSFUL));
        if settled {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the movement to reach {SUCCESSFUL}, the log holds {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The scaling activities of `target`, the ones that were not scaled included.
async fn activities(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let mut request = target.clone();
    request["IncludeNotScaledActivities"] = json!(true);
    let (status, body) = emulator.call("DescribeScalingActivities", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}
