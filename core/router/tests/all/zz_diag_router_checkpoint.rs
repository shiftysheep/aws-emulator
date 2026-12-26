// SPDX-License-Identifier: CC0-1.0

//! The CALL SHAPES the suites of this directory drive the emulator a customer STARTS with —
//! the built binary on its own TLS port, with every call signed as an SDK signs it.
//!
//! They live here once, for the reason `started_emulator.rs` holds the start itself: a copy per
//! suite is the same code compiled into this crate's one test binary as many times as there are
//! suites, which is what the binary's size budget is spent on. The suites that drive calls
//! through them are [`crate::elasticbeanstalk_worker_tier_on_a_started_emulator`] and the
//! fixture it is driven by, [`crate::zz_diag_eb_worker_ready`].
//!
//! Each call here carries the `Host` of the emulator's own address, which is the position a
//! client handed an endpoint url is in, and is signed for the Region the scenario runs in.
//!
//! What this module HELD and no longer does: the Auto Scaling instance-refresh checkpoint
//! fixture (the group's network and launch template, the watched rule and its queue, the drain
//! of that queue) its own probe, [`crate::zz_diag_started_checkpoint`], was driven by. That
//! probe is retired, so the fixture only it used is gone with it — this one test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures.

use serde_json::Value;

use crate::query_wire::form_encode;
use crate::started_emulator::Started;

/// The Region every call below is signed for.
pub(crate) const REGION: &str = "eu-west-1";

/// One signed call whose `Host` is the emulator's own address, answered with its status and
/// body text.
pub(crate) fn call(
    started: &Started,
    signing_name: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, String) {
    let authority = format!("127.0.0.1:{}", started.port());
    let uri = format!("https://{authority}/");
    let mut request = http::Request::builder().method("POST").uri(&uri);
    request = request.header("host", &authority);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(body).expect("a well-formed request");
    let signed = started.signed(request, signing_name, REGION);
    let response = started
        .client()
        .execute(signed.try_into().expect("a request reqwest can send"))
        .unwrap_or_else(|error| panic!("nothing answered at {uri}: {error}"));
    let status = response.status().as_u16();
    (status, response.text().unwrap_or_default())
}

/// One form-wire (`awsQuery` / `ec2Query`) call, answered with its status and body text.
pub(crate) fn form_call(
    started: &Started,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in params {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    call(
        started,
        signing_name,
        &[("content-type", "application/x-www-form-urlencoded")],
        body.into_bytes(),
    )
}

/// One `X-Amz-Target` RPC call that must be served, as its parsed body.
pub(crate) fn rpc(
    started: &Started,
    case: &str,
    signing_name: &str,
    target: &str,
    json_version: &str,
    body: &Value,
) -> Value {
    let (status, text) = call(
        started,
        signing_name,
        &[
            (
                "content-type",
                &format!("application/x-amz-json-{json_version}"),
            ),
            ("x-amz-target", target),
        ],
        body.to_string().into_bytes(),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {target}, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One Amazon SQS operation that must be served.
pub(crate) fn sqs(started: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        started,
        case,
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "1.0",
        body,
    )
}
