// SPDX-License-Identifier: CC0-1.0

//! WHICH members a task poll's answer puts on the wire when it hands nothing over, read
//! off the raw answer of both task polls — a module of THIS suite rather than a second
//! suite beside it, so it drives the service through the same router and the same seeding
//! helpers.
//!
//! The rule every case here asserts: an answer that hands no task over carries no member
//! OF a task. The empty result of a long poll serializes only the members a task-less
//! answer has a value for — the event ids, each at its modelled default of `0` — and leaves
//! every member that says WHICH task this is absent, `taskToken` and the history page
//! included, rather than filling them with a zero-length string or an empty list. That is
//! what lets a decider or a worker tell an idle poll from a handed-out task by the
//! PRESENCE of `taskToken`, and it keeps the answer inside the members' own constraints:
//! `taskToken` is `@length(min: 1)`
//! (`smithy_query(query="shape",shape="DecisionTask",model_path="services/service-com-amazonaws-swf-simpleworkflowservice/smithy-model/com-amazonaws-swf-simpleworkflowservice.json")`).
//!
//! The rows vary what the rule generalises over: why the polled list holds nothing (never
//! used, in a domain the store never held, drained by a hand-over the decider completed),
//! the shape and size of the names the poll carries, and which of the two polls is made —
//! against the contrast of the same lists once a task IS waiting in them.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::{event_id_member, handed_out_token, poll, seed, start, DEFAULT_LIST};
use crate::workflow_execution_lifecycle::{merge, string_at, Emulator};

/// The members a `DecisionTask` answer that hands over NO task carries, and nothing else:
/// the two `EventId` members, each reported at the `0` the model defaults them to.
const IDLE_DECISION_MEMBERS: &[&str] = &["previousStartedEventId", "startedEventId"];

/// The members an `ActivityTask` answer that hands over NO task carries, and nothing else:
/// its one `EventId` member, reported at the `0` the model defaults it to. An
/// `ActivityTask` has no second event id, so an idle activity answer carries one member
/// where an idle decision answer carries two.
const IDLE_ACTIVITY_MEMBERS: &[&str] = &["startedEventId"];

/// The activity type the contrast case schedules a task of, registered with every default
/// a `ScheduleActivityTask` decision would otherwise have to override.
const ACTIVITY_TYPE: (&str, &str) = ("idle-contrast-activity", "1.0");

/// The members one answer actually carries, as the wire spells them.
fn members(case: &str, body: &Value) -> BTreeSet<String> {
    body.as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object answer, got {body:?}"))
        .keys()
        .cloned()
        .collect()
}

/// The same set, built from a list of member names.
fn expected(members: &[&str]) -> BTreeSet<String> {
    members.iter().map(|member| (*member).to_string()).collect()
}

/// One `PollForActivityTask` call, requiring a 200.
async fn poll_activity(emulator: &Emulator, case: &str, domain: &str, task_list: &str) -> Value {
    emulator
        .ok(
            case,
            "PollForActivityTask",
            &json!({ "domain": domain, "taskList": { "name": task_list } }),
        )
        .await
}

/// One idle-poll row: the names the two polls carry, and why those lists hold nothing.
struct IdleRow {
    case: &'static str,
    domain: String,
    decision_list: String,
    activity_list: String,
    /// Whether a run is started on `decision_list` and its one decision task handed over
    /// and completed before the row polls, which DRAINS the list rather than leaving it
    /// unused.
    drain_first: bool,
}

fn idle_rows(registered: &str) -> Vec<IdleRow> {
    // `Name` (the target of `taskList.name`) is `len 1..256` and `DomainName` is
    // `len 1..256` (`smithy_query(query="shape",shape="TaskList")` and
    // `shape="DomainName"`), so 256 characters is the longest name either may carry.
    let longest = "l".repeat(256);
    vec![
        IdleRow {
            case: "a registered domain whose lists were never used",
            domain: registered.to_string(),
            decision_list: "deciders-never-used".to_string(),
            activity_list: "activities-never-used".to_string(),
            drain_first: false,
        },
        IdleRow {
            case: "a domain name the store never held",
            domain: "never-registered".to_string(),
            decision_list: DEFAULT_LIST.to_string(),
            activity_list: "activities".to_string(),
            drain_first: false,
        },
        IdleRow {
            case: "lists named at the longest the model admits",
            domain: registered.to_string(),
            decision_list: longest.clone(),
            activity_list: longest,
            drain_first: false,
        },
        IdleRow {
            case: "a list drained by a hand-over the decider completed",
            domain: registered.to_string(),
            decision_list: "deciders-drained".to_string(),
            activity_list: "activities-drained".to_string(),
            drain_first: true,
        },
        IdleRow {
            case: "lists named outside ASCII",
            domain: registered.to_string(),
            decision_list: "déciders-idle".to_string(),
            activity_list: "activités-idle".to_string(),
            drain_first: false,
        },
    ]
}

#[tokio::test(start_paused = true)]
async fn an_idle_answer_carries_only_the_members_a_taskless_answer_has_a_value_for() {
    // Every row runs on a PAUSED clock: the documented hold is 60 seconds, so virtual time
    // carries the wait while nothing sleeps.
    let emulator = Emulator::new();
    let registered = "idle-answer-members";
    seed(&emulator, registered).await;

    for (index, row) in idle_rows(registered).iter().enumerate() {
        if row.drain_first {
            let workflow_id = format!("drained-{index}");
            start(
                &emulator,
                &row.domain,
                &workflow_id,
                Some(&row.decision_list),
                None,
                None,
            )
            .await;
            let handed = poll(&emulator, row.case, &row.domain, &row.decision_list, json!({})).await;
            let token = handed_out_token(row.case, &handed);
            emulator
                .ok(
                    row.case,
                    "RespondDecisionTaskCompleted",
                    &json!({ "taskToken": token, "decisions": [] }),
                )
                .await;
        }

        let decision = poll(&emulator, row.case, &row.domain, &row.decision_list, json!({})).await;
        assert_eq!(
            members(row.case, &decision),
            expected(IDLE_DECISION_MEMBERS),
            "case {:?}: an idle decision poll carries only {IDLE_DECISION_MEMBERS:?}, got \
             {decision:?}",
            row.case
        );
        assert_eq!(
            (
                event_id_member(&decision, "startedEventId"),
                event_id_member(&decision, "previousStartedEventId"),
            ),
            (0, 0),
            "case {:?}: an idle decision poll reports no event ids, got {decision:?}",
            row.case
        );

        let activity = poll_activity(&emulator, row.case, &row.domain, &row.activity_list).await;
        assert_eq!(
            members(row.case, &activity),
            expected(IDLE_ACTIVITY_MEMBERS),
            "case {:?}: an idle activity poll carries only {IDLE_ACTIVITY_MEMBERS:?}, got \
             {activity:?}",
            row.case
        );
        assert_eq!(
            event_id_member(&activity, "startedEventId"),
            0,
            "case {:?}: an idle activity poll reports no started event, got {activity:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_handed_over_task_carries_the_members_an_idle_answer_leaves_out() {
    // The other side of the same rule: the members an idle answer leaves out are absent
    // because no task was handed over, not because the answer never carries them — so a
    // poll of the SAME lists once work is waiting reports each of them.
    let emulator = Emulator::new();
    let domain = "handed-over-members";
    let case = "a decision task and the activity task it schedules";
    seed(&emulator, domain).await;
    emulator
        .ok(
            case,
            "RegisterActivityType",
            &json!({
                "domain": domain,
                "name": ACTIVITY_TYPE.0,
                "version": ACTIVITY_TYPE.1,
                "defaultTaskList": { "name": "handed-over-activities" },
                "defaultTaskScheduleToStartTimeout": "60",
                "defaultTaskScheduleToCloseTimeout": "600",
                "defaultTaskStartToCloseTimeout": "300",
            }),
        )
        .await;
    start(&emulator, domain, "handed-over", None, None, None).await;

    let decision = poll(&emulator, case, domain, DEFAULT_LIST, json!({})).await;
    let token = handed_out_token(case, &decision);
    let carried = members(case, &decision);
    for member in ["taskToken", "events", "workflowExecution", "workflowType"] {
        assert!(
            carried.contains(member),
            "case {case:?}: a handed-over decision task reports {member}, got {decision:?}"
        );
    }
    assert!(
        decision
            .pointer("/events")
            .and_then(Value::as_array)
            .is_some_and(|events| !events.is_empty()),
        "case {case:?}: a handed-over decision task carries the run's history, got \
         {decision:?}"
    );

    let mut body = json!({ "taskToken": token });
    merge(
        &mut body,
        json!({
            "decisions": [{
                "decisionType": "ScheduleActivityTask",
                "scheduleActivityTaskDecisionAttributes": {
                    "activityType": { "name": ACTIVITY_TYPE.0, "version": ACTIVITY_TYPE.1 },
                    "activityId": "handed-over-activity",
                },
            }],
        }),
    );
    emulator
        .ok(case, "RespondDecisionTaskCompleted", &body)
        .await;

    let activity = poll_activity(&emulator, case, domain, "handed-over-activities").await;
    let carried = members(case, &activity);
    for member in ["taskToken", "activityId", "activityType", "workflowExecution"] {
        assert!(
            carried.contains(member),
            "case {case:?}: a handed-over activity task reports {member}, got {activity:?}"
        );
    }
    assert_eq!(
        string_at(&activity, "/activityId"),
        "handed-over-activity",
        "case {case:?}: the answer names the task the decision scheduled, got {activity:?}"
    );
    assert!(
        !string_at(&activity, "/taskToken").is_empty(),
        "case {case:?}: a handed-over activity task carries its own handle, got {activity:?}"
    );
}
