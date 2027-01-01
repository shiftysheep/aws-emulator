// SPDX-License-Identifier: CC0-1.0

//! The ONE mounting and the ONE pair of wires this test crate keeps for the hand-off between
//! Certificate Manager and Elastic Load Balancing v2: ELBv2 over awsQuery and Certificate
//! Manager over `awsJson1_1`, both served by ONE router over ONE engine, so what a suite
//! asserts is what a client holding both SDKs sees.
//!
//! This module carries no suite of its own any more. The rule it used to read — a certificate
//! is presented by the endpoint that TERMINATES the connection, so once a listener serves one
//! Certificate Manager reports that load balancer among the resources using it
//! (`CertificateDetail$InUseBy`), refuses the calls that would take it away, and releases the
//! reference once the listener's teardown falls due — now lives, over every row of its table,
//! in the crate that OWNS the certificate:
//! `services/service-com-amazonaws-acm-certificatemanager/tests/all/certificate_served_by_a_load_balancer.rs`,
//! whose own test target links both services the rule spans. That is where a suite belongs
//! once the owning crate's test binary links its services: this crate's one integration-test
//! target links every service crate of the workspace, and its compiled code has to stay inside
//! the link budget the merge gate measures.
//!
//! What stays here is the shared machinery four suites beside it call
//! (`elbv2_stack_declared_trust_store_plane`, `elbv2_resolves_a_stack_declared_load_balancer`,
//! `acm_issued_certificate_serves_an_https_listener`, `signer_profile_in_use_by_acm`): ONE
//! writer of each of the two services' wires, and ONE way to carry a certificate to `ISSUED`
//! — so no two suites drift on how the hand-off is wired. Each of those suites mounts the
//! services ITS rule spans, so no assembly is kept here.
//!
//! A certificate carried to `ISSUED` here is a private-CA request, which needs no domain
//! validation ("if you are requesting a private certificate, domain validation is not
//! required", `RequestCertificate` doc), so it reaches that status on the clock alone and
//! [`issued_certificate`] waits for the owning service to report it.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder this test crate keeps for awsQuery suites (`all/query_wire.rs`:
// "Nothing new should write another one — call this module").
use crate::query_wire::form_encode;

/// The region every request below is signed for; the certificate ARN and the load balancer
/// ARN belong to it.
const REGION: &str = "us-west-2";

/// The API version an awsQuery request naming the ELBv2 model carries.
const ELB_VERSION: &str = "2015-12-01";

/// One awsQuery call to the ELBv2 model, answered with its status and XML body.
///
/// `pub(crate)` for the reason this module exists: ONE writer of this service's awsQuery wire
/// for the crate.
pub(crate) async fn elbv2(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={ELB_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("elasticloadbalancingv2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}\
                 /elasticloadbalancingv2/aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// One ELBv2 call that must succeed, answered with its XML body.
pub(crate) async fn elbv2_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = elbv2(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must answer 200, got {status} {body}"
    );
    body
}

/// One `awsJson1_1` call to Certificate Manager, answered with its status and parsed body.
///
/// `pub(crate)` for the reason [`elbv2`] is: ONE writer of that service's `awsJson1_1` wire
/// for the crate.
pub(crate) async fn acm(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CertificateManager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDACMTEST/20260101/{REGION}\
                 /acm/aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A private certificate authority ARN of the form `CertificateAuthorityArn`'s pattern
/// requires. A request naming one needs no domain validation, so it is the request that
/// reaches `ISSUED` — the status a certificate must be in for a listener to present it.
fn private_ca_arn() -> String {
    format!(
        "arn:aws:acm-pca:{REGION}:000000000000:certificate-authority\
         /12345678-1234-1234-1234-123456789012"
    )
}

/// How long a case gives the issuance ACM owes a private request to fall due. Generous:
/// the wait below is for the CONDITION, so this only bounds a status that never arrives.
const ISSUANCE_DEADLINE: Duration = Duration::from_secs(60);

/// Request one private certificate from ACM, wait until ACM reports it `ISSUED`, and answer
/// the ARN it minted.
pub(crate) async fn issued_certificate(
    router: &MultiServiceRouter,
    case: &str,
    domain: &str,
) -> String {
    let (status, body) = acm(
        router,
        "RequestCertificate",
        &json!({ "DomainName": domain, "CertificateAuthorityArn": private_ca_arn() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RequestCertificate must answer 200, got {status} {body}"
    );
    let arn = body["CertificateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no CertificateArn in {body}"))
        .to_string();
    // The issuance is a transition the clock owes the request, materialised by whichever
    // call next touches that service's store — so the wait is for the status itself.
    let deadline = Instant::now() + ISSUANCE_DEADLINE;
    loop {
        let reported = described(router, case, &arn).await["Status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if reported == "ISSUED" {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected ACM to report ISSUED for {arn}, got {reported:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// What `DescribeCertificate` reports for `certificate_arn`.
pub(crate) async fn described(
    router: &MultiServiceRouter,
    case: &str,
    certificate_arn: &str,
) -> Value {
    let (status, body) = acm(
        router,
        "DescribeCertificate",
        &json!({ "CertificateArn": certificate_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeCertificate must answer 200, got {status} {body}"
    );
    body["Certificate"].clone()
}

/// The resources `DescribeCertificate` reports as using `certificate_arn`.
pub(crate) async fn in_use_by(
    router: &MultiServiceRouter,
    case: &str,
    certificate_arn: &str,
) -> Vec<String> {
    let certificate = described(router, case, certificate_arn).await;
    certificate["InUseBy"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no InUseBy in {certificate}"))
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect()
}
