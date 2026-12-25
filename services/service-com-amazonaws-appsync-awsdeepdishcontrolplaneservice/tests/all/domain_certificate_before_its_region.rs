// SPDX-License-Identifier: CC0-1.0

//! WHICH of the two certificate grounds answers a `CreateDomainName` the service will not
//! serve, and that each of them is a settled refusal the first call already gives.
//!
//! A custom domain answers HTTPS on the name the create states, and the certificate the same
//! create names is what would terminate that handshake — so the create is refused on two
//! independent grounds, read in this order:
//!
//! 1. WHERE the certificate is held: a custom domain's distribution reads certificates from
//!    one Region alone, so an ARN naming any other Region names a certificate that
//!    distribution could not read, whatever the certificate itself is;
//! 2. then the CERTIFICATE the account holds at that ARN: one anchored in no authority a
//!    client's own trust store carries, or one that does not cover the requested name, could
//!    never terminate that handshake either.
//!
//! The rows differ along the provenance of the certificate (imported, self-signed; issued by
//! Certificate Manager's own public authority; an ARN that resolves to nothing), along the
//! Region the certificate is held in and along the Region the CALLER signs for — so neither
//! ground is read off one Region pair, and the Region the caller addressed never decides
//! either. Every certificate is real material Certificate Manager really holds, brought in
//! through that service's own operations over the same engine.
//!
//! The suites next door own the other halves of this rule: which certificates are refused at
//! all is `crate::domain_certificate_public_trust`, `crate::domain_certificate_provenance`
//! and `crate::domain_certificate_coverage`; that the identical create is refused identically
//! on every repetition, and that a refused create leaves nothing behind for the reads, the
//! listing and the association calls, are
//! `crate::domain_certificate_rejection_is_terminal` and
//! `crate::domain_refusal_leaves_no_association`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_certificate_provenance::{
    certificate_arn, dispatch, message, minted, Answer, ACCOUNT, CERTIFICATE_INVALID,
    DOMAIN_NAMES_PATH, DOMAIN_NOT_FOUND_ON_READ,
};

/// The one Region a custom domain's distribution reads a certificate from. Source: the
/// service's own `state::CERTIFICATE_REGION`.
const CERTIFICATE_REGION: &str = "us-east-1";

/// A Region that is NOT the one above: the Region a caller's own session is in, and the one
/// its certificates are held in when nothing moved them.
const OTHER_REGION: &str = "us-west-2";

/// AppSync's sentence for a certificate held outside the Region the distribution reads from.
const CERTIFICATE_REGION_MESSAGE: &str = "Certificate must be in us-east-1.";

/// The error shape and status `CreateDomainName` models for a request it will not serve.
/// Source: `smithy_query(query="operation",operation="CreateDomainName")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// A certificate id no request mints, so an ARN built from it resolves to nothing.
const NIL_CERTIFICATE_ID: &str = "00000000-0000-0000-0000-000000000000";

/// This service beside Certificate Manager over ONE engine, so the certificate a create names
/// is the certificate that service really holds.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine),
    );
    router
}

/// Call this service the way an SDK does, signed for `region`: the caller's own Region, which
/// is not necessarily the one the certificate is held in.
async fn appsync_call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(&value).expect("the request body serializes"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://appsync.{region}.amazonaws.com{path}"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/{region}/appsync/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(payload)
        .expect("a well-formed request");
    dispatch(router, request).await
}

/// Call `operation` of Certificate Manager on the same router, signed for `region`: the
/// Region the certificate it creates is held in.
async fn acm_call(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("acm.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CertificateManager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/{region}/acm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    dispatch(router, request).await
}

/// Import a self-signed certificate covering `name` into Certificate Manager in `region`, and
/// answer the ARN that service stored it under.
async fn imported_in(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let (certificate, private_key) = minted(&[name]);
    let answer = acm_call(
        router,
        region,
        "ImportCertificate",
        json!({
            "Certificate": ::aws_smithy_types::base64::encode(certificate.as_bytes()),
            "PrivateKey": ::aws_smithy_types::base64::encode(private_key.as_bytes()),
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case import {name:?} in {region}: expected ImportCertificate 200, got {} with {:?}",
        answer.status, answer.body
    );
    certificate_arn(&answer, &format!("ImportCertificate({name})"))
}

/// Request a certificate covering `name` from Certificate Manager's own public authority in
/// `region`, and answer the ARN it was stored under.
async fn issued_in(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let answer = acm_call(
        router,
        region,
        "RequestCertificate",
        json!({"DomainName": name, "ValidationMethod": "DNS"}),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case request {name:?} in {region}: expected RequestCertificate 200, got {} with {:?}",
        answer.status, answer.body
    );
    certificate_arn(&answer, &format!("RequestCertificate({name})"))
}

/// Which certificate a row names.
#[derive(Debug, Clone, Copy)]
enum Certificate {
    /// Imported, self-signed, held in the Region the distribution reads from.
    ImportedHere,
    /// Imported, self-signed, held in another Region.
    ImportedElsewhere,
    /// Issued by Certificate Manager's public authority, held in another Region.
    IssuedElsewhere,
    /// Issued by that authority in the Region the distribution reads from: the control that
    /// IS served.
    IssuedHere,
    /// A well-formed certificate ARN of another Region that resolves to nothing.
    UnresolvableElsewhere,
}

/// What a row expects: the create is served, or refused with this sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Served,
    Refused(&'static str),
}

/// One row: the name the create asks for, the certificate it names, the Region the CALLER
/// signs for, and the answer the rule requires.
struct Row {
    label: &'static str,
    domain_name: String,
    certificate: Certificate,
    caller_region: &'static str,
    expected: Expected,
}

/// The names the rows create their domains under: one per row, so no row's domain can be the
/// one another row created.
const IMPORTED_HERE_NAME: &str = "imported-here.appsync-grounds-test.com";
const IMPORTED_ELSEWHERE_NAME: &str = "imported-elsewhere.appsync-grounds-test.com";
const ISSUED_ELSEWHERE_NAME: &str = "issued-elsewhere.appsync-grounds-test.com";
const ISSUED_HERE_NAME: &str = "issued-here.appsync-grounds-test.com";
const UNRESOLVABLE_NAME: &str = "unresolvable.appsync-grounds-test.com";

/// Every certificate the rows name, as the ARN each is addressed by.
struct Certificates {
    imported_here: String,
    imported_elsewhere: String,
    issued_elsewhere: String,
    issued_here: String,
    unresolvable_elsewhere: String,
}

impl Certificates {
    /// Create each one through the owning service's own operation, in the Region the row
    /// holds it in.
    async fn created(router: &MultiServiceRouter) -> Self {
        Self {
            imported_here: imported_in(router, CERTIFICATE_REGION, IMPORTED_HERE_NAME).await,
            imported_elsewhere: imported_in(router, OTHER_REGION, IMPORTED_ELSEWHERE_NAME).await,
            issued_elsewhere: issued_in(router, OTHER_REGION, ISSUED_ELSEWHERE_NAME).await,
            issued_here: issued_in(router, CERTIFICATE_REGION, ISSUED_HERE_NAME).await,
            unresolvable_elsewhere: format!(
                "arn:aws:acm:{OTHER_REGION}:{ACCOUNT}:certificate/{NIL_CERTIFICATE_ID}"
            ),
        }
    }

    /// The ARN `certificate` is addressed by.
    fn arn(&self, certificate: Certificate) -> &str {
        match certificate {
            Certificate::ImportedHere => &self.imported_here,
            Certificate::ImportedElsewhere => &self.imported_elsewhere,
            Certificate::IssuedElsewhere => &self.issued_elsewhere,
            Certificate::IssuedHere => &self.issued_here,
            Certificate::UnresolvableElsewhere => &self.unresolvable_elsewhere,
        }
    }
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "a self-signed certificate held in the Region the distribution reads from",
            domain_name: IMPORTED_HERE_NAME.to_string(),
            certificate: Certificate::ImportedHere,
            caller_region: CERTIFICATE_REGION,
            expected: Expected::Refused(CERTIFICATE_INVALID),
        },
        Row {
            label: "the same certificate addressed by a caller in another Region",
            domain_name: format!("api.{IMPORTED_HERE_NAME}"),
            certificate: Certificate::ImportedHere,
            caller_region: OTHER_REGION,
            expected: Expected::Refused(CERTIFICATE_INVALID),
        },
        Row {
            label: "a self-signed certificate held in another Region",
            domain_name: IMPORTED_ELSEWHERE_NAME.to_string(),
            certificate: Certificate::ImportedElsewhere,
            caller_region: OTHER_REGION,
            expected: Expected::Refused(CERTIFICATE_REGION_MESSAGE),
        },
        Row {
            label: "a publicly issued certificate held in another Region",
            domain_name: ISSUED_ELSEWHERE_NAME.to_string(),
            certificate: Certificate::IssuedElsewhere,
            caller_region: OTHER_REGION,
            expected: Expected::Refused(CERTIFICATE_REGION_MESSAGE),
        },
        Row {
            label: "an ARN of another Region that resolves to nothing",
            domain_name: UNRESOLVABLE_NAME.to_string(),
            certificate: Certificate::UnresolvableElsewhere,
            caller_region: OTHER_REGION,
            expected: Expected::Refused(CERTIFICATE_REGION_MESSAGE),
        },
        Row {
            label: "a publicly issued certificate of the Region the distribution reads from",
            domain_name: ISSUED_HERE_NAME.to_string(),
            certificate: Certificate::IssuedHere,
            caller_region: OTHER_REGION,
            expected: Expected::Served,
        },
    ]
}

/// RULE: where the certificate is held decides the create first, and the certificate the
/// account holds there decides the rest — each as the modelled 400 `BadRequestException`
/// under its own sentence, on the FIRST call, and a refused create leaves no domain behind.
#[tokio::test]
async fn the_ground_a_create_is_refused_on_is_the_certificate_the_account_holds() {
    let router = router();
    let certificates = Certificates::created(&router).await;

    for row in rows() {
        let case = row.label;
        let arn = certificates.arn(row.certificate);
        let answer = appsync_call(
            &router,
            row.caller_region,
            "POST",
            DOMAIN_NAMES_PATH,
            Some(json!({"domainName": row.domain_name, "certificateArn": arn})),
        )
        .await;

        match row.expected {
            Expected::Served => {
                assert_eq!(
                    (
                        answer.status,
                        answer.body["domainNameConfig"]["certificateArn"].as_str()
                    ),
                    (200, Some(arn)),
                    "case {case:?}: expected the create to be served with the certificate it \
                     named, got {} {:?}",
                    answer.status,
                    answer.body
                );
            }
            Expected::Refused(expected) => {
                assert_eq!(
                    (answer.status, answer.error_type.as_str(), message(&answer)),
                    (BAD_REQUEST_STATUS, BAD_REQUEST_EXCEPTION, expected),
                    "case {case:?}: expected the modelled refusal {expected:?}, got {} {:?} \
                     with {:?}",
                    answer.status,
                    answer.error_type,
                    answer.body
                );

                // A refused create wrote nothing: the account does not hold the name.
                let read = appsync_call(
                    &router,
                    row.caller_region,
                    "GET",
                    &format!("{DOMAIN_NAMES_PATH}/{}", row.domain_name),
                    None,
                )
                .await;
                assert_eq!(
                    (read.status, message(&read)),
                    (404, DOMAIN_NOT_FOUND_ON_READ),
                    "case {case:?}: expected the refused create to leave no domain behind, got \
                     {} with {:?}",
                    read.status,
                    read.body
                );
            }
        }
    }
}
