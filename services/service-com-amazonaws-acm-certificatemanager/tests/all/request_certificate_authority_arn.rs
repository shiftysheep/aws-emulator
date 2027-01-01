// SPDX-License-Identifier: CC0-1.0

//! What `RequestCertificate` accepts as the private certificate authority that will issue
//! the certificate, over the wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`,
//! awsJson1_1).
//!
//! RULE under test: `CertificateAuthorityArn` is "the Amazon Resource Name (ARN) of the
//! private certificate authority (CA) that will be used to issue the certificate", of the
//! form `arn:aws:acm-pca:region:account:certificate-authority/12345678-1234-1234-1234-\
//! 123456789012` (`smithy_query(query="doc",
//! shape="com.amazonaws.acm#RequestCertificateRequest", member="CertificateAuthorityArn")`),
//! while the member's own `@pattern` admits any text in the Region position — the empty text
//! included — any run of digits as the account and any resource section at all. A value
//! inside those modelled constraints that still addresses no authority (no Region code, an
//! account that is not twelve digits, nothing of the `certificate-authority` type named under
//! it) is one there is no authority for the request to be a request TO, so it is refused
//! HTTP 400 `InvalidArnException` — the error this operation models for an ARN that "does not
//! refer to an existing resource" — with the requested ARN in the message, and nothing is
//! stored for it. A value that DOES address an authority is accepted, and the certificate
//! reports that authority.
//!
//! The member's own length bounds stay the member's: a value outside `@length 20..2048` is
//! refused by the request-validation stage as a constraint violation, not as a bad ARN, so
//! each published bound and one value past it is a row below too.
//!
//! Every call goes through [`MultiServiceRouter::dispatch`], the path the emulator serves
//! real traffic on, and every accepted request is read back through `DescribeCertificate`,
//! so a response the store does not back cannot pass.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{
    call, describe, error_code, error_message, list_all_arns, request_certificate, KEY_ALGORITHMS,
};

/// The everything-before-the-id of a private certificate authority ARN of the documented
/// form, used to build values at the member's published length bounds.
const CA_ARN_PREFIX: &str = "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/";

/// The key algorithm the accepted rows ask for: the authority a request names is what
/// decides the algorithms available to it, and an elliptic-curve pair is the cheapest one to
/// mint, so a suite about the ARN spends no time on key generation it is not testing.
const KEY_ALGORITHM: &str = "EC_prime256v1";

/// A private certificate authority ARN of the documented form whose id pads the value out to
/// `total` characters, which is how a row at one of the member's published length bounds is
/// written.
fn ca_arn_of_length(total: usize) -> String {
    let id_length = total - CA_ARN_PREFIX.len();
    format!("{CA_ARN_PREFIX}{}", "a".repeat(id_length))
}

/// Every certificate ARN the store holds, read through the listing that names every key
/// algorithm — the one filter that leaves none out.
async fn stored_arns(router: &MultiServiceRouter) -> Vec<String> {
    let mut arns =
        list_all_arns(router, &json!({ "Includes": { "keyTypes": KEY_ALGORITHMS } })).await;
    arns.sort();
    arns
}

/// RULE: a `CertificateAuthorityArn` inside the member's modelled constraints that addresses
/// no private certificate authority is refused `InvalidArnException`, naming the ARN the
/// request asked for, and leaves no certificate behind.
///
/// The rows span each field of an ARN that has to name something for an authority to be
/// addressed at all — the Region code, the account, the resource type and the id under it —
/// rather than only the shortest value the member admits.
#[tokio::test]
async fn a_certificate_authority_arn_naming_no_authority_is_refused() {
    // (what is wrong with it, the value)
    let rows: &[(&str, String)] = &[
        // The shortest value the member admits: no Region, a one-digit account and a
        // resource section naming no type at all.
        ("nothing of an authority but the service", "arn:a:acm-pca::0:xyz".to_string()),
        (
            "no Region code in the Region field",
            "arn:aws:acm-pca:not-a-region:000000000000:certificate-authority/ca".to_string(),
        ),
        (
            "a Region field with no number under its geography",
            "arn:aws:acm-pca:us-west:000000000000:certificate-authority/ca".to_string(),
        ),
        (
            "an empty Region field",
            "arn:aws:acm-pca::000000000000:certificate-authority/ca".to_string(),
        ),
        (
            "an account of eleven digits",
            "arn:aws:acm-pca:us-west-2:00000000000:certificate-authority/ca".to_string(),
        ),
        (
            "an account of thirteen digits",
            "arn:aws:acm-pca:us-west-2:0000000000000:certificate-authority/ca".to_string(),
        ),
        (
            "the authority type with nothing under it",
            "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority".to_string(),
        ),
        (
            "a resource section of another type",
            "arn:aws:acm-pca:us-west-2:000000000000:certificate/ca".to_string(),
        ),
        (
            "a value at the member's maximum length naming no authority",
            format!("arn:a:acm-pca::0:{}", "a".repeat(2048 - "arn:a:acm-pca::0:".len())),
        ),
    ];

    let router = crate::certificate_lifecycle::router();
    for (case, arn) in rows {
        let (status, response) = call(
            &router,
            "RequestCertificate",
            &json!({
                "DomainName": "authority.example.com",
                "KeyAlgorithm": KEY_ALGORITHM,
                "CertificateAuthorityArn": arn,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidArnException"),
            "case {case:?}: expected 400 InvalidArnException, got {status} {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("{arn} is not a valid ARN"),
            "case {case:?}: expected the requested ARN in the refusal, got {response}"
        );
    }

    assert_eq!(
        stored_arns(&router).await,
        Vec::<String>::new(),
        "a refused request must leave no certificate behind"
    );
}

/// RULE: a value that DOES address a private certificate authority is accepted, and the
/// certificate it creates reports that authority and the type a privately-issued certificate
/// carries.
///
/// The rows span what an authority ARN varies in — the partition, the Region, the account,
/// the shape of the id and a path under the authority — plus the member's published maximum
/// length, so the check reads the ARN's framing and not one recorded value.
#[tokio::test]
async fn a_certificate_authority_arn_naming_an_authority_is_accepted() {
    let rows: &[(&str, String)] = &[
        (
            "the documented form",
            "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/\
             12345678-1234-1234-1234-123456789012"
                .to_string(),
        ),
        (
            "another partition and Region",
            "arn:aws-us-gov:acm-pca:us-gov-west-1:111111111111:certificate-authority/\
             22222222-3333-4444-5555-666666666666"
                .to_string(),
        ),
        (
            "an id of another shape",
            "arn:aws:acm-pca:eu-west-1:222222222222:certificate-authority/ca-1".to_string(),
        ),
        (
            "a path under the authority",
            "arn:aws:acm-pca:ap-southeast-2:333333333333:certificate-authority/ca/certificate/01"
                .to_string(),
        ),
        (
            "a value at the member's maximum length",
            ca_arn_of_length(2048),
        ),
        (
            "a one-character partition and a one-character id",
            // The framing is what decides the value, so the narrowest spelling of every
            // field an authority ARN still names something in is accepted too.
            "arn:a:acm-pca:us-west-2:000000000000:certificate-authority/c".to_string(),
        ),
    ];

    for (case, arn) in rows {
        let router = crate::certificate_lifecycle::router();
        let certificate_arn = request_certificate(
            &router,
            &json!({
                "DomainName": "authority.example.com",
                "KeyAlgorithm": KEY_ALGORITHM,
                "CertificateAuthorityArn": arn,
            }),
        )
        .await;
        let detail = describe(&router, &certificate_arn).await;
        assert_eq!(
            detail["CertificateAuthorityArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the certificate to report the authority it named, got \
             {detail}"
        );
        assert_eq!(
            detail["Type"].as_str(),
            Some("PRIVATE"),
            "case {case:?}: a certificate an authority issues is PRIVATE, got {detail}"
        );
    }
}

/// RULE: the member's own length bounds stay the member's — a value outside `@length
/// 20..2048` is refused by the request-validation stage as a constraint violation rather
/// than as an ARN that addresses nothing, so the two refusals do not collapse into one.
#[tokio::test]
async fn a_value_outside_the_members_length_bounds_is_a_constraint_violation() {
    // (what the row is, the value): one character under the published minimum, and one
    // past the published maximum.
    let rows: &[(&str, String)] = &[
        ("one character under the minimum", "arn:a:acm-pca::0:xy".to_string()),
        ("one character past the maximum", ca_arn_of_length(2049)),
    ];

    let router = crate::certificate_lifecycle::router();
    for (case, arn) in rows {
        let (status, response) = call(
            &router,
            "RequestCertificate",
            &json!({
                "DomainName": "authority.example.com",
                "KeyAlgorithm": KEY_ALGORITHM,
                "CertificateAuthorityArn": arn,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {response}"
        );
        assert!(
            error_message(&response).contains("certificateAuthorityArn"),
            "case {case:?}: expected the refusal to name the member, got {response}"
        );
    }

    assert_eq!(
        stored_arns(&router).await,
        Vec::<String>::new(),
        "a refused request must leave no certificate behind"
    );
}
