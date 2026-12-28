// SPDX-License-Identifier: CC0-1.0

//! What a CHIME FAMILY suite in this test crate needs to drive the family over HTTP: the signed
//! request a suite sends ([`call`]) and the answer it reads ([`Reply`]).
//!
//! They live here, ONCE, for the reason [`crate::query_wire`]'s encoders do: a suite that writes
//! its own drifts from the suite beside it — a reader that resolves the answer from a different
//! place changes what the suite is actually asserting — and every copy of an async helper is
//! another copy of its compiled future in the one integration-test target this crate links, which
//! has to stay inside the link budget.
//!
//! It carries the request and the answer alone. The members mounted on one engine, the three
//! generic tagging routes the family binds in five of its six models, and the creates a tagging
//! suite drives are stated where those suites now run: the family's shared tag-directory suites
//! are served by the member that OWNS the resource kinds they are about, so they run in that
//! member's own crate, whose test target links the Chime members they mount rather than every
//! service crate (`services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all`).
//! A suite that needs one of them back states it here again rather than in itself.

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the signing name every Chime
/// service shares, which is what routes a request to the family.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// One answer: the HTTP status and the parsed body.
pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) body: Value,
}

/// Send one request to `host` through `router` and read the answer.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    body: Option<&Value>,
) -> Reply {
    let payload = body.map_or_else(Vec::new, |value| {
        serde_json::to_vec(value).expect("a request body serializes")
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply { status, body }
}
