// SPDX-License-Identifier: CC0-1.0

//! What a read of one plan execution reports for its STEP STATES, driven over the wire.
//!
//! THE RULE UNDER TEST: `GetPlanExecution` reports EVERY step state of the execution it
//! addresses, in workflow order, on every call — the `maxResults` the request asks for does
//! not trim the list, no `nextToken` is handed out, and a `nextToken` the request carries is
//! ignored rather than refused, so a read of an execution always describes the whole run.
//! The `@paginated` trait the model carries for the operation is inert for its step states
//! (`state::UNPAGED_OPERATIONS`), which is why neither member has an effect here.
//!
//! The rows span what the rule generalises over: how many steps the execution's workflow has
//! (one, two, three, more than a small page), the page size the request asks for (none, one,
//! fewer than the steps, exactly the steps, the greatest the member's `@range` allows) and
//! whether the request carries a page marker at all.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the router
//! serves on a socket, so what these tests observe is what an SDK observes: `awsJson1_0`,
//! `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step, plan_with_steps, poll_until_state, start_execution, Emulator,
};

/// The Region every execution here targets.
const TARGET_REGION: &str = "us-west-2";

/// The greatest page a `maxResults` member of this service allows (`@range(1..100)`), and
/// the value the member defaults to.
const MAX_PAGE_SIZE: i64 = 100;

/// A `nextToken` no page of this service ever handed out.
const UNISSUED_TOKEN: &str = "page-marker-this-execution-never-issued";

/// The names of the steps a workflow of `count` manual-approval gates carries, in the order
/// the workflow runs them.
fn step_names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("Approve{index}")).collect()
}

/// The `name` of every step state an execution read reports, in the order it reports them.
fn reported_steps(execution: &Value) -> Vec<String> {
    execution["stepStates"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| step["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Read one execution with `extra` members added to the request.
async fn read_with(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
    extra: &[(&str, Value)],
) -> Value {
    let mut request = json!({"planArn": plan_arn, "executionId": execution_id});
    for (member, value) in extra {
        request[*member] = value.clone();
    }
    let (status, got) = emulator.call("GetPlanExecution", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPlanExecution expected 200, got {status} with {got}"
    );
    got
}

/// RULE: an execution read reports every one of its step states whatever `maxResults` asks
/// for, and hands out no `nextToken`.
#[tokio::test]
async fn an_execution_read_reports_every_step_state_without_a_token() {
    let emulator = Emulator::new();
    for count in [1_usize, 2, 3, 5] {
        let names = step_names(count);
        let fixture = format!("an execution of {count} steps");
        let steps = names.iter().map(|name| approval_step(name)).collect();
        let plan_arn = plan_with_steps(
            &emulator,
            &fixture,
            &format!("StepStates{count}"),
            steps,
        )
        .await;
        let execution_id = start_execution(&emulator, &fixture, &plan_arn, TARGET_REGION).await;
        // The first gate is reached, so the execution is a run in progress rather than one
        // that has not started: its later steps are the ones a trimmed read would hide.
        poll_until_state(
            &emulator,
            &fixture,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;

        // Every page size the member's range allows, beside no page size at all: each
        // reports the same whole workflow.
        let sizes: Vec<Option<i64>> = vec![
            None,
            Some(1),
            Some(2),
            Some(i64::try_from(count).unwrap_or(1)),
            Some(MAX_PAGE_SIZE),
        ];
        for size in sizes {
            let case = format!("{fixture} read with maxResults {size:?}");
            let extra: Vec<(&str, Value)> = size
                .map(|size| vec![("maxResults", json!(size))])
                .unwrap_or_default();
            let execution = read_with(&emulator, &case, &plan_arn, &execution_id, &extra).await;
            let reported = reported_steps(&execution);
            assert_eq!(
                reported, names,
                "case {case:?}: expected every step in workflow order, got {}",
                execution["stepStates"]
            );
            assert!(
                execution["nextToken"].is_null(),
                "case {case:?}: expected no nextToken, got {}",
                execution["nextToken"]
            );
        }
    }
}

/// RULE, the other side of it: because no page of step states is served, a `nextToken` the
/// service never issued names no page to resume from and is IGNORED — the read answers the
/// same body as the one with no token, rather than refusing the call.
#[tokio::test]
async fn an_unissued_next_token_is_ignored_by_an_execution_read() {
    let emulator = Emulator::new();
    let case = "a three-step execution read with a token nothing issued";
    let names = step_names(3);
    let steps = names.iter().map(|name| approval_step(name)).collect();
    let plan_arn = plan_with_steps(&emulator, case, "StepStatesToken", steps).await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;

    let plain = read_with(&emulator, case, &plan_arn, &execution_id, &[]).await;
    // The markers span what a carried token can be: a word, a value of another maker's
    // shape, a position a paging reader would parse, and one past the end of any list.
    for marker in [
        UNISSUED_TOKEN,
        "eyJvZmZzZXQiOjF9",
        "1",
        "99999",
    ] {
        let case = format!("{case}, the marker {marker:?}");
        let carried = read_with(
            &emulator,
            &case,
            &plan_arn,
            &execution_id,
            &[("nextToken", json!(marker))],
        )
        .await;
        for member in [
            "executionId",
            "planArn",
            "executionState",
            "executionAction",
            "stepStates",
        ] {
            assert_eq!(
                carried[member], plain[member],
                "case {case:?}: expected {member} to read as the token-less read does ({}), \
                 got {}",
                plain[member], carried[member]
            );
        }
        assert!(
            carried["nextToken"].is_null(),
            "case {case:?}: expected no nextToken, got {}",
            carried["nextToken"]
        );
        // And the same with a page size beside it: neither member pages this read.
        let both = read_with(
            &emulator,
            &case,
            &plan_arn,
            &execution_id,
            &[("nextToken", json!(marker)), ("maxResults", json!(1))],
        )
        .await;
        assert_eq!(
            reported_steps(&both),
            names,
            "case {case:?}: expected every step beside a page size of one, got {}",
            both["stepStates"]
        );
    }
}
