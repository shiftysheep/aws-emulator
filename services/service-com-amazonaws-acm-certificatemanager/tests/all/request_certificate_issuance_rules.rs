// SPDX-License-Identifier: CC0-1.0

//! What `RequestCertificate` will ISSUE a certificate under, and what a read of such a
//! certificate reports, over the wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`,
//! awsJson1_1).
//!
//! RULES under test, each asserted over a table spanning what it generalises over:
//!
//! 1. ACM issues a REQUESTED public certificate under the key algorithms its own public
//!    authority offers — "algorithms supported for an ACM certificate request include:
//!    RSA_2048, EC_prime256v1, EC_secp384r1 … Other listed algorithms are for imported
//!    certificates only" (`smithy_query(query="doc",
//!    shape="com.amazonaws.acm#RequestCertificateRequest", member="KeyAlgorithm")`) — so a
//!    public request naming any other algorithm that member declares is refused 400
//!    `ValidationException` naming the algorithm and the scope it is not offered in, and
//!    nothing is stored for it.
//! 2. The authority a request NAMES is what decides the algorithms available to it: a
//!    request naming a private certificate authority is issued by that authority, whose own
//!    key family bounds it instead, and an Amazon N2 request is refused under that
//!    hierarchy's own sentence, naming the algorithm and the hierarchy the request paired.
//! 3. "ACM records all public certificates other than Amazon N2 certificates in a
//!    certificate transparency log" (`smithy_query(query="doc",
//!    shape="com.amazonaws.acm#CertificateOptions",
//!    member="CertificateTransparencyLoggingPreference")`), and "Amazon N2 certificates are
//!    not recorded in a certificate transparency log" (`$RootHierarchyType` doc): an
//!    Amazon N2 certificate reports the disabled preference whatever its request asked for,
//!    while a public one reports what it asked.
//! 4. A value outside an enum's value set is refused with that enum's set stated in the one
//!    order ACM states it, whichever member of whichever operation carried the value.
//!
//! Every call goes through [`MultiServiceRouter::dispatch`], the path the emulator serves
//! real traffic on, and every claim about a certificate is read back through
//! `DescribeCertificate` or `ListCertificates`, so a response the store does not back
//! cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{
    call, call_in_region, describe, error_code, error_message, list_all_arns, request_certificate,
    router, KEY_ALGORITHMS, PUBLICLY_REQUESTABLE_KEY_ALGORITHMS, REGION,
};

/// A private certificate authority ARN, which makes a request that names it the
/// authority's to answer.
const PRIVATE_CA_ARN: &str =
    "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/11111111-2222-3333-4444-555555555555";

/// Both `RootHierarchyType` values the model declares
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#RootHierarchyType")`).
const ROOT_HIERARCHY_TYPES: &[&str] = &["N2_AMAZON_MANAGED", "N2_SFG2_AMAZON_MANAGED"];

/// Every `ValidationMethod` the model declares, in DECLARATION order
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#ValidationMethod")`), which is
/// NOT the order ACM states the set in — the point of the ordering rule below.
const DECLARED_VALIDATION_METHODS: &[&str] = &["EMAIL", "DNS", "HTTP"];

/// The `ValidationMethod` value set as ACM STATES it when it refuses a value outside the
/// enum. Written out here rather than read from the service, so the order is not asserted
/// against itself.
const STATED_VALIDATION_METHOD_SET: &str = "[HTTP, DNS, EMAIL]";

/// The `KeyAlgorithm` ACM withholds PER ACCOUNT rather than per Region, whose refusal
/// therefore names the caller's account as the scope. Recorded behaviour, as the whole
/// sentence is; written out here rather than read from the service.
const ACCOUNT_SCOPED_KEY_ALGORITHMS: &[&str] = &["RSA_4096"];

/// The account every ARN this emulator mints carries, which is the caller's own.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The sentence ACM refuses a public request naming an algorithm it issues no requested
/// certificate under with: the algorithm and the scope it is withheld at, both taken from
/// the request.
fn unrequestable_message(key_algorithm: &str, region: &str) -> String {
    let scope = if ACCOUNT_SCOPED_KEY_ALGORITHMS.contains(&key_algorithm) {
        ACCOUNT
    } else {
        region
    };
    format!("Encryption Algorithm {key_algorithm} is not supported in {scope} region")
}

/// The sentence ACM refuses an Amazon N2 request naming an algorithm that hierarchy is not
/// issued under with: the algorithm and the hierarchy, both taken from the request.
fn n2_message(key_algorithm: &str, root_hierarchy_type: &str) -> String {
    format!(
        "Key algorithm {key_algorithm} is not supported for root hierarchy type \
         {root_hierarchy_type}."
    )
}

/// Every certificate ARN the store holds in [`REGION`], read through the listing that
/// names every key algorithm — the one filter that leaves none out, since a request
/// naming no `Includes` falls back to the documented default set.
async fn stored_arns(router: &MultiServiceRouter) -> Vec<String> {
    let mut arns = list_all_arns(router, &json!({ "Includes": { "keyTypes": KEY_ALGORITHMS } })).await;
    arns.sort();
    arns
}

/// RULE 1: a PUBLIC request is issued under the three algorithms an ACM certificate
/// request is documented as supporting; every other algorithm the member declares is for
/// imported certificates only and is refused, with the algorithm and the caller's own
/// scope in the sentence and no certificate left behind.
///
/// The rows span the whole modelled `KeyAlgorithm` enum — each of the three requestable
/// values and each of the four import-only ones — so the rule is read off the member's
/// value set rather than off the algorithms one recording happened to try.
#[tokio::test]
async fn a_public_request_is_issued_only_under_the_requestable_key_algorithms() {
    for algorithm in KEY_ALGORITHMS {
        let router = router();
        let domain = format!(
            "{}.requestable.example.com",
            algorithm.to_lowercase().replace('_', "-")
        );
        let body = json!({
            "DomainName": domain,
            "ValidationMethod": "DNS",
            "KeyAlgorithm": algorithm,
        });
        let (status, response) = call(&router, "RequestCertificate", &body).await;

        if PUBLICLY_REQUESTABLE_KEY_ALGORITHMS.contains(algorithm) {
            assert_eq!(
                status, 200,
                "case {algorithm}: a requestable algorithm must be issued under, got {status} \
                 {response}"
            );
            let arn = response["CertificateArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {algorithm}: no CertificateArn in {response}"))
                .to_string();
            assert_eq!(
                stored_arns(&router).await,
                vec![arn],
                "case {algorithm}: the issued certificate must be the one the store holds"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {algorithm}: an import-only algorithm must be refused, got {status} {response}"
        );
        assert_eq!(
            error_message(&response),
            unrequestable_message(algorithm, REGION),
            "case {algorithm}: expected the algorithm and the caller's scope in the refusal, \
             got {response}"
        );
        assert_eq!(
            stored_arns(&router).await,
            Vec::<String>::new(),
            "case {algorithm}: a refused request must leave no certificate behind"
        );
    }
}

/// RULE 1: the scope the sentence names is the scope the algorithm is WITHHELD at — the
/// caller's own account for an algorithm ACM withholds per account, and otherwise the
/// Region the caller signed for, so the same refused algorithm reads back under whichever
/// Region the request was made in.
#[tokio::test]
async fn the_refusal_names_the_scope_the_algorithm_is_withheld_at() {
    // The rows pair an import-only algorithm with a Region, so neither the algorithm nor
    // the scope can be a constant in the sentence.
    let rows: &[(&str, &str)] = &[
        ("RSA_4096", "us-west-2"),
        ("EC_secp521r1", "eu-west-1"),
        ("RSA_3072", "ap-southeast-2"),
        ("RSA_1024", "us-east-1"),
    ];

    let router = router();
    for (algorithm, region) in rows {
        let (status, response) = call_in_region(
            &router,
            region,
            "RequestCertificate",
            &json!({
                "DomainName": "scope.requestable.example.com",
                "ValidationMethod": "DNS",
                "KeyAlgorithm": algorithm,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {algorithm} in {region}: expected 400 ValidationException, got {status} \
             {response}"
        );
        assert_eq!(
            error_message(&response),
            unrequestable_message(algorithm, region),
            "case {algorithm} in {region}: expected the scope the algorithm is withheld at \
             in the refusal, got {response}"
        );
    }
}

/// RULE 2: the authority a request names decides the algorithms available to it — a
/// request naming a private certificate authority is answered by that authority, so an
/// algorithm ACM's own public authority does not offer still reaches a stored record,
/// read back through `DescribeCertificate`.
#[tokio::test]
async fn a_private_authority_issues_under_the_algorithms_the_public_one_does_not() {
    // (the algorithm, the X.509 descriptor the detail reports it as). The descriptors are
    // the literal catalog in [`crate::certificate_detail_projection`].
    let rows: &[&str] = &["RSA_3072", "RSA_4096", "EC_secp521r1"];

    let router = router();
    for algorithm in rows {
        let domain = format!(
            "{}.private.example.com",
            algorithm.to_lowercase().replace('_', "-")
        );
        let arn = request_certificate(
            &router,
            &json!({
                "DomainName": domain,
                "ValidationMethod": "DNS",
                "KeyAlgorithm": algorithm,
                "CertificateAuthorityArn": PRIVATE_CA_ARN,
            }),
        )
        .await;
        let detail = describe(&router, &arn).await;
        let (descriptor, _) = crate::certificate_detail_projection::algorithm_forms(Some(algorithm));
        assert_eq!(
            detail["KeyAlgorithm"].as_str(),
            Some(descriptor),
            "case {algorithm}: expected the private authority's certificate to carry \
             {descriptor}, got {detail}"
        );
    }
}

/// RULE 2: an Amazon N2 request naming an algorithm that hierarchy is not issued under is
/// refused under the hierarchy's own sentence, which states the algorithm and the
/// hierarchy the request PAIRED and nothing of the set either had to be drawn from — and
/// nothing is stored for it.
///
/// The rows pair every algorithm outside the N2 set with each root hierarchy, so a
/// sentence that interpolated one value and not the other fails them.
#[tokio::test]
async fn an_amazon_n2_request_states_the_algorithm_and_hierarchy_it_refuses() {
    // The algorithms "supported for an N2 certificate request" are RSA_2048,
    // EC_prime256v1 and EC_secp384r1 (`smithy_query(query="doc",
    // shape="com.amazonaws.acm#RequestCertificateRequest", member="RootHierarchyType")`),
    // so every other modelled value is one such a request is refused for.
    let outside: Vec<&&str> = KEY_ALGORITHMS
        .iter()
        .filter(|algorithm| !["RSA_2048", "EC_prime256v1", "EC_secp384r1"].contains(*algorithm))
        .collect();
    assert!(
        !outside.is_empty(),
        "the modelled enum must hold an algorithm outside the N2 set"
    );

    for root_hierarchy_type in ROOT_HIERARCHY_TYPES {
        for algorithm in &outside {
            let router = router();
            let case = format!("{root_hierarchy_type} with {algorithm}");
            let (status, response) = call(
                &router,
                "RequestCertificate",
                &json!({
                    "DomainName": "node.amazon-n2.example.com",
                    "ValidationMethod": "DNS",
                    "KeyAlgorithm": algorithm,
                    "RootHierarchyType": root_hierarchy_type,
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case}: expected 400 ValidationException, got {status} {response}"
            );
            assert_eq!(
                error_message(&response),
                n2_message(algorithm, root_hierarchy_type),
                "case {case}: expected the algorithm and the hierarchy in the refusal, got \
                 {response}"
            );
            assert_eq!(
                stored_arns(&router).await,
                Vec::<String>::new(),
                "case {case}: a refused request must leave no certificate behind"
            );
        }
    }
}

/// RULE 3: an Amazon N2 certificate is one ACM records in no certificate transparency
/// log, so the preference it reports is the disabled value whatever its request asked for
/// — while a public certificate reports the preference its own request named.
///
/// The rows span both root hierarchies, both preference values and a request naming no
/// `Options` at all, each beside the public control that asked for the same thing.
#[tokio::test]
async fn an_amazon_n2_certificate_reports_no_transparency_logging() {
    // (what the request asks for, the preference an Amazon N2 certificate then reports,
    // the preference a public certificate asking the same reports)
    let asked: &[(Option<&str>, &str, &str)] = &[
        (None, "DISABLED", "ENABLED"),
        (Some("ENABLED"), "DISABLED", "ENABLED"),
        (Some("DISABLED"), "DISABLED", "DISABLED"),
    ];

    for (preference, n2_reports, public_reports) in asked {
        for root_hierarchy_type in ROOT_HIERARCHY_TYPES {
            let router = router();
            let case = format!("{root_hierarchy_type} asking for {preference:?}");
            let mut body = json!({
                "DomainName": "logged.amazon-n2.example.com",
                "ValidationMethod": "DNS",
                "KeyAlgorithm": "RSA_2048",
                "RootHierarchyType": root_hierarchy_type,
            });
            if let Some(preference) = preference {
                body["Options"] =
                    json!({ "CertificateTransparencyLoggingPreference": preference });
            }
            let arn = request_certificate(&router, &body).await;
            let detail = describe(&router, &arn).await;
            assert_eq!(
                detail["Options"]["CertificateTransparencyLoggingPreference"].as_str(),
                Some(*n2_reports),
                "case {case}: an Amazon N2 certificate must report {n2_reports}, got {detail}"
            );
            // Export needs no opt-in for such a certificate, which is the neighbouring
            // member of the same structure: the override is the logging preference's own.
            assert_eq!(
                detail["Options"]["Export"].as_str(),
                Some("ENABLED"),
                "case {case}: an Amazon N2 certificate is export-enabled, got {detail}"
            );

            // The public control, asking for exactly the same thing: it reports what it
            // asked, so the override above is the Amazon N2 hierarchy's and not a
            // constant.
            let mut control = json!({
                "DomainName": "logged.public.example.com",
                "ValidationMethod": "DNS",
                "KeyAlgorithm": "RSA_2048",
            });
            if let Some(preference) = preference {
                control["Options"] =
                    json!({ "CertificateTransparencyLoggingPreference": preference });
            }
            let control_arn = request_certificate(&router, &control).await;
            let control_detail = describe(&router, &control_arn).await;
            assert_eq!(
                control_detail["Options"]["CertificateTransparencyLoggingPreference"].as_str(),
                Some(*public_reports),
                "case {case}: a public certificate must report {public_reports}, got \
                 {control_detail}"
            );
            assert_eq!(
                control_detail["Options"]["Export"].as_str(),
                Some("DISABLED"),
                "case {case}: export is an opt-in for a public certificate, got \
                 {control_detail}"
            );
        }
    }
}

/// RULE 4: a `ValidationMethod` outside the enum is refused with the set stated in ACM's
/// own order — which is neither the model's declaration order nor a sort of the values —
/// whichever member of whichever operation carried the value.
#[tokio::test]
async fn a_validation_method_outside_the_enum_states_the_set_in_acms_order() {
    // The rows span the members a `ValidationMethod` arrives at: the top-level member of
    // `RequestCertificate`, the one nested in its `Options`, and the metadata filter of
    // `SearchCertificates` — plus the forms a value outside the set arrives in.
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "the top-level member of RequestCertificate",
            "RequestCertificate",
            json!({ "DomainName": "method.example.com", "ValidationMethod": "PHONE" }),
            "validationMethod",
        ),
        (
            "the member nested in Options",
            "RequestCertificate",
            json!({
                "DomainName": "method.example.com",
                "ValidationMethod": "DNS",
                "Options": { "ValidationMethod": "PHONE" },
            }),
            "options.validationMethod",
        ),
        (
            "a value of the right shape in the wrong case",
            "RequestCertificate",
            json!({ "DomainName": "method.example.com", "ValidationMethod": "dns" }),
            "validationMethod",
        ),
        (
            "the metadata filter of SearchCertificates",
            "SearchCertificates",
            json!({
                "FilterStatement": {
                    "Filter": { "AcmCertificateMetadataFilter": { "ValidationMethod": "PHONE" } }
                }
            }),
            "validationMethod",
        ),
    ];

    let router = router();
    for (case, operation, body, path) in rows {
        let (status, response) = call(&router, operation, body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case}: expected 400 ValidationException, got {status} {response}"
        );
        let message = error_message(&response);
        assert!(
            message.contains(&format!(
                "Member must satisfy enum value set: {STATED_VALIDATION_METHOD_SET}"
            )),
            "case {case}: expected the set stated as {STATED_VALIDATION_METHOD_SET}, got \
             {message:?}"
        );
        assert!(
            message.contains(path),
            "case {case}: expected the refusal to name {path}, got {message:?}"
        );
        // The stated order holds exactly the declared values, so the ordering rule cannot
        // be satisfied by dropping or inventing one.
        for value in DECLARED_VALIDATION_METHODS {
            assert!(
                message.contains(value),
                "case {case}: expected the set to hold {value}, got {message:?}"
            );
        }
    }

    // Nothing of the refused requests reached the store.
    assert_eq!(
        stored_arns(&router).await,
        Vec::<String>::new(),
        "a refused request must leave no certificate behind"
    );
}
