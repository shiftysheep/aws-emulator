// SPDX-License-Identifier: CC0-1.0

//! The calls the Amazon MSK placement suites of this directory share, in ONE copy.
//!
//! Every rule those suites read is about a cluster Amazon MSK places in a VPC Amazon EC2
//! minted, so each of them drives the same two wires against the same two-service emulator:
//! an `ec2Query` action over `ec2` and a `restJson1` operation over `kafka`, both signed for
//! one Region with a credential scope the router resolves the route from. The helpers were
//! copied into each suite; they live here once, so the one integration-test target of this
//! crate — which links every service crate of the workspace and stands at the link budget the
//! x86-64 release is measured against — carries one copy of their compiled code rather than
//! one per suite.
//!
//! This module holds NO test: the rules stay in the suites that read them
//! ([`crate::kafka_broker_count_divides_the_subnet_zones`],
//! [`crate::kafka_broker_names_resolve_in_the_client_vpc`],
//! [`crate::kafka_placement_subnets_resolve_in_ec2`],
//! [`crate::kafka_serverless_vpc_security_groups`] and
//! [`crate::kafka_vpc_connection_resources_belong_to_the_declared_vpc`]), each with its own
//! rows and its own setup; only the wire calls are shared.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::form_encode;

/// The region every request of these suites is signed for.
pub(crate) const REGION: &str = "us-west-2";

/// The EC2 API version a client sends in an ec2Query body.
pub(crate) const EC2_API_VERSION: &str = "2016-11-15";

/// One emulator carrying Amazon EC2 and Amazon MSK over ONE shared engine, as the production
/// router mounts them, with the engine itself in hand: a suite that reads the account's own
/// network off that engine needs it, and the rest take the router alone ([`emulator`]).
pub(crate) fn emulator_with_engine() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_kafka_kafka::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (engine, router)
}

/// One emulator carrying Amazon EC2 and Amazon MSK over ONE shared engine, as the production
/// router mounts them.
pub(crate) fn emulator() -> MultiServiceRouter {
    emulator_with_engine().1
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request here; the signature is never checked.
pub(crate) fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One answer: its HTTP status and its body as JSON (`Value::Null` when it is not JSON).
pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) body: Value,
}

impl Reply {
    /// The wire error code (`__type` of the restJson1 error envelope), or `""` on success.
    pub(crate) fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The error envelope's message, or `""` when there is none.
    pub(crate) fn message(&self) -> &str {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The member the refusal names at fault, or `""` when it names none.
    pub(crate) fn invalid_parameter(&self) -> &str {
        self.body
            .get("invalidParameter")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The text at `pointer`, or `""` when the answer carries nothing there.
    pub(crate) fn at(&self, pointer: &str) -> &str {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// Call one Amazon MSK operation over its restJson1 wire.
pub(crate) async fn kafka(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Reply {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("kafka.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("kafka"))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    Reply { status, body }
}

/// One ec2Query action that must succeed, answered with its XML body.
pub(crate) async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let fields: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    ec2_fields(router, action, &fields).await
}

/// One ec2Query action that must succeed, for a caller that already holds its fields as owned
/// text — an indexed `Filter.N.Value.M` key is built rather than written.
pub(crate) async fn ec2_fields(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must succeed, got {status} with {text}"
    );
    text
}
