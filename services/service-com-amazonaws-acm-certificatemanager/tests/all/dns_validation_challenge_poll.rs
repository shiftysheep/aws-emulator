// SPDX-License-Identifier: CC0-1.0

//! WHETHER a client that POLLS `ListCertificateDomainValidations` ever reaches the CNAME a
//! DNS-validated name has to publish, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: a client polling the summaries of a certificate that stands at
//! `PENDING_VALIDATION` reaches, for every covered name, a summary standing under the DNS
//! arm of the challenge union, and the configuration IN EFFECT carries the CNAME the name is
//! proved by publishing — `DnsValidationChallenge` "contains the CNAME record that you must
//! add to your DNS configuration to validate domain ownership" and this operation's own doc
//! says "you can use the results … to retrieve the CNAME records required for DNS validation"
//! (`smithy_query(query="shape",shape="com.amazonaws.acm#ValidationConfiguration,com.amazonaws.acm#DnsValidationChallenge")`)
//! — and it is the SAME record the certificate's own detail reports for that name at
//! `DomainValidationOptions[*].ResourceRecord`, so the two surfaces cannot hand a client two
//! different records. The configuration the request merely ASKED for carries that same
//! record from the first read on, so a client reaches the challenge whichever configuration
//! it reads. The sibling suites
//! [`crate::dns_validation_challenge_publication`] and
//! [`crate::dns_validation_challenge_record`] hold the rule against a store whose owed
//! transitions are held out, while this one drives the CLIENT's own shape — a bounded poll
//! over an untouched store, reading the challenge union the way a client that does not know
//! which arm a name stands under has to.
//!
//! The rows span what the rule generalises over: the form of each covered name (apex,
//! subdomain, deep label, wildcard beside the name it covers), how many names one
//! certificate covers, how the method was chosen (the top-level member or `Options`), and
//! the page size the client walks the summaries with.
//!
//! Nothing here reads the wall clock or sleeps for a span: the poll waits for the
//! CONDITION under a deadline far above any span the emulator owes, and every record it
//! obtains is read a second time, so no value here can pass on something a reporting call
//! minted. The first row waits the span out on the real clock, as a client would; the rows
//! after it put the one instant the emulator stores into effect instead of waiting again.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_acm_certificatemanager::state::VALIDATION_SETTLE_DELAY;
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_domain_validations::{
    assert_resource_record, described_validations, summaries, ACTIVE_CONFIGURATION_MEMBER,
    CONFIGURATION_MEMBER,
};
use crate::certificate_lifecycle::{
    describe, put_validation_configurations_in_effect_now, request_certificate, router_with_engine,
};

/// The status a validation that has not resolved stands at
/// (`com.amazonaws.acm#DomainStatus`).
const PENDING_VALIDATION: &str = "PENDING_VALIDATION";

/// How long the poll below waits between two reads of the summaries.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One row: what it is, the `RequestCertificate` body, the names the certificate covers,
/// and the `MaxItems` the client walks the summaries with (`None` for the default page).
type PollCase<'a> = (&'a str, Value, &'a [&'a str], Option<usize>);

/// Every summary of one certificate, walked a page at a time when the row names a
/// `MaxItems`, so a summary that lands only on the first page cannot pass.
async fn walked_summaries(
    router: &MultiServiceRouter,
    arn: &str,
    max_items: Option<usize>,
) -> Vec<Value> {
    let mut walked: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut body = json!({ "CertificateArn": arn });
        if let Some(max) = max_items {
            body["MaxItems"] = json!(max);
        }
        if let Some(token) = next.as_ref() {
            body["NextToken"] = json!(token);
        }
        let (page, token) = summaries(router, &body).await;
        walked.extend(page);
        next = token;
        if next.is_none() {
            return walked;
        }
        assert!(
            walked.len() <= 64,
            "paging did not terminate after {} summaries",
            walked.len()
        );
    }
}

/// The first structure anywhere under `value` that carries all three members of a
/// `ResourceRecord` (`Name`, `Type`, `Value`) — the predicate a client applies to a
/// challenge union whose arms it does not enumerate itself.
fn find_resource_record(value: &Value) -> Option<&Value> {
    match value {
        Value::Object(members) => {
            if ["Name", "Type", "Value"]
                .iter()
                .all(|member| members.get(*member).is_some_and(Value::is_string))
            {
                return Some(value);
            }
            members.values().find_map(find_resource_record)
        }
        Value::Array(items) => items.iter().find_map(find_resource_record),
        _ => None,
    }
}

/// The summary `domain` falls on, in a walked list.
fn summary_for<'a>(case: &str, list: &'a [Value], domain: &str) -> &'a Value {
    list.iter()
        .find(|summary| {
            summary["DomainName"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case(domain))
        })
        .unwrap_or_else(|| panic!("case {case}: no summary for {domain} in {list:?}"))
}

/// Whether every name in `names` is reachable from one poll: a summary of its own whose
/// configuration IN EFFECT carries the record under its challenge, and the same CNAME on the
/// certificate's detail — the predicate the poll waits on.
fn every_name_reaches_its_record(
    list: &[Value],
    described: &BTreeMap<String, Value>,
    names: &[&str],
) -> bool {
    names.iter().all(|name| {
        let has_summary = list
            .iter()
            .filter(|summary| {
                summary["DomainName"]
                    .as_str()
                    .is_some_and(|reported| reported.eq_ignore_ascii_case(name))
            })
            .any(|summary| find_resource_record(&summary[ACTIVE_CONFIGURATION_MEMBER]).is_some());
        let has_record = described
            .get(*name)
            .is_some_and(|entry| find_resource_record(&entry["ResourceRecord"]).is_some());
        has_summary && has_record
    })
}

/// Poll the summaries until every covered name's challenge carries the CNAME its detail
/// publishes, or fail once a deadline far above the emulator's own spans has passed.
async fn poll_for_records(
    case: &str,
    router: &MultiServiceRouter,
    arn: &str,
    names: &[&str],
    max_items: Option<usize>,
) -> (Vec<Value>, BTreeMap<String, Value>) {
    // Nothing here measures how long the record took: the poll waits for the CONDITION,
    // under a budget no loaded host can exhaust before the record would have landed.
    let deadline = Instant::now() + VALIDATION_SETTLE_DELAY * 40;
    loop {
        let list = walked_summaries(router, arn, max_items).await;
        let described = described_validations(router, arn).await;
        if every_name_reaches_its_record(&list, &described, names) {
            return (list, described);
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: polling gave up with no ResourceRecord under a ValidationChallenge \
             or none published for every covered name, got {list:?} and {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rows the rule is asserted over.
fn poll_cases() -> Vec<PollCase<'static>> {
    vec![
        (
            "one apex name, the default page",
            json!({ "DomainName": "poll-probe.com", "ValidationMethod": "DNS" }),
            &["poll-probe.com"],
            None,
        ),
        (
            "an apex and its www name, walked one summary per page",
            json!({
                "DomainName": "apex.poll-probe.net",
                "SubjectAlternativeNames": ["www.apex.poll-probe.net"],
                "ValidationMethod": "DNS",
            }),
            &["apex.poll-probe.net", "www.apex.poll-probe.net"],
            Some(1),
        ),
        (
            "a wildcard beside the name it covers and a deep label, two per page",
            json!({
                "DomainName": "*.wild.poll-probe.org",
                "SubjectAlternativeNames": ["wild.poll-probe.org", "a.b.wild.poll-probe.org"],
                "ValidationMethod": "DNS",
            }),
            &[
                "*.wild.poll-probe.org",
                "wild.poll-probe.org",
                "a.b.wild.poll-probe.org",
            ],
            Some(2),
        ),
        (
            "the method named through Options rather than the top-level member",
            json!({
                "DomainName": "options.poll-probe.io",
                "Options": { "ValidationMethod": "DNS" },
            }),
            &["options.poll-probe.io"],
            None,
        ),
    ]
}

/// RULE: polling this operation for a DNS-validated certificate reaches every covered name
/// under a DNS arm carrying the CNAME that name has to publish — the very record the
/// certificate's detail reports for it — while the certificate and its names still stand at
/// `PENDING_VALIDATION`.
#[tokio::test]
async fn polling_the_summaries_reaches_the_cname_to_publish() {
    for (index, (case, body, names, max_items)) in poll_cases().into_iter().enumerate() {
        // A fresh store per row, so one row's certificate cannot explain another's.
        let (router, engine) = router_with_engine();
        let arn = request_certificate(&router, &body).await;
        // The FIRST row is left exactly as the request made it — no owed instant is pushed or
        // held — which is what makes it the client's own path: the poll below waits for the
        // configuration to come into effect on the real clock. Every later row puts that one
        // instant into effect, so the rows after the first exercise the same client predicate
        // without each waiting the span out again.
        if index > 0 {
            put_validation_configurations_in_effect_now(&engine);
        }

        let (polled, described) = poll_for_records(case, &router, &arn, names, max_items).await;
        let detail = describe(&router, &arn).await;
        assert_eq!(
            detail["Status"].as_str(),
            Some(PENDING_VALIDATION),
            "case {case}: the challenge is retrievable while the certificate waits on it, \
             got {detail}"
        );

        for name in names {
            let row = format!("{case}/{name}");
            let summary = summary_for(&row, &polled, name);

            // The summary says which method the name stands under AND carries the CNAME to
            // publish on the DNS arm, which is the record the certificate's own detail
            // reports for the same name.
            let entry = described
                .get(*name)
                .unwrap_or_else(|| panic!("case {row}: {name} is not a described validation"));
            let published = &entry["ResourceRecord"];
            assert_eq!(
                summary[ACTIVE_CONFIGURATION_MEMBER]["ValidationChallenge"],
                json!({ "DnsValidationChallenge": { "ResourceRecord": published } }),
                "case {row}: the configuration in effect carries the record the detail \
                 publishes, got {summary}"
            );
            // The same record, reached the way a client that does not enumerate the union's
            // arms itself has to reach it.
            let listed = find_resource_record(&summary[ACTIVE_CONFIGURATION_MEMBER])
                .unwrap_or_else(|| {
                    panic!("case {row}: the polled challenge carries no record: {summary}")
                });
            // The configuration that was merely REQUESTED names the same arm and carries the
            // same record in it: a challenge is what the caller must publish, whichever
            // configuration reports it.
            assert_eq!(
                summary[CONFIGURATION_MEMBER]["ValidationChallenge"],
                json!({ "DnsValidationChallenge": { "ResourceRecord": published } }),
                "case {row}: the requested configuration names the DNS arm and carries the \
                 record, got {summary}"
            );
            assert_resource_record(&row, listed, &json!(name));
            assert_eq!(
                summary[CONFIGURATION_MEMBER]["ValidationMethod"].as_str(),
                Some("DNS"),
                "case {row}: the summary names the method the name stands under, got {summary}"
            );
            assert_eq!(
                summary[CONFIGURATION_MEMBER]["ValidationStatus"].as_str(),
                Some(PENDING_VALIDATION),
                "case {row}: the name is still waiting on the published record, got {summary}"
            );

            // The CNAME to publish, checked on the detail that publishes it: a record under
            // the name being proven, with both halves a client needs.
            assert_resource_record(&row, published, &json!(name));
            assert!(
                !published["Name"].as_str().unwrap_or_default().is_empty()
                    && !published["Value"].as_str().unwrap_or_default().is_empty(),
                "case {row}: both halves of the CNAME to publish are reported, got {published}"
            );
            assert_eq!(
                entry["ValidationStatus"].as_str(),
                Some(PENDING_VALIDATION),
                "case {row}: the name is still waiting on the published record, got {entry}"
            );
        }

        // Polling again reports the same summaries and the same records: the reads that
        // obtained them did not mint them, and a client that keeps polling is not handed a
        // second record.
        let again = walked_summaries(&router, &arn, max_items).await;
        assert_eq!(
            again, polled,
            "case {case}: reading the summaries again must report the same challenges"
        );
        let described_again = described_validations(&router, &arn).await;
        assert_eq!(
            described_again, described,
            "case {case}: reading the detail again must report the same records"
        );
    }
}
