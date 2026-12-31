// SPDX-License-Identifier: CC0-1.0

//! Which resources Certificate Manager reports as USING a certificate an AWS Signer signing
//! profile signs with — the hand-off between the service that holds a certificate and the
//! service that signs with it, read end to end over both services' own front doors.
//!
//! RULE: a signing profile created with `signingMaterial` naming a Certificate Manager
//! certificate is a resource using that certificate, so `DescribeCertificate` reports the
//! profile's ARN in `InUseBy` ("a list of ARNs for the Amazon Web Services resources that are
//! using the certificate. A certificate can be used by multiple Amazon Web Services
//! resources", `smithy_query(query="doc", shape="com.amazonaws.acm#CertificateDetail",
//! member="InUseBy")`) and refuses to delete the certificate while it does; a profile that can
//! no longer sign uses nothing, so the reference is released and the delete goes through.
//!
//! Two services over ONE shared engine, which is what makes the hand-off real: the certificate
//! ARN Certificate Manager answered is handed to Signer, and the reference Signer records is
//! what Certificate Manager then reports. Every ARN asserted on is one a service answered.
//!
//! The rows span what the rule generalises over: the signing platform the profile is created
//! on, how many profiles name one certificate, a certificate no profile names, and which call
//! takes a profile off the certificate.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE writer of Certificate Manager's `awsJson1_1` wire for this test crate, with the
// readers of a certificate's report built on it: nothing here writes a second copy.
use crate::elbv2_certificate_in_use_by_acm::{acm, in_use_by, issued_certificate};

/// The Region every request below is signed for: the certificate, the signing profile and
/// both ARNs belong to it — the Region the shared helpers above sign for as well.
const REGION: &str = "us-west-2";

/// One emulator carrying AWS Signer and Certificate Manager over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_signer_wallabyservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine),
    );
    router
}

/// One `restJson1` call to AWS Signer, answered with its status and parsed body
/// (`Value::Null` for an answer with no body, which its 204 answers carry).
async fn signer(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| value.to_string())
        .unwrap_or_default();
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("signer.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDSIGNERTEST/20260101/{REGION}\
                 /signer/aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.into_body();
    let parsed = if answered.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&answered).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create one signing profile signing with `certificate_arn`, and answer the ARN and the
/// version AWS Signer reported for it.
async fn signing_profile(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    platform: &str,
    certificate_arn: &str,
) -> (String, String) {
    let (status, answered) = signer(
        router,
        "PUT",
        &format!("/signing-profiles/{name}"),
        Some(json!({
            "platformId": platform,
            "signingMaterial": { "certificateArn": certificate_arn },
            "signingParameters": { "certname": "/device/publisher.pem" },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutSigningProfile({name}) must answer 200, got {status} {answered}"
    );
    let arn = answered["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no arn in {answered}"))
        .to_string();
    let version = answered["profileVersion"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no profileVersion in {answered}"))
        .to_string();
    (arn, version)
}

/// What `DeleteCertificate` answers for `certificate_arn`: its status and the error shape the
/// body names, which is what tells a refusal for the certificate being in use from any other.
async fn delete_certificate(
    router: &MultiServiceRouter,
    certificate_arn: &str,
) -> (u16, String) {
    let (status, body) = acm(
        router,
        "DeleteCertificate",
        &json!({ "CertificateArn": certificate_arn }),
    )
    .await;
    let shape = body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    (status, shape)
}

/// The status and error shape `DeleteCertificate` answers while another service is using the
/// certificate: "The certificate is in use by another Amazon Web Services service in the
/// caller's account. Remove the association and try again"
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#ResourceInUseException")`, modelled
/// `@httpError(400)`).
const IN_USE_STATUS: u16 = 400;
const IN_USE_SHAPE: &str = "ResourceInUseException";

/// One row of the registration table: the platform the profiles are created on and how many
/// of them sign with the one certificate.
struct Row {
    case: &'static str,
    /// A platform AWS Signer publishes that signs with a certificate the caller brings
    /// (`GetSigningPlatform` / `ListSigningPlatforms`).
    platform: &'static str,
    profiles: usize,
}

/// RULE: every signing profile signing with a certificate is reported by Certificate Manager
/// among the resources using it — once per profile, by the ARN AWS Signer answered — and the
/// certificate cannot be deleted while any of them is.
#[tokio::test]
async fn acm_reports_the_signing_profiles_signing_with_the_certificate() {
    let rows: &[Row] = &[
        Row {
            case: "a FreeRTOS profile",
            platform: "AmazonFreeRTOS-Default",
            profiles: 1,
        },
        Row {
            case: "a FreeRTOS TI profile",
            platform: "AmazonFreeRTOS-TI-CC3220SF",
            profiles: 1,
        },
        Row {
            case: "two device-management profiles signing with one certificate",
            platform: "AWSIoTDeviceManagement-SHA256-ECDSA",
            profiles: 2,
        },
    ];

    for row in rows {
        let case = row.case;
        // One emulator per row, so each row's assertions are about its own stores.
        let router = emulator();
        let subject = issued_certificate(&router, case, "signing.example.com").await;
        // A certificate of the same account that no profile ever names.
        let untouched = issued_certificate(&router, case, "unused.example.com").await;

        assert!(
            in_use_by(&router, case, &subject).await.is_empty(),
            "case {case:?}: no resource uses the certificate before a profile names it, got {:?}",
            in_use_by(&router, case, &subject).await
        );

        let mut expected: Vec<String> = Vec::new();
        for which in 0..row.profiles {
            let (arn, _) = signing_profile(
                &router,
                case,
                &format!("InUse_Profile_{which}"),
                row.platform,
                &subject,
            )
            .await;
            expected.push(arn);
        }
        expected.sort();

        let mut reported = in_use_by(&router, case, &subject).await;
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected InUseBy to name the signing profiles {expected:?}, got \
             {reported:?}"
        );
        assert!(
            in_use_by(&router, case, &untouched).await.is_empty(),
            "case {case:?}: a certificate no profile names must be used by nothing, got {:?}",
            in_use_by(&router, case, &untouched).await
        );

        // The reference is the guard a client reads before deleting the certificate, so the
        // delete is refused for exactly as long as the profile is using it.
        let (status, shape) = delete_certificate(&router, &subject).await;
        assert_eq!(
            (status, shape.as_str()),
            (IN_USE_STATUS, IN_USE_SHAPE),
            "case {case:?}: expected the delete of a certificate in use to be refused \
             {IN_USE_STATUS} {IN_USE_SHAPE}, got {status} {shape:?}"
        );
        let (status, _) = delete_certificate(&router, &untouched).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the certificate nothing uses must delete, got {status}"
        );
    }
}

/// How one row of the release table takes the profile off the certificate.
#[derive(Clone, Copy, Debug)]
enum Released {
    /// `CancelSigningProfile`: a canceled profile "cannot perform new signing jobs".
    Canceled,
    /// `RevokeSigningProfile`: its signatures are no longer trusted.
    Revoked,
}

/// RULE, from the other end: a profile that can no longer sign uses no certificate, so
/// Certificate Manager stops reporting it and the certificate becomes deletable — while
/// another profile still signing with it keeps both facts in place.
#[tokio::test]
async fn a_profile_that_can_no_longer_sign_frees_the_certificate() {
    // Both rows are on a platform that publishes the revocation capability, so the same
    // profile could have been taken off the certificate either way.
    let rows: &[(&str, Released, &str)] = &[
        (
            "the profile canceled",
            Released::Canceled,
            "AWSLambda-SHA384-ECDSA",
        ),
        (
            "the profile revoked",
            Released::Revoked,
            "Notation-OCI-SHA384-ECDSA",
        ),
    ];

    for (case, released, platform) in rows {
        let router = emulator();
        let subject = issued_certificate(&router, case, "released.example.com").await;
        let (released_arn, version) =
            signing_profile(&router, case, "Released_Profile", platform, &subject).await;
        let (kept_arn, kept_version) =
            signing_profile(&router, case, "Kept_Profile", platform, &subject).await;

        let (status, answered) = match released {
            Released::Canceled => {
                signer(&router, "DELETE", "/signing-profiles/Released_Profile", None).await
            }
            Released::Revoked => {
                signer(
                    &router,
                    "PUT",
                    "/signing-profiles/Released_Profile/revoke",
                    Some(json!({
                        "profileVersion": version,
                        "reason": "key-compromise",
                        "effectiveTime": 1_700_000_000,
                    })),
                )
                .await
            }
        };
        assert_eq!(
            status, 204,
            "case {case:?}: the call taking the profile off the certificate must answer 204, \
             got {status} {answered}"
        );

        assert_eq!(
            in_use_by(&router, case, &subject).await,
            vec![kept_arn.clone()],
            "case {case:?}: expected only {kept_arn} to be left using the certificate, got {:?}",
            in_use_by(&router, case, &subject).await
        );
        // One profile is enough to hold the certificate, so the delete is still refused.
        let (status, shape) = delete_certificate(&router, &subject).await;
        assert_eq!(
            (status, shape.as_str()),
            (IN_USE_STATUS, IN_USE_SHAPE),
            "case {case:?}: the profile still signing with it must keep the certificate, got \
             {status} {shape:?}"
        );

        // With the last profile off it as well, nothing is using the certificate and the
        // delete goes through.
        let (status, answered) = match released {
            Released::Canceled => {
                signer(&router, "DELETE", "/signing-profiles/Kept_Profile", None).await
            }
            Released::Revoked => {
                signer(
                    &router,
                    "PUT",
                    "/signing-profiles/Kept_Profile/revoke",
                    Some(json!({
                        "profileVersion": kept_version,
                        "reason": "key-compromise",
                        "effectiveTime": 1_700_000_000,
                    })),
                )
                .await
            }
        };
        assert_eq!(
            status, 204,
            "case {case:?}: taking the last profile off the certificate must answer 204, got \
             {status} {answered}"
        );
        assert!(
            in_use_by(&router, case, &subject).await.is_empty(),
            "case {case:?}: expected no resource to be using the certificate, got {:?}",
            in_use_by(&router, case, &subject).await
        );
        assert_ne!(
            released_arn, kept_arn,
            "case {case:?}: the two profiles must be two resources"
        );
        let (status, shape) = delete_certificate(&router, &subject).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the freed certificate to delete, got {status} {shape:?}"
        );
    }
}
