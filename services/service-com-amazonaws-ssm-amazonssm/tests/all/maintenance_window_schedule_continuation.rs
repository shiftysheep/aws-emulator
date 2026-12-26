// SPDX-License-Identifier: CC0-1.0

//! When a report of a maintenance window's upcoming executions hands back a continuation token.
//!
//! RULE under test: `DescribeMaintenanceWindowSchedule` is `@paginated` with
//! `inputToken=NextToken, outputToken=NextToken, items=ScheduledWindowExecutions,
//! pageSize=MaxResults` (`smithy_query(query="operation",
//! operation="DescribeMaintenanceWindowSchedule")`), and the series it pages over is PROJECTED
//! FORWARD from the clock rather than selected out of a stored list — "information about
//! upcoming executions of a maintenance window". So a page is the LAST one only where the report
//! walked every series it was asked about to its end: a window whose schedule names one more
//! instant inside the range the request bounds has a page after this one, and a request whose
//! narrowing selected no window at all has proven nothing about any series, so its page carries
//! the token the next page resumes at like any other — and a page RESUMED at such a token that
//! then finds nothing has looked and found the projection empty, which ends the walk. The token
//! a page hands back resumes the walk where that page stopped, so no execution is reported twice
//! and none is skipped.
//!
//! RECORDED BEHAVIOUR this is read from (corpus `simparity-wire-aws-v1`, fixture
//! `ssm-maintenance-window-schedule-window-id-and-targets-length` step `task#4`): a served report
//! whose page of `ScheduledWindowExecutions` the narrowing left empty still carries a `NextToken`
//! beside it.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service router. Nothing reaches into
//! the state struct, so a token that is not computed from the persisted windows cannot pass.
//!
//! The rows differ along what the rule generalises over: whether the schedule runs on at all (a
//! recurring expression, a one-time instant), whether the window's own activation bounds it, how
//! the request narrows what is asked about (one window, every window, targets no window is
//! registered with), and whether the page the request asked for is filled.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call_in_region, error_code, router, REGION};

/// A node id of the form the modelled `InstanceId` pattern admits, named by the targets below.
const A_NODE: &str = "i-0123456789abcdef0";

/// `CreateMaintenanceWindow`, asserting it succeeded and answering the `WindowId` it minted.
async fn create_window(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call_in_region(router, REGION, "CreateMaintenanceWindow", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateMaintenanceWindow {body} must succeed, got {status} {response}"
    );
    response["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create reports a WindowId, got {response}"))
        .to_string()
}

/// The page `body` is served: the executions it reports and the token it hands back.
async fn page(
    router: &MultiServiceRouter,
    case: &str,
    body: &Value,
) -> (Vec<Value>, Option<String>) {
    let (status, response) =
        call_in_region(router, REGION, "DescribeMaintenanceWindowSchedule", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the report of {body} must be served, got {status} {response}"
    );
    let served = response["ScheduledWindowExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let token = response["NextToken"]
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    (served, token)
}

/// RULE: a page carries a continuation token unless every series asked about was walked to its
/// end.
#[tokio::test]
async fn a_page_carries_a_token_unless_every_series_was_walked_out() {
    // (case, the create, the request, whether the request asks about the window this row
    // created by its own id, how many executions the page reports, whether it carries a token)
    let rows: Vec<(&str, Value, Value, bool, usize, bool)> = vec![
        (
            "a recurring window, the page smaller than its series",
            json!({
                "Name": "token-weekly",
                "Schedule": "cron(0 8 ? * MON *)",
                "Duration": 2,
                "Cutoff": 1,
                "AllowUnassociatedTargets": false,
            }),
            json!({ "MaxResults": 2 }),
            false,
            2,
            true,
        ),
        (
            "the same window asked about by its own id",
            json!({
                "Name": "token-weekly-by-id",
                "Schedule": "cron(0 8 ? * MON *)",
                "Duration": 2,
                "Cutoff": 1,
                "AllowUnassociatedTargets": false,
            }),
            json!({ "MaxResults": 3 }),
            true,
            3,
            true,
        ),
        (
            "a one-time window, whose series ends with the one instant it names",
            json!({
                "Name": "token-once",
                "Schedule": "at(2035-06-01T12:00:00)",
                "Duration": 1,
                "Cutoff": 0,
                "AllowUnassociatedTargets": false,
            }),
            json!({ "MaxResults": 5 }),
            false,
            1,
            false,
        ),
        (
            "a window that becomes inactive before its schedule runs out",
            json!({
                "Name": "token-bounded",
                "Schedule": "cron(0 8 ? * MON *)",
                "StartDate": "2035-01-01T00:00:00Z",
                "EndDate": "2035-01-10T00:00:00Z",
                "Duration": 2,
                "Cutoff": 1,
                "AllowUnassociatedTargets": false,
            }),
            json!({ "MaxResults": 5 }),
            false,
            2,
            false,
        ),
        (
            "targets no window is registered with: the narrowing selected none",
            json!({
                "Name": "token-untargeted",
                "Schedule": "cron(0 8 ? * MON *)",
                "Duration": 2,
                "Cutoff": 1,
                "AllowUnassociatedTargets": false,
            }),
            json!({
                "MaxResults": 5,
                "Targets": [{ "Key": "InstanceIds", "Values": [A_NODE] }],
            }),
            false,
            0,
            true,
        ),
        (
            "a bound admitting no instant of the window's series",
            json!({
                "Name": "token-filtered-out",
                "Schedule": "cron(0 8 ? * MON *)",
                "StartDate": "2035-01-01T00:00:00Z",
                "EndDate": "2035-01-10T00:00:00Z",
                "Duration": 2,
                "Cutoff": 1,
                "AllowUnassociatedTargets": false,
            }),
            json!({
                "MaxResults": 5,
                "Filters": [{ "Key": "Before", "Values": ["2030-01-01T00:00:00Z"] }],
            }),
            false,
            0,
            false,
        ),
    ];

    for (case, create, mut request, asks_by_window_id, served_count, carries_a_token) in rows {
        let router = router();
        let window_id = create_window(&router, case, &create).await;
        // A row that asks about one window by its id names the window this very create minted,
        // so the request is completed here rather than carrying an id written by hand.
        if asks_by_window_id {
            request["WindowId"] = Value::String(window_id);
        }

        let (served, token) = page(&router, case, &request).await;
        assert_eq!(
            served.len(),
            served_count,
            "case {case:?}: expected {served_count} execution(s), got {served:?}"
        );
        assert_eq!(
            token.is_some(),
            carries_a_token,
            "case {case:?}: expected a token present={carries_a_token}, got {token:?}"
        );

        // A token this report handed out is one it takes back: the page it resumes is served, it
        // reports no execution this page already did, and a resumed page that finds nothing has
        // looked and found the projection empty, so the walk ends there.
        if let Some(token) = token {
            request["NextToken"] = Value::String(token.clone());
            let (resumed, resumed_token) = page(&router, case, &request).await;
            let already: Vec<&Value> = resumed
                .iter()
                .filter(|execution| served.contains(execution))
                .collect();
            assert!(
                already.is_empty(),
                "case {case:?}: the page resumed at {token} repeats {already:?}"
            );
            if resumed.is_empty() {
                assert_eq!(
                    resumed_token, None,
                    "case {case:?}: a resumed page that finds nothing ends the walk, got \
                     {resumed_token:?}"
                );
            }
        }
    }
}

/// RULE, continued: a walk driven by the tokens reports each execution of a merged series once
/// and in schedule order, and the tokens a report hands out are the only ones it takes.
#[tokio::test]
async fn a_walk_driven_by_the_tokens_reports_each_execution_once() {
    let case = "two windows, walked one execution at a time";
    let router = router();
    create_window(
        &router,
        case,
        &json!({
            "Name": "walked-weekly",
            "Schedule": "cron(0 8 ? * MON *)",
            "StartDate": "2035-01-01T00:00:00Z",
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": false,
        }),
    )
    .await;
    create_window(
        &router,
        case,
        &json!({
            "Name": "walked-once",
            "Schedule": "at(2035-01-05T06:00:00)",
            "Duration": 1,
            "Cutoff": 0,
            "AllowUnassociatedTargets": false,
        }),
    )
    .await;

    let (whole, _) = page(&router, case, &json!({ "MaxResults": 5 })).await;
    assert_eq!(
        whole.len(),
        5,
        "case {case:?}: expected the page asked for to be filled, got {whole:?}"
    );

    let mut walked: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    while walked.len() < whole.len() {
        let mut body = json!({ "MaxResults": 1 });
        if let Some(next) = &token {
            body["NextToken"] = Value::String(next.clone());
        }
        let (served, next) = page(&router, case, &body).await;
        assert!(
            served.len() <= 1,
            "case {case:?}: a page holds at most MaxResults executions, got {served:?}"
        );
        walked.extend(served);
        token = next;
        assert!(
            token.is_some(),
            "case {case:?}: a schedule that runs on has a page past every one served"
        );
    }
    walked.truncate(whole.len());
    assert_eq!(
        walked, whole,
        "case {case:?}: expected the walk to report each execution once, in schedule order"
    );

    // A token no page of this report handed out names no position in the series.
    for (why, bad) in [
        ("a token this service did not mint", "not-a-token"),
        ("a position that is no instant", "later/mw-00000000000000000"),
        ("a position that names no window", "1234567890/not-a-window"),
    ] {
        let (status, response) = call_in_region(
            &router,
            REGION,
            "DescribeMaintenanceWindowSchedule",
            &json!({ "NextToken": bad }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {why:?}: expected a refusal, got {status} {response}"
        );
    }
}
