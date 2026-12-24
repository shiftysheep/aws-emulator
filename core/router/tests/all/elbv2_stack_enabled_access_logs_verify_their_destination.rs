// SPDX-License-Identifier: CC0-1.0

//! The ONE assembly of the whole emulator beside CloudFormation's own awsQuery wire that the
//! suites of this target share — and no longer a suite of its own.
//!
//! What it drove: a stack whose `AWS::ElasticLoadBalancingV2::LoadBalancer` carries the
//! `access_logs.s3.*` attributes that switch delivery on, reaching `CREATE_COMPLETE` for each
//! spelling of the published log-delivery grant and leaving the file Elastic Load Balancing
//! verifies the destination with. Every rule it read is read, over more inputs than its rows
//! spanned, by the two crates that own the halves:
//!
//! * what the GRANT decides about the deployment — the destination its owning service refuses
//!   rolling the stack back with that service's own sentence naming the log bucket and leaving
//!   no load balancer behind, and the identical template whose policy admits the delivery
//!   completing and reporting the attributes it declared — is
//!   `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/elbv2_access_log_grant_decides_the_deploy.rs`
//!   and `.../tests/all/elbv2_refused_follow_on_call_undoes_its_create.rs`, which deploy that
//!   template over CloudFormation, Amazon EC2, Elastic Load Balancing and Amazon S3 on one
//!   engine;
//! * WHICH grant admits the delivery and WHERE the verification file then lands —
//!   `<prefix>/AWSLogs/<account-id>/ELBAccessLogTestFile` under the prefix the attributes name
//!   — is
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/access_log_destination.rs`,
//!   whose rows span the log-delivery service principal, the log-delivery account published
//!   for the Region in both spellings of that principal, a grant to the bucket owner's own
//!   account, to another account and to an identity inside the delivery account, each with the
//!   prefix the file lands under.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A third driving of rules the owning crates already span is where that reach
//! is bought most cheaply.
//!
//! What stays here is only what a sibling calls: the assembly of the emulator
//! ([`build_router`]), the credential scope that routes a request ([`authorization`]),
//! CloudFormation's own wire ([`cloudformation`]) and the resource failures a deployment
//! reported ([`reported_failures`]) — ONE copy for this target, so
//! `elbv2_stack_declared_trust_store_plane.rs` spells none of them again.

use bytes::Bytes;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, members_of};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The whole emulator over one engine, exactly as the binary assembles it.
///
/// `pub(crate)` because the suites that drive one of these deployments end to end assemble the
/// emulator and call the two services' wires the same way: ONE assembly and ONE caller, so no
/// second spelling of either can drift from this one.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // Signature verification is the front door's concern, not this suite's.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
pub(crate) fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One CloudFormation call over its awsQuery wire, answered with its status and the XML.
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
    let response = Box::pin(router.dispatch(request)).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Every resource failure the stack reported, which is where the owning service's own refusal of
/// a resource is carried — quoted by a leg whose deployment did not complete.
pub(crate) async fn reported_failures(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    if status != 200 {
        return vec![format!("DescribeStackEvents answered {status}: {body}")];
    }
    members_of(&body)
        .into_iter()
        .filter_map(|member| {
            let resource_status = elements(member, "ResourceStatus")
                .into_iter()
                .next()
                .unwrap_or_default();
            if !resource_status.contains("FAILED") {
                return None;
            }
            let logical = elements(member, "LogicalResourceId")
                .into_iter()
                .next()
                .unwrap_or_default();
            let reason = elements(member, "ResourceStatusReason")
                .into_iter()
                .next()
                .unwrap_or_default();
            Some(format!("{logical} {resource_status}: {reason}"))
        })
        .collect()
}
