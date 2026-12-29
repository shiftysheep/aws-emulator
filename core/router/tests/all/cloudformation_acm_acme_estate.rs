// SPDX-License-Identifier: CC0-1.0

//! The harness the cross-service CloudFormation / AWS Certificate Manager suites of this crate
//! share: the emulator those two services are mounted on, the `Authorization` header that routes
//! a request to each, the two wires they are reached over, and the wait a stack operation is
//! polled with.
//!
//! It is a MODULE of helpers rather than a suite of its own (`tests/all/query_wire.rs` is the
//! same kind of file): every copy of a per-service caller carries another copy of the router's
//! whole dispatch future into the one test binary this crate links, so the suites that deploy an
//! ACM resource from a stack — `cloudformation_provisions_acm_acme_endpoints`,
//! `cloudformation_acme_endpoint_create_only_properties` and
//! `cloudformation_updates_acm_resources_in_place` — call these rather than carrying a copy each.
//!
//! Nothing here sleeps for a span the emulator owes: the wait below polls for the CONDITION it is
//! waiting on, under a deadline generous enough that a loaded host cannot decide a case.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`).
use crate::query_wire::{form_encode, opt_element};

/// How long a poll loop waits for a stack operation to settle, and how often it looks again.
/// Generous: what a case asserts is the CONDITION it waits for, never the time it took.
pub(crate) const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// See [`SETTLE_DEADLINE`].
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The emulator with the two services these suites exercise, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from. The signature is never
/// checked: this router runs with request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
pub(crate) async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Certificate Manager operation over its awsJson1_1 wire, signed for `region`.
pub(crate) async fn acm(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("acm.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CertificateManager.{operation}"))
        .header("authorization", authorization("acm", region))
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Poll `DescribeStacks` the way a client's waiter does and answer the first read whose
/// `StackStatus` is not an operation in flight.
///
/// The wait is for the CONDITION: a stack settles on its own clock, and on the clock the owning
/// service owes the resources it creates, so this looks again until it holds rather than sleeping
/// a fixed span.
pub(crate) async fn settled_stack(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if status == 200 && !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack:?} to settle, last saw {status} {reported:?} {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `StackStatus` of a settled `DescribeStacks` answer.
pub(crate) fn stack_status(settled: &str) -> String {
    opt_element(settled, "StackStatus").unwrap_or_default()
}
