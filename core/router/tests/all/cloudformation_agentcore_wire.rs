// SPDX-License-Identifier: CC0-1.0

//! What every `cloudformation_agentcore_*` suite needs to drive a CloudFormation stack of
//! Amazon Bedrock AgentCore resources: the two-service emulator those suites mount, the
//! credential scope that routes a request, the two wires they call (CloudFormation's awsQuery
//! and the AgentCore control plane's `restJson1`) and the wait for a deployment to rest.
//!
//! They live here, ONCE, for the reason [`crate::query_wire`]'s readers do: a suite that
//! writes its own copy drifts from the others — a header spelled differently, a wait that
//! stops at a different status — and changes what the suite is actually asserting. It is also
//! what keeps this crate's one integration-test target inside its link budget: every copy of
//! these helpers is compiled code in a binary that links every service crate, and the copies
//! said nothing the first one did not.
//!
//! A suite that mounts MORE than these two services keeps its own router and calls the rest of
//! this module; a suite that needs only the two calls [`build_router`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element};

/// The region every request of those suites is signed for.
pub(crate) const REGION: &str = "us-east-1";

/// How long a clock-owed transition is waited for before the wait is a failure.
pub(crate) const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often a wait looks again.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The signing name both AgentCore planes share (`sigv4Name: bedrock-agentcore`).
pub(crate) const AGENTCORE: &str = "bedrock-agentcore";

/// The emulator with the two services those suites exercise, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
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
        service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked: request authentication is off.
pub(crate) fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
pub(crate) async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(String, String)],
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
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AgentCore control-plane operation over its own restJson1 wire.
pub(crate) async fn agentcore(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|document| document.to_string()).unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "host",
            format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        )
        .header("authorization", authorization(AGENTCORE));
    if !payload.is_empty() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answer: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answer)
}

/// Whether a stack status is one a deployment STOPS in.
pub(crate) fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Poll `DescribeStacks` until the stack rests in a terminal status, and answer that body.
pub(crate) async fn settled_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(
            router,
            "DescribeStacks",
            &[("StackName".to_string(), stack_name.to_string())],
        )
        .await;
        if status == 200 && opt_element(&body, "StackStatus").is_some_and(|it| is_terminal(&it)) {
            return body;
        }
        if Instant::now() >= deadline {
            panic!(
                "case {case:?}: timed out waiting for the stack to rest in a terminal status; \
                 last saw HTTP {status} with {body}"
            );
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
