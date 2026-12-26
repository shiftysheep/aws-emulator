// SPDX-License-Identifier: CC0-1.0

//! Route 53 ARC's cluster (data-plane) API states its store-unavailable refusal ONCE,
//! whichever operation answers it.
//!
//! THE RULE UNDER TEST: **a refusal more than one operation of this API can answer is ONE
//! refusal — same modelled class, same status, same words and the same retry hint — so every
//! operation handed a request it cannot serve from the stores answers identically.** Every
//! operation of this API (the state read, the listing and both state updates) serves from the
//! same two stores: the recovery-control config plane's registry of clusters, control panels
//! and routing controls, and this service's own switches. An engine that carries neither
//! leaves all four with nothing to answer from, which is the modelled SERVER fault, and that
//! answer is built in one place (`service::handler_refusal::registry_unavailable`) rather than
//! in each handler.
//!
//! The served rows need BOTH planes of Route 53 ARC over one engine — the config plane mints
//! the cluster, the control panel and the routing controls the cluster data plane then reads
//! and toggles — which is what [`super::common::emulator`] mounts, so they show what the
//! refused rows are the absence of.
//!
//! The rows span what the rule generalises over: which operation answers (the read, the
//! listing and both updates), which members the request carries (a listing with and without
//! its filter, an update with and without a rule override), the state it asks for, and the
//! size of a batch.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53recoverycluster_togglecustomerapi::EmulatedService as ClusterDataPlane;

use super::common::{
    authorization, create_cluster, create_control_panel, create_routing_control, emulator,
    error_code, DATA_PLANE_SIGNING_NAME, REGION,
};

/// The `X-Amz-Target` prefix the cluster data plane's model fixes (service shape
/// `ToggleCustomerAPI`, awsJson1.0).
const TARGET_PREFIX: &str = "ToggleCustomerAPI";

/// The status and the modelled class this API answers a request it cannot serve from its
/// stores with: the server fault its model declares `@httpError` 500 for.
///
/// Spelled out here independently of the emulator's own constants, so a change to them has to
/// agree with these figures rather than redefine them.
const SERVER_FAULT_STATUS: u16 = 500;
const INTERNAL_SERVER_EXCEPTION: &str = "InternalServerException";

/// The sentence that refusal carries, and the `RetryAfterSeconds` it reports — the modelled
/// member's own default, which states no wait before a retry. Spelled out here independently
/// of the emulator's own constructor for the same reason.
const STORE_UNAVAILABLE_MESSAGE: &str = "the routing control registry is unavailable";
const STORE_UNAVAILABLE_RETRY_HINT: i32 = 0;

/// An engine that carries neither of the stores this API serves from.
///
/// Both halves are resolved from the ONE shared in-memory engine
/// (`service_…_togglecustomerapi::state::stores`), so a service mounted over any other engine
/// type reaches neither — the position every handler of this API answers the server fault
/// from, and the only way to reach it through the wire.
#[derive(Debug)]
struct NoStores;

/// The same data plane mounted over an engine that carries neither store.
fn emulator_without_stores() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(ClusterDataPlane::with_engine(Arc::new(NoStores)));
    router
}

/// One answer as the wire carries it: the status, the `Retry-After` header when the response
/// states one, and the parsed body.
#[derive(Debug, PartialEq, Eq)]
struct Answer {
    status: u16,
    retry_after: Option<String>,
    body: Value,
}

/// Send one request and read its answer, naming `case` when the body is not JSON at all.
async fn dispatch(router: &MultiServiceRouter, request: http::Request<Bytes>, case: &str) -> Answer {
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = response.into_body();
    let parsed: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or_else(|error| {
            panic!(
                "case {case}: the response body is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&body)
            )
        })
    };
    Answer {
        status,
        retry_after,
        body: parsed,
    }
}

/// Call one cluster data-plane operation and return its answer.
///
/// This suite reads the `Retry-After` HEADER of a refusal beside its body, which
/// [`super::common::call`] does not report, so the request is built here.
async fn data_plane(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    case: &str,
) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "host",
            format!("{DATA_PLANE_SIGNING_NAME}.{REGION}.amazonaws.com"),
        )
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization(DATA_PLANE_SIGNING_NAME))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    dispatch(router, request, case).await
}

/// A member of a body, looked up under the member name the model declares and under its
/// capitalised form, so the assertion is about the VALUE and not about which casing the
/// protocol renders.
fn member<'a>(body: &'a Value, name: &str) -> Option<&'a Value> {
    let capitalised: String = name
        .char_indices()
        .map(|(index, c)| if index == 0 { c.to_ascii_uppercase() } else { c })
        .collect();
    body.get(name).or_else(|| body.get(&capitalised))
}

/// A string member of a body, empty when the body carries none.
fn string_member(body: &Value, name: &str) -> String {
    member(body, name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The resource field of a routing control ARN of this account, as the config plane mints one:
/// a control panel's id with the control's own nested under it.
fn routing_control_arn(panel: &str, control: &str) -> String {
    format!(
        "arn:aws:route53-recovery-control::{}:controlpanel/{panel}/routingcontrol/{control}",
        engine::emulator_account_id()
    )
}

/// A control panel ARN of this account.
fn control_panel_arn(panel: &str) -> String {
    format!(
        "arn:aws:route53-recovery-control::{}:controlpanel/{panel}",
        engine::emulator_account_id()
    )
}

/// A safety rule ARN of a control panel of this account.
fn safety_rule_arn(panel: &str, rule: &str) -> String {
    format!(
        "arn:aws:route53-recovery-control::{}:controlpanel/{panel}/safetyrule/{rule}",
        engine::emulator_account_id()
    )
}

/// The requests the rule is read over: one per row, each a request this API serves from its
/// stores. `(case, the operation, the body)`.
///
/// `controls` are the routing control ARNs the updates name and `panel` the control panel the
/// listing is filtered by, so the same table addresses a fleet the config plane minted and a
/// fleet that was never minted at all.
fn rows(panel: &str, controls: &[String], rule: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "the state read",
            "GetRoutingControlState",
            json!({ "RoutingControlArn": controls[0] }),
        ),
        (
            "the listing, unfiltered",
            "ListRoutingControls",
            json!({}),
        ),
        (
            "the listing, filtered by its control panel",
            "ListRoutingControls",
            json!({ "ControlPanelArn": panel, "MaxResults": 1 }),
        ),
        (
            "a single update switching one control on",
            "UpdateRoutingControlState",
            json!({ "RoutingControlArn": controls[0], "RoutingControlState": "On" }),
        ),
        (
            "a single update switching one control off, overriding a safety rule",
            "UpdateRoutingControlState",
            json!({
                "RoutingControlArn": controls[1],
                "RoutingControlState": "Off",
                "SafetyRulesToOverride": [rule],
            }),
        ),
        (
            "a batch of one entry",
            "UpdateRoutingControlStates",
            json!({
                "UpdateRoutingControlStateEntries": [
                    { "RoutingControlArn": controls[0], "RoutingControlState": "On" },
                ],
            }),
        ),
        (
            "a batch of two entries in opposite states",
            "UpdateRoutingControlStates",
            json!({
                "UpdateRoutingControlStateEntries": [
                    { "RoutingControlArn": controls[0], "RoutingControlState": "Off" },
                    { "RoutingControlArn": controls[1], "RoutingControlState": "On" },
                ],
            }),
        ),
    ]
}

/// RULE: every operation of this API answers a request it cannot serve from its stores with
/// ONE refusal — the modelled server fault, at the status its shape carries, with the same
/// sentence and the same retry hint — so no two of them can word it differently.
#[tokio::test]
async fn every_operation_states_the_store_unavailable_refusal_identically() {
    let router = emulator_without_stores();
    let panel = control_panel_arn("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
    let controls = [
        routing_control_arn(
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "11111111-2222-3333-4444-555555555555",
        ),
        routing_control_arn(
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "66666666-7777-8888-9999-aaaaaaaaaaaa",
        ),
    ];
    let rule = safety_rule_arn(
        "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        "99999999-8888-7777-6666-555555555555",
    );

    let mut answers: Vec<(&str, &str, Answer)> = Vec::new();
    for (case, operation, body) in rows(&panel, &controls, &rule) {
        let answer = data_plane(&router, operation, &body, case).await;
        assert_eq!(
            (answer.status, error_code(&answer.body).as_str()),
            (SERVER_FAULT_STATUS, INTERNAL_SERVER_EXCEPTION),
            "case {case:?} {operation}: expected {SERVER_FAULT_STATUS} \
             {INTERNAL_SERVER_EXCEPTION}, got {answer:?}"
        );
        let message = string_member(&answer.body, "message");
        assert_eq!(
            message, STORE_UNAVAILABLE_MESSAGE,
            "case {case:?} {operation}: expected message {STORE_UNAVAILABLE_MESSAGE:?}, got \
             {message:?}"
        );
        // The retry hint is the modelled member's default, so a protocol that omits a member
        // holding its default states it nowhere; wherever it IS stated it is that default.
        let stated = member(&answer.body, "retryAfterSeconds").and_then(Value::as_i64);
        assert!(
            stated.is_none_or(|hint| hint == i64::from(STORE_UNAVAILABLE_RETRY_HINT)),
            "case {case:?} {operation}: expected retry hint {STORE_UNAVAILABLE_RETRY_HINT} in \
             the body, got {stated:?}"
        );
        assert!(
            answer
                .retry_after
                .as_deref()
                .is_none_or(|hint| hint == STORE_UNAVAILABLE_RETRY_HINT.to_string()),
            "case {case:?} {operation}: expected Retry-After \
             {STORE_UNAVAILABLE_RETRY_HINT}, got {:?}",
            answer.retry_after
        );
        answers.push((case, operation, answer));
    }

    let (first_case, first_operation, first_answer) = &answers[0];
    for (case, operation, answer) in &answers[1..] {
        assert_eq!(
            answer, first_answer,
            "case {case:?}: one refusal, so {operation} answers exactly what {first_operation} \
             answers for case {first_case:?}; got {answer:?} against {first_answer:?}"
        );
    }
}

/// RULE: the refusal above is the absence of the stores and nothing else — the same requests,
/// over the assembled pair of planes that holds them, are SERVED from those stores.
#[tokio::test]
async fn the_assembled_planes_serve_every_one_of_those_requests() {
    let router = emulator();

    // The fleet the rows address, minted through the config plane — the only way a routing
    // control comes into existence.
    let cluster_arn = create_cluster(&router, "store-backed").await;
    let panel = create_control_panel(&router, &cluster_arn, "store-backed-panel").await;
    let mut controls = Vec::new();
    for index in 0..2 {
        let control =
            create_routing_control(&router, &panel, &format!("store-backed-control-{index}")).await;
        controls.push(control.arn);
    }

    // No safety rule guards this panel, so a row that names one to override overrides nothing
    // and the update is still served; the ARN only has to be a well-formed safety rule's.
    let rule = safety_rule_arn("00000000-0000-0000-0000-000000000000", "no-such-rule");

    for (case, operation, body) in rows(&panel.arn, &controls, &rule) {
        let answer = data_plane(&router, operation, &body, case).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} {operation}: the stores hold this request, so it is served; got \
             {answer:?}"
        );
        assert_ne!(
            error_code(&answer.body),
            INTERNAL_SERVER_EXCEPTION,
            "case {case:?} {operation}: a served request is never the server fault, got \
             {answer:?}"
        );
    }

    // The updates the rows asked for are what the stores now report: the last row switched
    // the first control off and the second on.
    for (control, expected) in [(&controls[0], "Off"), (&controls[1], "On")] {
        let read = data_plane(
            &router,
            "GetRoutingControlState",
            &json!({ "RoutingControlArn": control }),
            "the state the rows left behind",
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case \"the state the rows left behind\": expected 200 for {control}, got {read:?}"
        );
        let state = string_member(&read.body, "RoutingControlState");
        assert_eq!(
            state, expected,
            "case \"the state the rows left behind\": expected {control} to report \
             {expected:?}, got {state:?}"
        );
    }
}
