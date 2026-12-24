// SPDX-License-Identifier: CC0-1.0

//! The domain-name grammar ACM enforces, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE: a string member is a requirement on every request, whatever regular-expression
//! constructs it is spelled with — a value outside the grammar ACM holds that member to is
//! refused `400 ValidationException` with the constraint clause naming that position and the
//! expression the whole value must satisfy, and one inside it is served and persisted.
//!
//! Both domain-name shapes of this model spell a label with a NEGATIVE LOOKAHEAD, so the
//! certificate surface's requirement is the interesting case: the framework's constraint walk
//! compiles a `@pattern` with an engine that has no look-around and treats an expression it
//! cannot compile as matching, so without the service applying it itself every name outside
//! that grammar would be served as though it were inside it.
//!
//! The CERTIFICATE surface's names are held to the expression its shape declares, read off
//! the MODEL this crate ships beside — the expression, and the positions that target the
//! shape declaring it — so those rows assert the rule rather than a copy of the answer. The
//! ACME surface's domain name is held to ACM's GENERAL domain-name grammar
//! ([`APPLIED_ACME_DOMAIN_NAME_EXPRESSION`]), which the published model narrows at that
//! member, so its rows state that grammar instead. They span:
//!
//! * the text classes the grammar excludes (an underscore, upper case where the shape is
//!   lower-case only, a non-ASCII character, a label opening or closing with a hyphen, a
//!   wildcard label in a position the shape does not admit) and the label bounds it states
//!   (a label at 63 characters and one past it, a name of one label, a name closing with the
//!   root's empty label) — each decided by the grammar the surface in question applies;
//! * both layers this service words a refusal in — the ACME surface, whose clause quotes the
//!   value as submitted, and the certificate surface, whose clause states the position alone
//!   — and therefore both shapes, since each surface declares its own;
//! * a request whose ONLY fault is the expression, and one that breaks a `@length` bound with
//!   it, which states both requirements;
//! * the positions a name arrives at on one request: the member itself, an element of a
//!   collection of them, and a member reached through such an element.
//!
//! Every accepted row is read back through a DIFFERENT operation than the write, and every
//! refused row is checked to have left nothing behind.

use serde_json::{json, Value};

use crate::acme_domain_validation_lifecycle::{
    create_validation, describe_validation, HOSTED_ZONE_ID,
};
use crate::certificate_lifecycle::{
    call, describe, error_code, error_message, list_all_arns, request_certificate, router,
};
use crate::resource_tagging::create_endpoint;

/// The model snapshot this crate is generated from, embedded at compile time: the expression
/// each row is asserted against is read off it rather than copied here.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-acm-certificatemanager.json"
));

/// How the Smithy AST spells the `@pattern` trait.
const PATTERN_TRAIT: &str = "smithy.api#pattern";

/// The `@pattern` the shape `shape` declares, read off the model snapshot.
fn declared_pattern(shape: &str) -> String {
    let model: Value = serde_json::from_str(MODEL).expect("the model snapshot parses as JSON");
    model["shapes"][shape]["traits"][PATTERN_TRAIT]
        .as_str()
        .unwrap_or_else(|| panic!("the model must declare a @pattern on {shape}"))
        .to_string()
}

/// The shape every domain-name position of one operation's input targets, read off the
/// model: `(operation, member) -> shape id`, with a member reached through a structure named
/// by its own shape.
fn target_shape(shape: &str, member: &str) -> String {
    let model: Value = serde_json::from_str(MODEL).expect("the model snapshot parses as JSON");
    model["shapes"][shape]["members"][member]["target"]
        .as_str()
        .unwrap_or_else(|| panic!("the model must declare {shape}${member}"))
        .to_string()
}

/// ACM's GENERAL domain-name grammar: the expression its validator holds a domain name of
/// the ACME surface to, and the one a refusal of that member quotes — labels of lower-case
/// letters and digits that may carry interior hyphens, joined by dots, with no bound on a
/// label's length and no second label required.
///
/// Stated here rather than read off the model: the published model narrows that member to an
/// ACME-specific expression, so the grammar the service applies is the answer this suite
/// asserts rather than something it reads from the same place the code reads it.
pub(crate) const APPLIED_ACME_DOMAIN_NAME_EXPRESSION: &str =
    r"^([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)*[a-z0-9]([a-z0-9-]*[a-z0-9])?$";

/// The clause a refusal of the position `path` states, in the layer that QUOTES the value
/// the request carried there (this service's ACME operations).
fn quoting_clause(path: &str, submitted: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at '{path}' failed to satisfy \
         constraint: {}",
        requirement(expression)
    )
}

/// The clause a refusal of the position `path` states, in the layer that states the POSITION
/// alone (this service's certificate operations).
fn withholding_clause(path: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value of the input at '{path}' failed to satisfy \
         constraint: {}",
        requirement(expression)
    )
}

/// The requirement half of such a clause: the expression the WHOLE value must satisfy, which
/// is not the expression the model declares — a `@pattern` is a find, so the anchors a model
/// writes to make the match total are not part of what a caller has to satisfy.
fn requirement(expression: &str) -> String {
    format!(
        "Member must satisfy regular expression pattern: {}",
        service_common::validation::whole_value_expression(expression)
    )
}

/// One row: what it exercises, the domain name, and whether the grammar admits it.
type NameCase = (&'static str, String, bool);

/// The names the ACME surface's applied grammar ([`APPLIED_ACME_DOMAIN_NAME_EXPRESSION`],
/// lower case, no wildcard) is driven over.
fn acme_names() -> Vec<NameCase> {
    vec![
        ("an apex domain", "example.com".to_string(), true),
        (
            "a deep subdomain",
            "a.b.c.deep.example.com".to_string(),
            true,
        ),
        (
            "a punycode label",
            "xn--80ak6aa92e.xn--p1ai".to_string(),
            true,
        ),
        (
            "a label carrying an interior hyphen and digits",
            "web-01.example.com".to_string(),
            true,
        ),
        (
            "a label of 63 characters, the longest the published expression admits",
            format!("{}.example.com", "a".repeat(63)),
            true,
        ),
        (
            "a label of 64 characters, which the applied grammar bounds no label at",
            format!("{}.example.com", "a".repeat(64)),
            true,
        ),
        (
            "a final label of one character",
            "short.c".to_string(),
            true,
        ),
        (
            "a domain name carrying an underscore",
            "invalid_domain_name.example.com".to_string(),
            false,
        ),
        (
            "a domain name with upper-case labels",
            "Upper.Example.COM".to_string(),
            false,
        ),
        (
            "a domain name carrying an emoji, Unicode category So",
            "status-\u{2705}.example.com".to_string(),
            false,
        ),
        (
            "a label opening with a hyphen",
            "-leading.example.com".to_string(),
            false,
        ),
        (
            "a label closing with a hyphen",
            "trailing-.example.com".to_string(),
            false,
        ),
        (
            "a single label, with no dot at all, which the applied grammar admits",
            "localhost".to_string(),
            true,
        ),
        (
            "a name closing with the root's empty label",
            "example.com.".to_string(),
            false,
        ),
        (
            "a wildcard label, which this grammar does not admit",
            "*.example.com".to_string(),
            false,
        ),
    ]
}

/// The names the certificate surface's shape (`com.amazonaws.acm#DomainNameString`, either
/// case, a leading wildcard label admitted) is driven over.
fn certificate_names() -> Vec<NameCase> {
    vec![
        ("an apex domain", "example.com".to_string(), true),
        (
            "an upper-case name, which this shape admits",
            "Upper.Example.COM".to_string(),
            true,
        ),
        (
            "a leading wildcard label",
            "*.wild.example.com".to_string(),
            true,
        ),
        (
            // The label bound is exercised at the SUBJECT ALTERNATIVE NAME position below:
            // a name carrying a label of the 63 characters the expression admits is longer
            // than the 64 octets a certificate's COMMON NAME may be, which is the tighter
            // bound `RequestCertificateRequest$DomainName` documents, so this position
            // cannot carry one. A label PAST that bound is still a row, because the
            // grammar is checked ahead of it.
            "a label one character longer than the expression admits",
            format!("{}.example.com", "a".repeat(64)),
            false,
        ),
        (
            "a domain name carrying an underscore",
            "invalid_domain_name.example.com".to_string(),
            false,
        ),
        (
            "a domain name carrying an emoji, Unicode category So",
            "status-\u{2705}.example.com".to_string(),
            false,
        ),
        (
            "a label opening with the hyphen the lookahead excludes",
            "-leading.example.com".to_string(),
            false,
        ),
        (
            "a wildcard in a position the shape does not admit",
            "sub.*.example.com".to_string(),
            false,
        ),
        (
            "a single label, with no dot at all",
            "localhost".to_string(),
            false,
        ),
        (
            "a name closing with the root's empty label",
            "example.com.".to_string(),
            false,
        ),
    ]
}

/// RULE on the ACME surface: `CreateAcmeDomainValidation` serves a `DomainName` inside the
/// grammar ACM applies to it and refuses one outside it with the clause that layer words —
/// the position and the value as submitted — leaving no validation behind.
#[tokio::test]
async fn an_acme_domain_name_is_held_to_the_grammar_acm_applies_to_it() {
    let expression = APPLIED_ACME_DOMAIN_NAME_EXPRESSION.to_string();
    let router = router();
    let endpoint = create_endpoint(&router, "the domain grammar").await;

    for (what, domain, admitted) in acme_names() {
        let body = json!({
            "AcmeEndpointArn": endpoint,
            "DomainName": domain,
            "PrevalidationOptions": { "DnsPrevalidation": { "HostedZoneId": HOSTED_ZONE_ID } },
        });
        if admitted {
            let arn = create_validation(&router, what, &body).await;
            let stored = describe_validation(&router, what, &arn).await;
            assert_eq!(
                stored["DomainName"].as_str(),
                Some(domain.as_str()),
                "case {what:?}: the stored validation must carry the name as submitted, got \
                 {stored}"
            );
            continue;
        }
        let (status, response) = call(&router, "CreateAcmeDomainValidation", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: a name outside the grammar must be refused, got {status} {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated,
            quoting_clause("domainName", &domain, &expression),
            "case {what:?}: expected the ACME layer's constraint clause, got {stated:?}"
        );
    }

    // Nothing the refusals named was created: the endpoint holds exactly the names the
    // grammar admits, read through the listing operation.
    let (status, listed) = call(
        &router,
        "ListAcmeDomainValidations",
        &json!({ "AcmeEndpointArn": endpoint }),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListAcmeDomainValidations({endpoint}) must succeed, got {status} {listed}"
    );
    let held: Vec<&str> = listed["AcmeDomainValidations"]
        .as_array()
        .unwrap_or_else(|| panic!("no AcmeDomainValidations in {listed}"))
        .iter()
        .filter_map(|validation| validation["DomainName"].as_str())
        .collect();
    let admitted: Vec<String> = acme_names()
        .into_iter()
        .filter(|(_, _, admitted)| *admitted)
        .map(|(_, domain, _)| domain)
        .collect();
    assert_eq!(
        held.len(),
        admitted.len(),
        "the endpoint must hold one validation per admitted name and none for the rest, got \
         {held:?} against {admitted:?}"
    );
    for name in &admitted {
        assert!(
            held.contains(&name.as_str()),
            "the endpoint must hold the admitted name {name:?}, got {held:?}"
        );
    }
}

/// RULE on the certificate surface: `RequestCertificate` serves a `DomainName` inside the
/// grammar its shape declares and refuses one outside it with the clause THAT layer words —
/// the position alone, with nothing of the value — leaving no certificate behind.
#[tokio::test]
async fn a_certificate_domain_name_is_held_to_the_grammar_its_shape_declares() {
    let expression = declared_pattern("com.amazonaws.acm#DomainNameString");

    for (what, domain, admitted) in certificate_names() {
        // A router per row, so the store a refusal must leave empty is this row's own.
        let router = router();
        let body = json!({ "DomainName": domain, "ValidationMethod": "DNS" });
        if admitted {
            let arn = request_certificate(&router, &body).await;
            let detail = describe(&router, &arn).await;
            assert_eq!(
                detail["DomainName"].as_str(),
                Some(domain.as_str()),
                "case {what:?}: the stored certificate must carry the name as submitted, got \
                 {detail}"
            );
            continue;
        }
        let (status, response) = call(&router, "RequestCertificate", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: a name outside the grammar must be refused, got {status} {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated,
            withholding_clause("domainName", &expression),
            "case {what:?}: expected the certificate layer's constraint clause, got {stated:?}"
        );
        assert!(
            !stated.contains(domain.as_str()),
            "case {what:?}: that layer states no part of the submitted value, got {stated:?}"
        );
        let stored = list_all_arns(&router, &json!({})).await;
        assert!(
            stored.is_empty(),
            "case {what:?}: a refused request must create no certificate, found {stored:?}"
        );
    }
}

/// RULE at the OTHER positions one request carries a domain name at: an element of a
/// collection of them, and a member reached through such an element, are held to the same
/// grammar — every one of them targets the shape that declares it.
///
/// The clause of a collection ELEMENT is stated at the collection, with the element shape's
/// whole constraint set, which is how this service states any element's refusal; the clause
/// of a member reached through one names that member's own path.
#[tokio::test]
async fn every_position_a_certificate_request_names_a_domain_at_is_held_to_it() {
    // Each of these positions targets `DomainNameString`, which is what makes one grammar
    // theirs: read off the model, so a model that retargets one of them fails here.
    for (shape, member) in [
        ("com.amazonaws.acm#RequestCertificateRequest", "DomainName"),
        (
            "com.amazonaws.acm#DomainValidationOption",
            "DomainName",
        ),
        (
            "com.amazonaws.acm#DomainValidationOption",
            "ValidationDomain",
        ),
    ] {
        assert_eq!(
            target_shape(shape, member),
            "com.amazonaws.acm#DomainNameString",
            "case {shape}${member}: expected the domain-name shape"
        );
    }
    assert_eq!(
        target_shape(
            "com.amazonaws.acm#RequestCertificateRequest",
            "SubjectAlternativeNames"
        ),
        "com.amazonaws.acm#DomainList",
        "the subject alternative names must be the modelled list of them"
    );

    let expression = declared_pattern("com.amazonaws.acm#DomainNameString");
    let outside = "invalid_subject_name.example.com";

    // A subject alternative name: refused at the COLLECTION, with the element constraint set.
    let alternative_names_router = router();
    let (status, response) = call(
        &alternative_names_router,
        "RequestCertificate",
        &json!({
            "DomainName": "primary.example.com",
            "SubjectAlternativeNames": [outside],
            "ValidationMethod": "DNS",
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ValidationException"),
        "a subject alternative name outside the grammar must be refused, got {status} {response}"
    );
    let stated = error_message(&response);
    assert!(
        stated.contains("Value of the input at 'subjectAlternativeNames' failed to satisfy \
             constraint: Member must satisfy constraint: [")
            && stated.contains(&service_common::validation::whole_value_expression(
                &expression
            )),
        "expected the collection's element constraint set to state the expression, got {stated:?}"
    );
    let stored = list_all_arns(&alternative_names_router, &json!({})).await;
    assert!(
        stored.is_empty(),
        "a refused request must create no certificate, found {stored:?}"
    );

    // A subject alternative name INSIDE the grammar, carrying a label of the 63 characters
    // the expression admits: that position's own `@length` maximum is 253, so the label
    // bound the expression states is reachable here and the name is served and covered.
    let long_label = format!("{}.example.com", "a".repeat(63));
    let long_label_router = router();
    let arn = request_certificate(
        &long_label_router,
        &json!({
            "DomainName": "primary.example.com",
            "SubjectAlternativeNames": [long_label],
            "ValidationMethod": "DNS",
        }),
    )
    .await;
    let detail = describe(&long_label_router, &arn).await;
    let covered: Vec<&str> = detail["SubjectAlternativeNames"]
        .as_array()
        .unwrap_or_else(|| panic!("no SubjectAlternativeNames in {detail}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        covered.contains(&long_label.as_str()),
        "a subject alternative name at the longest label the expression admits must be \
         covered, got {covered:?}"
    );

    // A member reached THROUGH such an element: refused at its own path.
    for (what, member, options) in [
        (
            "the validated domain of a validation option",
            "domainName",
            json!([{ "DomainName": outside, "ValidationDomain": "example.com" }]),
        ),
        (
            "the validation domain of a validation option",
            "validationDomain",
            json!([{ "DomainName": "primary.example.com", "ValidationDomain": outside }]),
        ),
    ] {
        let router = router();
        let (status, response) = call(
            &router,
            "RequestCertificate",
            &json!({
                "DomainName": "primary.example.com",
                "DomainValidationOptions": options,
                "ValidationMethod": "DNS",
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: a name outside the grammar must be refused, got {status} {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated,
            withholding_clause(
                &format!("domainValidationOptions.1.member.{member}"),
                &expression
            ),
            "case {what:?}: expected the clause naming that member's own position, got {stated:?}"
        );
        let stored = list_all_arns(&router, &json!({})).await;
        assert!(
            stored.is_empty(),
            "case {what:?}: a refused request must create no certificate, found {stored:?}"
        );
    }
}

/// RULE when a value breaks the expression AND another of the member's bounds: both
/// requirements are stated, in the order the layer serving that surface states them.
///
/// The empty name is the row: it is under `DomainName`'s `@length` minimum of 1 — which the
/// framework's own walk records — and outside the expression, which this service applies
/// beside it.
#[tokio::test]
async fn a_value_breaking_a_bound_and_the_expression_states_both() {
    let expression = APPLIED_ACME_DOMAIN_NAME_EXPRESSION.to_string();
    let router = router();
    let endpoint = create_endpoint(&router, "both requirements").await;

    let (status, response) = call(
        &router,
        "CreateAcmeDomainValidation",
        &json!({
            "AcmeEndpointArn": endpoint,
            "DomainName": "",
            "PrevalidationOptions": { "DnsPrevalidation": {} },
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ValidationException"),
        "an empty domain name must be refused, got {status} {response}"
    );
    let stated = error_message(&response);
    let subject = "Value '' at 'domainName' failed to satisfy constraint";
    let expected = format!(
        "2 validation errors detected: {subject}: Member must have length greater than or \
         equal to 1; {subject}: {}",
        requirement(&expression)
    );
    assert_eq!(
        stated, expected,
        "expected both requirements in one envelope, got {stated:?}"
    );
}
