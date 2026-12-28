// SPDX-License-Identifier: CC0-1.0

//! The one CloudFormation awsQuery caller the `cloudformation_provisions_*` suites share.
//!
//! Every suite that deploys a stack through the assembled router writes the same request: the
//! action and `Version=2010-05-15` form-encoded into the body ([`crate::query_wire::form_encode`]),
//! the CloudFormation host of the Region those suites sign for, and a SigV4 `Authorization`
//! header whose credential SCOPE is what routes the request — the signature itself is never
//! checked, because those suites run with request authentication off.
//!
//! It lives here, ONCE, for the reason [`crate::query_wire`]'s readers do: a suite that writes
//! its own copy drifts from the others — a header spelled differently, a `Version` left behind —
//! and changes what the suite is actually asserting. It is also what keeps this crate's one
//! integration-test target inside its link budget: every copy of this caller is compiled code in
//! a binary that links every service crate, and the copies said nothing the first one did not.
//!
//! A suite signing for another Region keeps its own caller: the Region is the credential scope
//! and the host, so it is not this caller's to choose.

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::form_encode;

/// The Region the suites calling this sign for, which is both the credential scope's Region and
/// the host's.
pub(crate) const REGION: &str = "us-east-1";

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which is
/// what routes the request. The signature is never checked: request authentication is off.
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
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}
