// SPDX-License-Identifier: CC0-1.0

//! The Extended Key Usage profile a `RequestCertificate` may ask for, over the wire
//! (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: where the values a member really takes and the values this model's enum
//! declares disagree, the SERVICE's set is the contract — the member is held to that set, and
//! a value outside it is refused HTTP 400 `ValidationException` stating the whole accepted
//! set in the order ACM lists it. The `CertificateUsage` enum is one the on-disk model is
//! behind the wire on (it declares `CLIENT_AND_SERVER_AUTH` and `CLIENT_AUTH_ONLY`;
//! `smithy_query(query="shape", shape="com.amazonaws.acm#CertificateUsage")`), and
//! `KeyAlgorithm` is the other, so the rows below span both members rather than one.
//!
//! A profile is "the Extended Key Usage profile of the certificate"
//! (`smithy_query(query="doc", shape="com.amazonaws.acm#CertificateDetail",
//! member="CertificateUsage")`), and WHICH root hierarchy each profile is valid for is
//! documented per profile, so a value inside the accepted set is still held to that pairing:
//! being in the set a refusal states is not being a profile ACM issues a certificate under.
//!
//! Every call goes through the router's `dispatch`, the path the emulator serves
//! real traffic on, and every accepted request is read back through `DescribeCertificate`,
//! so a response the store does not back cannot pass.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{
    call, describe, error_code, error_message, request_certificate, router,
};

/// The `CertificateUsage` value set as ACM STATES it when it refuses a value outside the
/// enum: the two profiles the model declares beside the server-authentication profile it
/// does not, in ACM's own listing order. Recorded behaviour, written out here rather than
/// read from the service, so neither the membership nor the order is asserted against
/// itself.
const STATED_CERTIFICATE_USAGE_SET: &str =
    "[SERVER_AUTH_ONLY, CLIENT_AND_SERVER_AUTH, CLIENT_AUTH_ONLY]";

/// The `KeyAlgorithm` value set as ACM states it, on the same footing: the other member of
/// this operation whose accepted values the model is behind the wire on.
const STATED_KEY_ALGORITHM_SET: &str = "[RSA_1024, RSA_2048, ML_DSA_87, ML_DSA_65, ML_DSA_44, \
                                        EC_secp384r1, EC_prime256v1, EC_secp521r1, RSA_3072, \
                                        RSA_4096]";

/// Both `RootHierarchyType` values the model declares
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#RootHierarchyType")`).
const ROOT_HIERARCHY_TYPES: &[&str] = &["N2_AMAZON_MANAGED", "N2_SFG2_AMAZON_MANAGED"];

/// The profile the on-disk model does not declare, that the member's accepted set holds and
/// no root hierarchy is documented as valid for.
const SERVER_AUTH_ONLY: &str = "SERVER_AUTH_ONLY";

/// The whole refusal of a value outside the set stated for `path`.
fn value_set_refusal(path: &str, stated_set: &str) -> String {
    format!(
        "1 validation error detected: Value of the input at '{path}' failed to satisfy \
         constraint: Member must satisfy enum value set: {stated_set}"
    )
}

/// RULE: a value outside the set the service accepts is refused with that whole set stated in
/// ACM's order, whichever of this operation's members the model is behind the wire on carried
/// it — and nothing is stored for the refused request.
///
/// The rows span both such members and the forms an out-of-set value arrives in: a value of
/// another enum, a value of the right shape in the wrong case, and the empty text.
#[tokio::test]
async fn a_value_outside_the_accepted_set_states_that_whole_set() {
    // (what the row is, the member path the refusal names, the body, the set it states)
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "a usage profile of no enum at all",
            "certificateUsage",
            json!({ "DomainName": "usage.example.com", "CertificateUsage": "SERVER_AUTH" }),
            STATED_CERTIFICATE_USAGE_SET,
        ),
        (
            "a usage profile of the right shape in the wrong case",
            "certificateUsage",
            json!({ "DomainName": "usage.example.com", "CertificateUsage": "client_auth_only" }),
            STATED_CERTIFICATE_USAGE_SET,
        ),
        (
            "an empty usage profile",
            "certificateUsage",
            json!({ "DomainName": "usage.example.com", "CertificateUsage": "" }),
            STATED_CERTIFICATE_USAGE_SET,
        ),
        (
            "a usage profile named beside a root hierarchy",
            "certificateUsage",
            json!({
                "DomainName": "usage.example.com",
                "ValidationMethod": "DNS",
                "RootHierarchyType": "N2_AMAZON_MANAGED",
                "CertificateUsage": "BOTH",
            }),
            STATED_CERTIFICATE_USAGE_SET,
        ),
        (
            "a key algorithm outside the accepted set",
            "keyAlgorithm",
            json!({ "DomainName": "usage.example.com", "KeyAlgorithm": "RSA_8192" }),
            STATED_KEY_ALGORITHM_SET,
        ),
    ];

    let router = router();
    for (case, path, body, stated_set) in rows {
        let (status, response) = call(&router, "RequestCertificate", body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {response}"
        );
        assert_eq!(
            error_message(&response),
            value_set_refusal(path, stated_set),
            "case {case:?}: expected the accepted set stated in ACM's order, got {response}"
        );
    }

    let (status, listed) = call(&router, "ListCertificates", &json!({})).await;
    assert_eq!(
        status, 200,
        "ListCertificates must succeed, got {status} {listed}"
    );
    assert_eq!(
        listed["CertificateSummaryList"].as_array().map(Vec::len),
        Some(0),
        "a refused request must leave no certificate behind, got {listed}"
    );
}

/// RULE: every profile ACM ISSUES under a root hierarchy is accepted there, and the
/// certificate records the profile its request named, read back through
/// `DescribeCertificate`.
///
/// The rows pair each issued profile with the root hierarchies it is documented as valid for,
/// so the acceptance is the PAIRING's and not one value's.
#[tokio::test]
async fn every_issued_usage_profile_is_recorded_on_the_certificate() {
    // (the profile, the root hierarchies it is documented as valid for):
    // "CLIENT_AND_SERVER_AUTH … valid for both N2 root hierarchy types. CLIENT_AUTH_ONLY …
    // valid only for N2_AMAZON_MANAGED" (`smithy_query(query="doc",
    // shape="com.amazonaws.acm#RequestCertificateRequest", member="CertificateUsage")`).
    let rows: &[(&str, &[&str])] = &[
        ("CLIENT_AND_SERVER_AUTH", ROOT_HIERARCHY_TYPES),
        ("CLIENT_AUTH_ONLY", &["N2_AMAZON_MANAGED"]),
    ];

    for (profile, hierarchies) in rows {
        for hierarchy in *hierarchies {
            let router = router();
            let case = format!("{profile} under {hierarchy}");
            let arn = request_certificate(
                &router,
                &json!({
                    "DomainName": "profile.amazon-n2.example.com",
                    "ValidationMethod": "DNS",
                    "KeyAlgorithm": "EC_prime256v1",
                    "RootHierarchyType": hierarchy,
                    "CertificateUsage": profile,
                }),
            )
            .await;
            let detail = describe(&router, &arn).await;
            assert_eq!(
                detail["CertificateUsage"].as_str(),
                Some(*profile),
                "case {case}: expected the requested profile on the record, got {detail}"
            );
            assert_eq!(
                detail["RootHierarchyType"].as_str(),
                Some(*hierarchy),
                "case {case}: expected the requested root hierarchy on the record, got {detail}"
            );
        }
    }
}

/// RULE: a profile INSIDE the accepted set is still held to the hierarchies it is documented
/// as valid for, so a pairing ACM issues nothing under is refused for that pairing — stating
/// the two values the request named, not the set either was drawn from.
///
/// The rows span a profile valid for only one of the two hierarchies, a profile no hierarchy
/// is documented for (named under each hierarchy in turn), and a profile named with no
/// hierarchy at all.
#[tokio::test]
async fn an_accepted_profile_is_still_held_to_its_pairing_rules() {
    // (what the row is, the body, the sentence it is refused with)
    let mut rows: Vec<(String, Value, String)> = vec![
        (
            "the server-auth profile with no root hierarchy".to_string(),
            json!({ "DomainName": "pairing.example.com", "CertificateUsage": SERVER_AUTH_ONLY }),
            format!("Certificate usage {SERVER_AUTH_ONLY} requires an N2 root hierarchy type."),
        ),
        (
            "the client-auth profile under the cross-signed root".to_string(),
            json!({
                "DomainName": "pairing.example.com",
                "ValidationMethod": "DNS",
                "RootHierarchyType": "N2_SFG2_AMAZON_MANAGED",
                "CertificateUsage": "CLIENT_AUTH_ONLY",
            }),
            "Certificate usage CLIENT_AUTH_ONLY is not supported for root hierarchy type \
             N2_SFG2_AMAZON_MANAGED."
                .to_string(),
        ),
    ];
    // The profile the member admits and no root hierarchy is documented for: refused under
    // EITHER hierarchy, so the rule is the pairing table's and not one hierarchy's.
    for hierarchy in ROOT_HIERARCHY_TYPES {
        rows.push((
            format!("the server-auth profile under {hierarchy}"),
            json!({
                "DomainName": "pairing.example.com",
                "ValidationMethod": "DNS",
                "RootHierarchyType": hierarchy,
                "CertificateUsage": SERVER_AUTH_ONLY,
            }),
            format!(
                "Certificate usage {SERVER_AUTH_ONLY} is not supported for root hierarchy type \
                 {hierarchy}."
            ),
        ));
    }

    let router = router();
    for (case, body, expected) in &rows {
        let (status, response) = call(&router, "RequestCertificate", body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {response}"
        );
        assert_eq!(
            &error_message(&response),
            expected,
            "case {case:?}: expected the pairing the request asked for in the refusal, got \
             {response}"
        );
    }

    let (status, listed) = call(&router, "ListCertificates", &json!({})).await;
    assert_eq!(
        status, 200,
        "ListCertificates must succeed, got {status} {listed}"
    );
    assert_eq!(
        listed["CertificateSummaryList"].as_array().map(Vec::len),
        Some(0),
        "a refused request must leave no certificate behind, got {listed}"
    );
}
