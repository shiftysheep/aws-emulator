// SPDX-License-Identifier: CC0-1.0

//! A suite reduced to the SNS caller its siblings drive — the husk of a second driving, over
//! the mounted service set, of a rule the owning crate already pins over a wider table. The
//! file is kept because `automod` declares one module per `.rs` file under `tests/all/`, and
//! the caller below because the sibling suites that read one of SNS's own refusals share it.
//!
//! What it held: what `Subscribe` judges a `lambda` endpoint by — a value with an ARN's six
//! `arn:`-led fields naming a function is admitted whatever Lambda holds, and a value that is
//! not such an ARN is refused `400`/`InvalidParameter` with `Invalid parameter: Lambda endpoint
//! ARN` — read against a function Lambda really held and against names it held nothing for.
//!
//! Who holds that rule now: Amazon SNS's own `subscribe_endpoint_form_refusals` and
//! `arn_reference_refusals` suites, which span every protocol `SubscribeInput$Protocol` lists,
//! each way a value can fail to be the reference its protocol takes (a bare name, the partial
//! `<account>:<type>:<name>` reference, a service url, a six-field value that does not begin
//! with `arn:`, an ARN of another service, an ARN of the same service naming another kind of
//! resource), and the sentence each protocol words its own refusal with. Those tables admit a
//! well-formed function ARN with no Lambda mounted at all, which is the same evidence that
//! `Subscribe` reads the endpoint's FORM and never looks the function up.
//!
//! Why the rest is gone: this one test target links every service crate of the workspace, and
//! the x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A second driving of
//! a rule a sibling already pins over a wider table is where that reach is bought most cheaply.

use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::authorization;
use crate::lambda_signing_name_routing::REGION;
use crate::query_wire::form_encode;

/// One SNS call over the `awsQuery` form wire, with whatever status it answered.
///
/// The sibling suites' SNS callers each assert HTTP 200, so none of them can carry a REFUSAL:
/// this one answers the status and the body, which is what a suite reading a refusal's code and
/// sentence needs. `pub(crate)` for that reason: every suite here that reads one of SNS's own
/// refusals drives THIS caller rather than a copy of it.
pub(crate) async fn sns(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sns.{REGION}.amazonaws.com"))
        .header("authorization", authorization("sns", REGION))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body()).to_string(),
    )
}
