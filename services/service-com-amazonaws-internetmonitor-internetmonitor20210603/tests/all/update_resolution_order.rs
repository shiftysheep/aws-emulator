// SPDX-License-Identifier: CC0-1.0

//! WHEN the monitor an `UpdateMonitor` ADDRESSES is resolved, relative to the values its
//! body carries — end to end over the wire, through the same `MultiServiceRouter` the
//! emulator binary mounts.
//!
//! RULE: the resource a request is addressed to is resolved BEFORE the value of any body
//! member is judged. `UpdateMonitor` addresses its monitor by the `MonitorName` its URI
//! carries (`PATCH /v20210603/Monitors/{MonitorName}`, whose only not-found error is
//! `ResourceNotFoundException`, HTTP 404 —
//! `smithy_query(query="operation",operation="UpdateMonitor")`), so a request naming a
//! monitor this account holds no record of is answered as that ABSENCE whatever its body
//! asks for; the body's own values are judged only once that monitor has been resolved,
//! and are then answered with the operation's modelled `ValidationException` (HTTP 400).
//!
//! The two refusals are what a client branches on: one means "create the monitor first",
//! the other "this value is out of range". Answering the second for a monitor that does
//! not exist also leaks which values a monitor nobody holds would have accepted.
//!
//! The rows span what the rule generalises over: WHICH member of the health-event
//! configuration carries the offending value (both thresholds the configuration itself
//! carries and both members of each of the two local configurations under it — the share
//! of traffic a local event needs among them), whether the update also asks for a `Status`
//! this operation does not accept, and whether the monitor exists at all. The same body is
//! then sent to a monitor that DOES exist, which is what shows the refusal is still made
//! once the resource is there — so the rule is an ORDER and not a dropped check.

use serde_json::{json, Value};
use service_com_amazonaws_internetmonitor_internetmonitor20210603::state::{
    monitor_not_found_message, percentage_out_of_range_message, PERCENTAGE_MAX,
    PERCENTAGE_MAX_EXCLUDED, PERCENTAGE_MAX_INCLUDED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::monitor_lifecycle::{call, create_monitor, emulator, error_code, error_message, label};

/// The `Status` value `UpdateMonitor` does not accept: a monitor is retired through
/// `DeleteMonitor`, so the update's own refusal of it is a semantic one of its own.
const UNACCEPTED_STATUS: &str = "PENDING";

/// A health-event configuration carrying `value` under `member_path` and nothing else.
///
/// `member_path` is the path a refusal names the member by: a threshold of the
/// configuration itself, or `<local configuration>.<member>` for one of the two local
/// configurations under it.
fn configuration_carrying(member_path: &str, value: f64) -> Value {
    match member_path.split_once('.') {
        Some((local, member)) => json!({ local: { member: value } }),
        None => json!({ member_path: value }),
    }
}

/// Every member of a monitor's health-event configuration that carries a percentage, with
/// how a refusal closes that member's interval
/// (`smithy_query(query="shape",shape="HealthEventsConfig,LocalHealthEventsConfig")`): a
/// health SCORE stops below the whole 100%, and the share of traffic a local event needs is
/// stated as reaching it.
fn percentage_members() -> Vec<(&'static str, char)> {
    vec![
        ("AvailabilityScoreThreshold", PERCENTAGE_MAX_EXCLUDED),
        ("PerformanceScoreThreshold", PERCENTAGE_MAX_EXCLUDED),
        (
            "AvailabilityLocalHealthEventsConfig.HealthScoreThreshold",
            PERCENTAGE_MAX_EXCLUDED,
        ),
        (
            "AvailabilityLocalHealthEventsConfig.MinTrafficImpact",
            PERCENTAGE_MAX_INCLUDED,
        ),
        (
            "PerformanceLocalHealthEventsConfig.HealthScoreThreshold",
            PERCENTAGE_MAX_EXCLUDED,
        ),
        (
            "PerformanceLocalHealthEventsConfig.MinTrafficImpact",
            PERCENTAGE_MAX_INCLUDED,
        ),
    ]
}

/// `PATCH /v20210603/Monitors/{name}` with `body`.
async fn update(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(
        router,
        "PATCH",
        &format!("/v20210603/Monitors/{name}"),
        Some(body),
    )
    .await
}

/// RULE: a monitor this account holds no record of is answered as that absence whatever
/// the body carries, and the body's own value is answered only once the monitor is there.
#[tokio::test]
async fn an_absent_monitor_answers_before_any_body_value_is_judged() {
    let router = emulator();
    let held = label("resolution-order-held");
    create_monitor(
        &router,
        json!({ "MonitorName": held, "MaxCityNetworksToMonitor": 1 }),
    )
    .await;

    for (member_path, closing) in percentage_members() {
        for also_asks_for_a_status in [false, true] {
            let case = format!(
                "{member_path} at {PERCENTAGE_MAX}{}",
                if also_asks_for_a_status {
                    ", beside an unaccepted Status"
                } else {
                    ""
                }
            );
            let mut body = json!({
                "HealthEventsConfig": configuration_carrying(member_path, PERCENTAGE_MAX),
            });
            if also_asks_for_a_status {
                body["Status"] = json!(UNACCEPTED_STATUS);
            }

            // A monitor nobody created: the ABSENCE is what the request is answered
            // about, not the value its body carries.
            let absent = label("resolution-order-absent");
            let (status, answered) = update(&router, &absent, body.clone()).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404 for a monitor nobody holds, got {status} with \
                 {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ResourceNotFoundException",
                "case {case:?}: expected the modelled not-found, got {answered}"
            );
            assert_eq!(
                error_message(&answered),
                monitor_not_found_message(&absent),
                "case {case:?}: expected the not-found sentence for {absent}, got {answered}"
            );

            // The SAME body against a monitor that exists: the value is judged now, and
            // the refusal names the member, its interval and the rejected value.
            let (status, answered) = update(&router, &held, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 once the monitor is there, got {status} with \
                 {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the operation's modelled refusal, got {answered}"
            );
            assert_eq!(
                error_message(&answered),
                percentage_out_of_range_message(member_path, closing, PERCENTAGE_MAX),
                "case {case:?}: expected the member's own sentence, got {answered}"
            );
        }
    }
}

/// RULE, with nothing in the body a value check could fail on: a monitor nobody holds is
/// still the not-found, so the rows above are about the ORDER and not about the body.
#[tokio::test]
async fn an_absent_monitor_answers_a_body_every_value_of_which_is_served() {
    let router = emulator();
    let absent = label("resolution-order-plain");
    let (status, answered) = update(
        &router,
        &absent,
        json!({ "HealthEventsConfig": { "AvailabilityScoreThreshold": 95.0 } }),
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"a served configuration\": expected 404, got {status} with {answered}"
    );
    assert_eq!(
        error_message(&answered),
        monitor_not_found_message(&absent),
        "case \"a served configuration\": expected the not-found sentence, got {answered}"
    );
}
