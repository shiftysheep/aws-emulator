// SPDX-License-Identifier: CC0-1.0

//! WHICH record the DNS challenge of a `ListCertificateDomainValidations` summary carries:
//! the CNAME ACM created with the validation, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: the challenge arm reports the record the STORE holds for that name and
//! nothing of its own — `DnsValidationChallenge` "contains the CNAME record that you must add
//! to your DNS configuration to validate domain ownership" and this operation's own doc says
//! "you can use the results … to retrieve the CNAME records required for DNS validation"
//! (`smithy_query(query="doc",shape="com.amazonaws.acm#DnsValidationChallenge")`), so the
//! record the configuration IN EFFECT carries is byte for byte the one the certificate's own
//! detail publishes at `DomainValidationOptions[*].ResourceRecord` for the same name, and
//! reading again reports that same record rather than a second one.
//!
//! WHICH surfaces report it and what the other methods' arms carry is
//! [`crate::dns_validation_challenge_record`]; what a POLLING client reaches is
//! [`crate::dns_validation_challenge_poll`]. This suite holds the arm's CONTENT against the
//! detail's, name form by name form.
//!
//! The rows span what the rule generalises over: the form of each covered name (apex,
//! subdomain, deep label, wildcard beside the name it covers), how many names one
//! certificate covers, and how the method was chosen (the top-level member or `Options`).
//!
//! Nothing here sleeps or reads the wall clock: the transitions the clock owes the request
//! are held out, so each row reads the record its own request minted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_domain_validations::{
    assert_resource_record, described_validations, summaries, ACTIVE_CONFIGURATION_MEMBER,
    CONFIGURATION_MEMBER,
};
use crate::certificate_lifecycle::{
    hold_pending_validations, put_validation_configurations_in_effect_now, request_certificate,
    router_with_engine,
};

/// The `ValidationChallenge` the configuration IN EFFECT publishes for `domain` — asserting
/// on the way that the configuration merely REQUESTED names the same arm and carries the same
/// record, a challenge being what the caller must publish whichever configuration reports it.
async fn challenge(router: &MultiServiceRouter, case: &str, arn: &str, domain: &str) -> Value {
    let (list, _next) = summaries(router, &json!({ "CertificateArn": arn })).await;
    let summary = list
        .iter()
        .find(|summary| {
            summary["DomainName"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(domain))
        })
        .unwrap_or_else(|| panic!("case {case}: no summary for {domain} in {list:?}"))
        .clone();
    assert_eq!(
        summary[CONFIGURATION_MEMBER]["ValidationChallenge"],
        summary[ACTIVE_CONFIGURATION_MEMBER]["ValidationChallenge"],
        "case {case}: the requested configuration names the arm the request stated and carries \
         the evidence ACM minted for it, got {summary}"
    );
    summary[ACTIVE_CONFIGURATION_MEMBER]["ValidationChallenge"].clone()
}

/// One row: what it is, the `RequestCertificate` body, and the names the certificate covers.
type ChallengeCase<'a> = (&'a str, Value, &'a [&'a str]);

/// The rows the rule is asserted over.
fn challenge_cases() -> Vec<ChallengeCase<'static>> {
    vec![
        (
            "one apex name",
            json!({ "DomainName": "carried.example.com", "ValidationMethod": "DNS" }),
            &["carried.example.com"],
        ),
        (
            "an apex and its www name",
            json!({
                "DomainName": "apex.carried.example.net",
                "SubjectAlternativeNames": ["www.apex.carried.example.net"],
                "ValidationMethod": "DNS",
            }),
            &["apex.carried.example.net", "www.apex.carried.example.net"],
        ),
        (
            "a wildcard beside the name it covers and a deep label",
            json!({
                "DomainName": "*.wild.carried.example.org",
                "SubjectAlternativeNames": [
                    "wild.carried.example.org",
                    "a.b.wild.carried.example.org",
                ],
                "ValidationMethod": "DNS",
            }),
            &[
                "*.wild.carried.example.org",
                "wild.carried.example.org",
                "a.b.wild.carried.example.org",
            ],
        ),
        (
            "the method named through Options rather than the top-level member",
            json!({
                "DomainName": "options.carried.example.io",
                "Options": { "ValidationMethod": "DNS" },
            }),
            &["options.carried.example.io"],
        ),
    ]
}

/// RULE: a DNS-validated name's challenge carries the stored record for THAT name — the one
/// the certificate's detail publishes — and carries it alone, under the configuration in
/// effect.
#[tokio::test]
async fn the_dns_challenge_carries_the_record_the_store_holds() {
    for (case, body, names) in challenge_cases() {
        // A fresh store per row, so one row's certificate cannot explain another's, and the
        // outcome the clock owes the request is held out rather than raced.
        let (router, engine) = router_with_engine();
        let arn = request_certificate(&router, &body).await;
        hold_pending_validations(&engine);
        put_validation_configurations_in_effect_now(&engine);
        let described = described_validations(&router, &arn).await;

        for name in names {
            let row = format!("{case}/{name}");
            let entry = described
                .get(*name)
                .unwrap_or_else(|| panic!("case {row}: {name} is not a described validation"));
            let record = entry["ResourceRecord"].clone();
            assert_resource_record(&row, &record, &entry["DomainName"]);

            // The arm carries that record and nothing beside it: one member, the CNAME the
            // store minted for this name.
            let carried = challenge(&router, &row, &arn, name).await;
            assert_eq!(
                carried,
                json!({ "DnsValidationChallenge": { "ResourceRecord": record } }),
                "case {row}: the arm carries the stored CNAME for the name, got {carried}"
            );

            // Reading again reports the same record: the read that obtained it did not mint
            // it, and a client that keeps reading is not handed a second one.
            let again = challenge(&router, &row, &arn, name).await;
            assert_eq!(
                again, carried,
                "case {row}: reading the challenge again must report the same record"
            );
        }
        assert_eq!(
            described_validations(&router, &arn).await,
            described,
            "case {case}: the detail must report the same records throughout"
        );
    }
}
