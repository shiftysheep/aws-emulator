// SPDX-License-Identifier: CC0-1.0

//! The hand-off between this service and the endpoint that TERMINATES a connection with one
//! of its certificates: an Elastic Load Balancing v2 listener, driven over that service's own
//! awsQuery wire beside this service's `awsJson1_1` wire, both served by ONE router over ONE
//! engine — so what is asserted is what a client holding both SDKs sees.
//!
//! RULE under test: a certificate is presented by the endpoint that terminates the connection,
//! and that endpoint is the LOAD BALANCER — so once a listener of a load balancer serves a
//! certificate, this service reports that load balancer's ARN among the resources using it
//! (`CertificateDetail$InUseBy`, "a list of ARNs for the Amazon Web Services resources that are
//! using the certificate") and refuses, with the modelled `ResourceInUseException`, any call
//! that would take the certificate away from it. The reference is given up when the listener
//! stops presenting it, once the teardown it waits on has fallen due.
//!
//! The rows span what the rule generalises over: the TLS-terminating protocol the certificate
//! is offered on, and whether it is the listener's default certificate or an SNI entry of its
//! certificate list.
//!
//! This suite lives in THIS crate rather than in the router's one integration-test target:
//! that target links every service crate of the workspace and its compiled code has to stay
//! inside the link budget the merge gate measures, while this crate's own test target links
//! this service and the one service this rule spans. The neighbouring rules of the same
//! hand-off are pinned where their services are linked too — that only a certificate the
//! owning service reports `ISSUED` is admitted at all, over all three operations that attach
//! one, in
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/certificate_usability.rs`,
//! and the data plane such a listener then serves in
//! `issued_certificate_serves_an_https_listener.rs` beside this file.
//!
//! Nothing here sleeps for a span the emulator owes — every wait polls for the CONDITION it is
//! waiting on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// This service's own `awsJson1_1` caller, its Region and its error readers are the crate's:
// ONE writer of that wire for this crate, so no suite drifts on how a call is made. The XML
// readers are the crate's ONE set too (`tag_discovered_zone_certificate_issuance`), so no
// suite grows a reader that stops at a different tag.
use crate::certificate_lifecycle::{call, error_code, REGION};
use crate::tag_discovered_zone_certificate_issuance::elements;

/// The API version an awsQuery request naming the ELBv2 model carries.
const ELB_VERSION: &str = "2015-12-01";

/// The `CertificateStatus` a listener can present a certificate in
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateStatus")`).
const ISSUED: &str = "ISSUED";

/// How long a wait for a condition the clock owes may run. Generous: every wait below polls
/// for the CONDITION, so this bounds only a condition that never arrives at all.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking the owning service again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One emulator carrying Elastic Load Balancing v2 and this service over ONE shared engine,
/// which is what makes the hand-off real: the certificate ARN this service answered is handed
/// to ELBv2, and the association ELBv2 records is what this service then reports.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine),
    );
    router
}

/// The bytes an `application/x-www-form-urlencoded` component may carry literally: RFC 3986's
/// unreserved set (`ALPHA / DIGIT / "-" / "." / "_" / "~"`). Everything else is
/// percent-encoded by the maintained encoder, byte by byte, which is what the UTF-8 form
/// encoding an AWS SDK sends does.
const UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The text of the first `<name>…</name>` element of an XML answer, or `None` when the answer
/// carries no such element — [`elements`] stopped at its first hit.
///
/// `pub(crate)` so the sibling suite that drives the DATA plane of a listener this service's
/// certificate serves reads an awsQuery answer through the same readers.
pub(crate) fn opt_element(body: &str, name: &str) -> Option<String> {
    elements(body, name).first().map(|text| text.to_string())
}

/// One awsQuery call to the ELBv2 model, answered with its status and XML body.
async fn elbv2(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={ELB_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&percent_encoding::utf8_percent_encode(name, UNRESERVED).to_string());
        body.push('=');
        body.push_str(&percent_encoding::utf8_percent_encode(value, UNRESERVED).to_string());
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
///
/// `pub(crate)` so the sibling suite that drives the data plane of such a listener writes this
/// service's wire through the ONE writer of it in this crate.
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

/// A private certificate authority ARN of the form `CertificateAuthorityArn`'s pattern
/// requires. A request naming one needs no domain validation, so it is the request that
/// reaches `ISSUED` — the status a certificate must be in for a listener to present it.
fn private_ca_arn() -> String {
    format!(
        "arn:aws:acm-pca:{REGION}:000000000000:certificate-authority\
         /12345678-1234-1234-1234-123456789012"
    )
}

/// What `DescribeCertificate` reports for `certificate_arn`.
pub(crate) async fn described(
    router: &MultiServiceRouter,
    case: &str,
    certificate_arn: &str,
) -> Value {
    let (status, body) = call(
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
async fn in_use_by(router: &MultiServiceRouter, case: &str, certificate_arn: &str) -> Vec<String> {
    let certificate = described(router, case, certificate_arn).await;
    certificate["InUseBy"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no InUseBy in {certificate}"))
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect()
}

/// Poll this service until it reports `status` for `arn`, which is what a client's waiter
/// does.
///
/// Nothing here touches the owning service's stored instants: the transition has to fall due
/// on its own, so a request parked non-terminally spins this loop out instead of settling.
async fn awaiting_status(router: &MultiServiceRouter, case: &str, arn: &str, status: &str) {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let detail = described(router, case, arn).await;
        if detail["Status"].as_str() == Some(status) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: waiting for {status} gave up, still {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Request one private certificate, wait until this service reports it `ISSUED`, and answer
/// the ARN it minted.
async fn issued_certificate(router: &MultiServiceRouter, case: &str, domain: &str) -> String {
    let (status, body) = call(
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
    awaiting_status(router, case, &arn, ISSUED).await;
    arn
}

/// Create one Application Load Balancer and answer its ARN.
async fn load_balancer(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = elbv2_ok(
        router,
        case,
        "CreateLoadBalancer",
        &[
            ("Name", name),
            ("Subnets.member.1", "subnet-11111111"),
            ("Subnets.member.2", "subnet-22222222"),
        ],
    )
    .await;
    opt_element(&created, "LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {created}"))
}

/// Where the certificate under test sits on the listener.
#[derive(Clone, Copy, Debug)]
enum Attached {
    /// The listener's DEFAULT certificate, which `CreateListener` sets.
    AsTheDefault,
    /// An SNI entry of its certificate LIST, which `AddListenerCertificates` adds.
    OnTheCertificateList,
}

/// RULE: a load balancer whose listener serves a certificate of this service is reported
/// among the resources using it, protects it from deletion while it does, and gives the
/// reference up once the listener stops serving it.
#[tokio::test]
async fn the_load_balancer_whose_listener_serves_the_certificate_is_reported_in_use() {
    // The rows span the TLS-terminating protocols a listener's certificate is bracketed to
    // and both places a listener carries one.
    let rows: &[(&str, &str, Attached)] = &[
        (
            "an HTTPS listener's default certificate",
            "HTTPS",
            Attached::AsTheDefault,
        ),
        (
            "a TLS listener's default certificate",
            "TLS",
            Attached::AsTheDefault,
        ),
        (
            "an SNI entry of an HTTPS listener's certificate list",
            "HTTPS",
            Attached::OnTheCertificateList,
        ),
    ];

    for (case, protocol, attached) in rows {
        // One emulator per row, so each row's assertions are about its own store.
        let router = emulator();
        let subject = issued_certificate(&router, case, "in-use.example.com").await;
        // The certificate the listener holds as its default on the row that attaches the
        // subject to the list instead, so the subject is never the listener's only one.
        let filler = issued_certificate(&router, case, "filler.example.com").await;

        // Nothing is serving it yet.
        assert!(
            in_use_by(&router, case, &subject).await.is_empty(),
            "case {case:?}: a certificate no listener serves has no consumer, got {:?}",
            in_use_by(&router, case, &subject).await
        );

        let lb_arn = load_balancer(&router, case, "in-use-alb").await;
        let created = elbv2_ok(
            &router,
            case,
            "CreateTargetGroup",
            &[
                ("Name", "in-use-tg"),
                ("Protocol", "HTTP"),
                ("Port", "80"),
                ("TargetType", "ip"),
                ("VpcId", "vpc-12345678"),
            ],
        )
        .await;
        let tg_arn = opt_element(&created, "TargetGroupArn")
            .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {created}"));

        let default_certificate = match attached {
            Attached::AsTheDefault => subject.as_str(),
            Attached::OnTheCertificateList => filler.as_str(),
        };
        let created = elbv2_ok(
            &router,
            case,
            "CreateListener",
            &[
                ("LoadBalancerArn", &lb_arn),
                ("Protocol", protocol),
                ("Port", "443"),
                ("SslPolicy", "ELBSecurityPolicy-TLS13-1-2-2021-06"),
                ("Certificates.member.1.CertificateArn", default_certificate),
                ("DefaultActions.member.1.Type", "forward"),
                ("DefaultActions.member.1.TargetGroupArn", &tg_arn),
            ],
        )
        .await;
        let listener_arn = opt_element(&created, "ListenerArn")
            .unwrap_or_else(|| panic!("case {case:?}: no ListenerArn in {created}"));
        if matches!(attached, Attached::OnTheCertificateList) {
            elbv2_ok(
                &router,
                case,
                "AddListenerCertificates",
                &[
                    ("ListenerArn", &listener_arn),
                    ("Certificates.member.1.CertificateArn", &subject),
                ],
            )
            .await;
        }

        // The load balancer — not the listener — is the resource this service names.
        assert_eq!(
            in_use_by(&router, case, &subject).await,
            vec![lb_arn.clone()],
            "case {case:?}: expected the load balancer ARN, got {:?}",
            in_use_by(&router, case, &subject).await
        );

        // And while it is serving the certificate, the certificate cannot be taken away.
        let (status, body) = call(
            &router,
            "DeleteCertificate",
            &json!({ "CertificateArn": subject }),
        )
        .await;
        assert!(
            status == 400 && error_code(&body) == "ResourceInUseException",
            "case {case:?}: DeleteCertificate must be refused while a load balancer serves \
             the certificate, got {status} {body}"
        );

        // The listener gone, the reference is given up: still accounted for until the
        // teardown falls due, and free once it has.
        elbv2_ok(
            &router,
            case,
            "DeleteListener",
            &[("ListenerArn", &listener_arn)],
        )
        .await;
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let reported = in_use_by(&router, case, &subject).await;
            if reported.is_empty() {
                break;
            }
            assert_eq!(
                reported,
                vec![lb_arn.clone()],
                "case {case:?}: until the release falls due the load balancer is still the \
                 one consumer"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: a release that fell due must free the certificate, still \
                 {reported:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // With nothing serving it, the delete refused above goes through.
        let (status, body) = call(
            &router,
            "DeleteCertificate",
            &json!({ "CertificateArn": subject }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteCertificate must answer 200 once nothing serves the \
             certificate, got {status} {body}"
        );
    }
}
