// SPDX-License-Identifier: CC0-1.0

//! The key-algorithm surface of ACM: which `KeyAlgorithm` values the service accepts,
//! what it states when it refuses one outside that set, and the signature algorithm a
//! certificate of each accepted value is reported as signed with.
//!
//! Four rules are under test, each over a TABLE rather than one recorded request:
//!
//! 1. Every value of the set the SERVICE accepts is taken at every member targeting that
//!    enum — the `Includes.keyTypes` filter of `ListCertificates`, the `KeyAlgorithm` of
//!    `RequestCertificate` and the X.509 key-algorithm filter of `SearchCertificates` —
//!    and is FILTERED or issued on rather than refused for being outside the set, the
//!    authority a request names being what decides which algorithms it may be issued
//!    under. That set is wider than the on-disk `com.amazonaws.acm#KeyAlgorithm` enum,
//!    which carries none of the post-quantum parameter sets.
//! 2. A value outside the set is refused 400 `ValidationException` naming the position
//!    that failed and stating the whole accepted set in the order ACM states it, with
//!    nothing of the value that arrived there — as the member's own requirement where the
//!    value sat on a member, and nested in the element constraint set (ending with the
//!    requirement that an element is never null) where it sat in a list.
//! 3. A certificate requested with an accepted algorithm reads back through
//!    `DescribeCertificate` under that algorithm's X.509 descriptor, and the
//!    `keyTypes` filter selects it by the enum spelling it was requested with.
//! 4. `SignatureAlgorithm` reports the digest the key is PAIRED with: SHA-256 with an RSA
//!    key of any size, and with an elliptic-curve key the digest of that curve's own
//!    strength — so a P-384 certificate is not reported as signed with SHA-256.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, the path the emulator serves
//! real traffic on, and every read is a read-back of what a write stored.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{
    call, describe, error_code, error_message, list_all_arns, request_body_under,
    request_certificate, router,
};

/// Every `KeyAlgorithm` ACM accepts, in the order it states the set in when it refuses a
/// value outside it.
///
/// The SERVICE's set and the SERVICE's order, both taken from ACM's own refusal of a value
/// outside it: the on-disk enum
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#KeyAlgorithm")`) declares only
/// `RSA_1024`, `RSA_2048`, `RSA_3072`, `RSA_4096`, `EC_prime256v1`, `EC_secp384r1` and
/// `EC_secp521r1`, so the three ML-DSA parameter sets here are values the model is behind
/// the wire on, and the order is neither that declaration order nor a sort of the values.
const STATED_KEY_ALGORITHMS: &[&str] = &[
    "RSA_1024",
    "RSA_2048",
    "ML_DSA_87",
    "ML_DSA_65",
    "ML_DSA_44",
    "EC_secp384r1",
    "EC_prime256v1",
    "EC_secp521r1",
    "RSA_3072",
    "RSA_4096",
];

/// Where a `KeyAlgorithm` value can arrive, as the three input positions that take one:
/// what the case is, a body builder taking the value, the operation, the member path a
/// clause names and whether the value sits IN A LIST (so its clause is the element
/// constraint set) or on a member of its own.
struct Position {
    what: &'static str,
    operation: &'static str,
    body: fn(&str) -> Value,
    path: &'static str,
    in_a_list: bool,
}
/// The three positions a `KeyAlgorithm` value arrives at.
fn positions() -> Vec<Position> {
    vec![
        Position {
            what: "the keyTypes filter of ListCertificates",
            operation: "ListCertificates",
            body: |value| json!({ "Includes": { "keyTypes": [value] } }),
            path: "includes.keyTypes",
            in_a_list: true,
        },
        Position {
            what: "the KeyAlgorithm of RequestCertificate",
            operation: "RequestCertificate",
            body: |value| {
                // The authority that issues a certificate under the value is the one the
                // body names ([`crate::certificate_lifecycle::request_body_under`]): the
                // position takes every accepted value, while which authority issues under
                // which algorithm is the neighbouring rule.
                request_body_under("algorithm.member.example.com", value)
            },
            path: "keyAlgorithm",
            in_a_list: false,
        },
        Position {
            what: "the X.509 key-algorithm filter of SearchCertificates",
            operation: "SearchCertificates",
            body: |value| {
                json!({
                    "FilterStatement": { "Filter": { "X509AttributeFilter": { "KeyAlgorithm": value } } }
                })
            },
            path: "filterStatement.filter.x509AttributeFilter.keyAlgorithm",
            in_a_list: false,
        },
    ]
}

/// The whole message a refusal at `position` must answer with.
fn expected_message(position: &Position) -> String {
    let set = STATED_KEY_ALGORITHMS.join(", ");
    let requirement = if position.in_a_list {
        format!(
            "Member must satisfy constraint: [Member must satisfy enum value set: [{set}], \
             Member must not be null]"
        )
    } else {
        format!("Member must satisfy enum value set: [{set}]")
    };
    format!(
        "1 validation error detected: Value of the input at '{}' failed to satisfy constraint: \
         {requirement}",
        position.path
    )
}

/// RULE: every value of the set the service accepts is taken at every position a
/// `KeyAlgorithm` arrives at, including the post-quantum parameter sets the on-disk enum
/// does not declare — the call is served rather than refused for the value being outside
/// the set.
#[tokio::test]
async fn every_accepted_key_algorithm_is_taken_at_every_position() {
    let router = router();

    for position in positions() {
        for algorithm in STATED_KEY_ALGORITHMS {
            let body = (position.body)(algorithm);
            let (status, response) = call(&router, position.operation, &body).await;
            assert_eq!(
                status, 200,
                "case {:?} with {algorithm}: expected HTTP 200, got {status} {response}",
                position.what
            );
        }
    }

    // And the whole set at once, which is how a client enumerates certificates of every
    // algorithm: a well-formed page rather than a refusal.
    let (status, response) = call(
        &router,
        "ListCertificates",
        &json!({ "Includes": { "keyTypes": STATED_KEY_ALGORITHMS } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the whole accepted set as one keyTypes filter: expected HTTP 200, got {status} \
         {response}"
    );
    assert!(
        response["CertificateSummaryList"].is_array(),
        "case the whole accepted set as one keyTypes filter: expected a CertificateSummaryList, \
         got {response}"
    );
}

/// RULE: a value outside the accepted set is refused 400 `ValidationException` naming the
/// position that failed and stating the whole accepted set in ACM's order — the member's
/// own requirement on a member, the element constraint set in a list — and echoing nothing
/// of the value that arrived.
#[tokio::test]
async fn a_value_outside_the_accepted_set_states_the_whole_set() {
    // The rows span the forms a value outside the set arrives in: a legal value in the
    // wrong case, the descriptor spelling a read projection reports, a size and a
    // parameter set no value names, a value of another enum of this service, and the
    // empty string.
    let outside: &[&str] = &[
        "rsa_2048",
        "RSA-2048",
        "RSA_8192",
        "ML_DSA_99",
        "CLOUDFRONT",
        "",
    ];
    let router = router();

    for position in positions() {
        for value in outside {
            let body = (position.body)(value);
            let (status, response) = call(&router, position.operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {:?} with {value:?}: expected 400 ValidationException, got {status} \
                 {response}",
                position.what
            );
            let stated = error_message(&response);
            assert_eq!(
                stated,
                expected_message(&position),
                "case {:?} with {value:?}: expected the stated value set, got {stated:?}",
                position.what
            );
            assert!(
                value.is_empty() || !stated.contains(value),
                "case {:?}: the submitted value {value:?} must not be echoed, got {stated:?}",
                position.what
            );
        }
    }
}

/// One issuance row: the `KeyAlgorithm` to request, the X.509 descriptor the detail must
/// report it as, and the `SignatureAlgorithm` the certificate must be reported as signed
/// with (`None` for an algorithm this service signs nothing with, which reports an absent
/// member rather than a wrong one).
const ISSUANCE_FORMS: &[(&str, &str, Option<&str>)] = &[
    ("RSA_2048", "RSA-2048", Some("SHA256WITHRSA")),
    ("EC_prime256v1", "EC-prime256v1", Some("SHA256WITHECDSA")),
    ("EC_secp384r1", "EC-secp384r1", Some("SHA384WITHECDSA")),
    ("EC_secp521r1", "EC-secp521r1", Some("SHA512WITHECDSA")),
    ("ML_DSA_44", "ML-DSA-44", None),
];

/// RULE: a certificate requested with an accepted algorithm is stored under it — the
/// detail reports the X.509 descriptor of that algorithm, the `keyTypes` filter selects
/// the certificate by the enum spelling it was requested with and not by another — and
/// its `SignatureAlgorithm` is the digest that key is paired with: SHA-256 with RSA, and
/// with an elliptic-curve key the digest of that curve's own strength.
#[tokio::test]
async fn an_issued_certificate_reports_the_digest_its_key_is_paired_with() {
    let router = router();

    for (algorithm, descriptor, signature) in ISSUANCE_FORMS {
        let domain = format!("{}.paired.example.com", descriptor.to_lowercase());
        let arn = request_certificate(&router, &request_body_under(&domain, algorithm)).await;

        let detail = describe(&router, &arn).await;
        assert_eq!(
            detail["KeyAlgorithm"].as_str(),
            Some(*descriptor),
            "case {algorithm}: expected KeyAlgorithm {descriptor}, got {detail}"
        );
        assert_eq!(
            detail["SignatureAlgorithm"].as_str(),
            *signature,
            "case {algorithm}: expected SignatureAlgorithm {signature:?}, got {detail}"
        );

        // The stored value the filter selects on is the enum spelling the request was
        // written in, so the certificate is listed under its own algorithm and under no
        // other.
        let listed = list_all_arns(
            &router,
            &json!({ "Includes": { "keyTypes": [algorithm] } }),
        )
        .await;
        assert!(
            listed.contains(&arn),
            "case {algorithm}: expected {arn} among the certificates filtered by its own \
             algorithm, got {listed:?}"
        );
        let other = other_algorithm(algorithm);
        let listed = list_all_arns(&router, &json!({ "Includes": { "keyTypes": [other] } })).await;
        assert!(
            !listed.contains(&arn),
            "case {algorithm}: {arn} must not be listed under {other}, got {listed:?}"
        );
    }
}

/// An accepted algorithm that is not `algorithm`, for the exclusion half of the filter
/// assertion.
fn other_algorithm(algorithm: &str) -> &'static str {
    STATED_KEY_ALGORITHMS
        .iter()
        .find(|accepted| **accepted != algorithm)
        .copied()
        .unwrap_or_else(|| panic!("case {algorithm}: the accepted set holds no other algorithm"))
}

/// Every certificate ARN the store holds, read through the listing that names the whole
/// accepted set — the one filter that leaves no algorithm out.
async fn all_arns(router: &MultiServiceRouter) -> Vec<String> {
    list_all_arns(
        router,
        &json!({ "Includes": { "keyTypes": STATED_KEY_ALGORITHMS } }),
    )
    .await
}

/// RULE: a `keyTypes` filter naming only algorithms no certificate carries answers a
/// well-formed EMPTY page rather than a refusal, while the store still holds the
/// certificates another filter reports.
#[tokio::test]
async fn a_filter_no_certificate_matches_answers_an_empty_page() {
    let router = router();
    let arn = request_certificate(
        &router,
        &json!({
            "DomainName": "empty.page.example.com",
            "ValidationMethod": "DNS",
            "KeyAlgorithm": "EC_prime256v1",
        }),
    )
    .await;

    let (status, response) = call(
        &router,
        "ListCertificates",
        &json!({ "Includes": { "keyTypes": ["ML_DSA_44", "ML_DSA_65", "ML_DSA_87"] } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a post-quantum keyTypes filter: expected HTTP 200, got {status} {response}"
    );
    assert_eq!(
        response["CertificateSummaryList"].as_array(),
        Some(&Vec::new()),
        "case a post-quantum keyTypes filter: expected an empty CertificateSummaryList, got \
         {response}"
    );
    assert!(
        all_arns(&router).await.contains(&arn),
        "case a post-quantum keyTypes filter: the store must still hold {arn}"
    );
}
