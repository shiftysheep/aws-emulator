// SPDX-License-Identifier: CC0-1.0

//! What a walk of an execution's own lists serves when the store CHANGES between two of
//! its pages.
//!
//! The rule under test, for the two listings this service pages from a live execution
//! record rather than from the plan store: a pagination token names the ENTRY the next
//! page resumes after, so an entry the record gains or loses between two pages of a walk
//! changes neither which of the surviving entries the walk still has to serve nor how many
//! times it serves one.
//!
//! The two listings grow and shrink at opposite ends, which is why both are driven here:
//!
//! * `ListPlanExecutions` reports a plan's history NEWEST first, so a started execution
//!   joins at the head of it, ahead of everything a walk has already served.
//! * `ListPlanExecutionEvents` reports one execution's timeline oldest first and the
//!   timeline is bounded, so it grows at the tail and drops its head
//!   (`state::MAX_EVENTS_PER_EXECUTION`) — which can take with it the very entry a walk's
//!   token names.
//!
//! Each case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket; the store is reached directly only to apply what the clock
//! already owes and to drive the timeline to its ceiling, neither of which an operation of
//! this service exposes.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::plan_lifecycle::{call, create_unrunnable_plan, router_with_engine};

/// The Region pair the plans in this suite cover.
const REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];

/// Apply the transitions the clock owes at an instant past the span it owes them in, so a
/// case that needs a FINISHED execution does not wait for the test machine.
fn settle_past_the_clock(engine: &Arc<engine::InMemoryEngine>) {
    let ahead = state::EXECUTION_START_SPAN + Duration::from_secs(1);
    state::service_state(&**engine)
        .expect("the shared engine holds this service's store")
        .lock()
        .settle(SystemTime::now() + ahead);
}

/// Start one execution of `plan_arn` and answer its `executionId`, with the clock already
/// run past the span that ends it: its first step drives another service's resources, so
/// the execution fails and the plan is free for the next one.
async fn start_and_finish(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    plan_arn: &str,
) -> String {
    let (status, started) = call(
        router,
        "StartPlanExecution",
        &json!({
            "planArn": plan_arn,
            "targetRegion": "us-west-2",
            "action": "activate",
            "comment": case,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartPlanExecution expected 200, got {status} with {started}"
    );
    settle_past_the_clock(engine);
    started["executionId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Call one operation and answer the page it served, asserting it answered at all.
async fn page_of(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} expected 200, got {status} with {body}"
    );
    body
}

/// The value of `member` on each entry of a page, in the order the page carried them.
fn reported(page: &Value, member: &str) -> Vec<String> {
    page["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item[member].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: a walk of a plan's execution history resumes after the EXECUTION its token names,
/// so an execution started between two pages — which joins at the head of a history
/// reported newest first — neither hides an older execution from the walk nor makes the
/// walk serve one twice.
#[tokio::test]
async fn an_execution_walk_resumes_after_the_execution_its_token_names() {
    let (router, engine) = router_with_engine();
    let plan_arn = create_unrunnable_plan(&router, "history-walk", REGIONS).await;
    // Oldest first, as the plan records them; the listing reports them the other way.
    let mut history: Vec<String> = Vec::new();
    for round in ["the first execution", "the second execution"] {
        history.push(start_and_finish(&router, &engine, round, &plan_arn).await);
    }

    let case = "a history of two with a third started mid-walk";
    let first = page_of(
        &router,
        case,
        "ListPlanExecutions",
        &json!({"planArn": plan_arn, "maxResults": 1}),
    )
    .await;
    let served = reported(&first, "executionId");
    assert_eq!(
        served,
        vec![history[1].clone()],
        "case {case:?}: expected the newest execution first, got {served:?}"
    );
    let token = first["nextToken"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case {case:?}: expected a token on a partial page, got {first}"));

    // The history gains an execution at its head while the walk stands on its first page.
    let started_mid_walk = start_and_finish(&router, &engine, "the third execution", &plan_arn).await;

    // What the walk still owes: the executions the listing reports AFTER the one the token
    // named, which is every execution started before it — not the one just started, which
    // the listing reports ahead of the page the walk already served.
    let second = page_of(
        &router,
        case,
        "ListPlanExecutions",
        &json!({"planArn": plan_arn, "maxResults": 1, "nextToken": token}),
    )
    .await;
    let resumed = reported(&second, "executionId");
    assert_eq!(
        resumed,
        vec![history[0].clone()],
        "case {case:?}: expected the execution started before the one the token named, got \
         {resumed:?}"
    );
    assert!(
        !resumed.contains(&started_mid_walk) && !resumed.contains(&history[1]),
        "case {case:?}: expected neither the execution started mid-walk {started_mid_walk:?} \
         nor the one already served {:?}, got {resumed:?}",
        history[1]
    );
    assert!(
        second["nextToken"].is_null(),
        "case {case:?}: expected the walk to end on the oldest execution, got {second}"
    );
}

/// RULE: a walk of an execution's event timeline resumes after the EVENT its token names,
/// so a timeline that drops its head at its ceiling between two pages — the event the
/// token names included — still serves every event it holds, each exactly once.
#[tokio::test]
async fn an_event_walk_resumes_after_the_event_its_token_names() {
    let (router, engine) = router_with_engine();
    let plan_arn = create_unrunnable_plan(&router, "timeline-walk", REGIONS).await;
    let execution_id = start_and_finish(&router, &engine, "the execution", &plan_arn).await;

    let case = "a timeline driven past its ceiling mid-walk";
    let first = page_of(
        &router,
        case,
        "ListPlanExecutionEvents",
        &json!({"planArn": plan_arn, "executionId": execution_id, "maxResults": 1}),
    )
    .await;
    let served = reported(&first, "eventId");
    assert_eq!(
        served.len(),
        1,
        "case {case:?}: expected a one-event page, got {first}"
    );
    let token = first["nextToken"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case {case:?}: expected a token on a partial page, got {first}"));

    // The timeline is driven to its ceiling, which drops its head — the event the token
    // names with it.
    let key = (plan_arn.clone(), execution_id.clone());
    {
        let store = state::service_state(&*engine).expect("the engine holds this service's store");
        let mut store = store.lock();
        for round in 0..state::MAX_EVENTS_PER_EXECUTION {
            store.push_detailed_event(
                &key,
                state::EVENT_STEP_STARTED,
                Some("scale-up".to_string()),
                Some(format!("event {round}")),
                None,
                DateTime::from_secs(1_700_000_000),
            );
        }
    }

    // What the timeline holds NOW, read from the record itself rather than through the
    // paging under test.
    let stored: Vec<String> = {
        let store = state::service_state(&*engine).expect("the engine holds this service's store");
        let store = store.lock();
        store
            .executions
            .get(&key)
            .expect("the started execution is stored")
            .events
            .iter()
            .map(|event| event.event_id.clone())
            .collect()
    };
    assert!(
        !stored.contains(&served[0]),
        "case {case:?}: the ceiling was expected to drop the event the token names, the \
         timeline still holds {:?}",
        served[0]
    );

    // The rest of the walk: every event the timeline holds is newer than the one the token
    // named, so the walk serves all of them, in order and once each.
    let mut walked: Vec<String> = Vec::new();
    let mut token = Some(token);
    while let Some(resume) = token.clone() {
        let page = page_of(
            &router,
            case,
            "ListPlanExecutionEvents",
            &json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "maxResults": 100,
                "nextToken": resume,
            }),
        )
        .await;
        walked.extend(reported(&page, "eventId"));
        token = page["nextToken"].as_str().map(str::to_string);
        assert!(
            walked.len() <= stored.len(),
            "case {case:?}: the walk served more events than the timeline holds, got \
             {} of {}",
            walked.len(),
            stored.len()
        );
    }
    assert_eq!(
        walked, stored,
        "case {case:?}: expected the walk to serve every event the timeline holds, in order"
    );
}
