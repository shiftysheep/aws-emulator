// SPDX-License-Identifier: CC0-1.0

//! Which sort keys `ListCertificates` takes, and what each one orders the page by, over
//! the wire (`POST /`, `X-Amz-Target: CertificateManager.ListCertificates`, awsJson1_1).
//!
//! THE RULES under test:
//!
//! 1. `SortBy` names the summary member the page is ordered by, for every key the service
//!    accepts — a WIDER set than this model's `SortBy` enum, which declares `CREATED_AT`
//!    alone — and `SortOrder` names the direction. Each key's page is ordered by the value
//!    the `CertificateSummary` itself reports for that member, so the sequence a caller is
//!    handed is the order of the values it can see; a certificate carrying no value at the
//!    member comes first ascending and last descending.
//! 2. Paging walks that same order: whatever `MaxItems` is, the pages concatenate to the
//!    unpaged sequence with no repeat and no gap.
//! 3. A `SortBy` outside the accepted set is refused with the modelled 400
//!    `ValidationException` whose clause names the position that failed, states the WHOLE
//!    accepted set and echoes nothing of the value that arrived — so the set a caller
//!    discovers from the refusal is the set the operation serves.
//!
//! The rows span every accepted key against both directions, so no key is tested only
//! through the one a trace cited, and the fixture differs along what the keys order by:
//! both certificate kinds (requested and imported), four key algorithms, three statuses,
//! a managed certificate beside unmanaged ones, both export options, an exported and
//! revoked certificate beside unexported ones, and validity windows years apart. `InUse`
//! is the one member every fixture certificate shares a value for — nothing in this suite
//! references a certificate from another service — so that row asserts the tie order and
//! the paging of it rather than a sequence of differing values.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_import::{generate, import, import_body, Blueprint};
use crate::certificate_lifecycle::{
    call, error_code, error_message, request_certificate, router_with_engine, KEY_ALGORITHMS,
};
use crate::certificate_revocation::{issued_certificate, mark_exported, revocable_request};
use crate::certificate_validation_state_machine::{make_validation_due_now, PRIVATE_CA_ARN};

/// Every `SortBy` value `ListCertificates` accepts, in the order the service states the
/// set in, beside the `CertificateSummary` member each key orders the listing by.
///
/// The accepted set is the one ACM's own refusal of a key outside it enumerates, which the
/// on-disk `SortBy` enum (`smithy_query(query="shape", shape="com.amazonaws.acm#SortBy")`,
/// `CREATED_AT` alone) is behind; the members are
/// `smithy_query(query="shape", shape="com.amazonaws.acm#CertificateSummary")`.
const SORT_KEYS: [(&str, &str); 16] = [
    ("EXPORT_OPTION", "ExportOption"),
    ("CERTIFICATE_TYPE", "Type"),
    ("RENEWAL_ELIGIBILITY", "RenewalEligibility"),
    ("DOMAIN_NAME", "DomainName"),
    ("ISSUED_AT", "IssuedAt"),
    ("CREATED_AT", "CreatedAt"),
    ("NOT_BEFORE", "NotBefore"),
    ("IN_USE", "InUse"),
    ("IMPORTED_AT", "ImportedAt"),
    ("NOT_AFTER", "NotAfter"),
    ("STATUS", "Status"),
    ("EXPORTED", "Exported"),
    ("REVOKED_AT", "RevokedAt"),
    ("CERTIFICATE_ARN", "CertificateArn"),
    ("MANAGED_BY", "ManagedBy"),
    ("KEY_TYPE", "KeyAlgorithm"),
];

/// Both `SortOrder` values the model declares
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#SortOrder")`).
const SORT_ORDERS: [&str; 2] = ["ASCENDING", "DESCENDING"];

/// The accepted set as a refusal states it.
fn stated_set() -> String {
    SORT_KEYS
        .iter()
        .map(|(key, _)| *key)
        .collect::<Vec<&str>>()
        .join(", ")
}

/// The whole message a `SortBy` outside the accepted set is refused with: the AWS
/// envelope over one clause naming the position that failed and the set it must satisfy.
fn expected_refusal() -> String {
    format!(
        "1 validation error detected: Value of the input at 'sortBy' failed to satisfy \
         constraint: Member must satisfy enum value set: [{}]",
        stated_set()
    )
}

/// One `ListCertificates` body: the sort key and direction to ask for, and the page size.
///
/// Every listing carries an `Includes` naming every `KeyAlgorithm` the model declares,
/// because a request that supplies no `Includes` at all falls back to the documented
/// default key-algorithm filter (`RSA_1024` and `RSA_2048`) and this fixture spans more
/// algorithms than that.
fn listing(sort: Option<(&str, &str)>, max_items: Option<usize>) -> Value {
    let mut body = json!({ "Includes": { "keyTypes": KEY_ALGORITHMS } });
    if let Some((sort_by, order)) = sort {
        body["SortBy"] = json!(sort_by);
        body["SortOrder"] = json!(order);
    }
    if let Some(max_items) = max_items {
        body["MaxItems"] = json!(max_items);
    }
    body
}

/// Every summary one listing reports, in page order, paging to the end.
async fn listed(router: &MultiServiceRouter, case: &str, body: &Value) -> Vec<Value> {
    let mut all: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut request = body.clone();
        if let Some(token) = next.as_ref() {
            request["NextToken"] = json!(token);
        }
        let (status, response) = call(router, "ListCertificates", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: ListCertificates must succeed for {request}, got {status} {response}"
        );
        let page = response["CertificateSummaryList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: no CertificateSummaryList in {response}"))
            .clone();
        all.extend(page);
        next = response["NextToken"].as_str().map(str::to_string);
        if next.is_none() {
            break;
        }
        assert!(
            all.len() <= 64,
            "case {case}: paging did not terminate after {} summaries",
            all.len()
        );
    }
    all
}

/// The ARNs of some summaries, in the order the pages reported them.
fn arns_of(case: &str, summaries: &[Value]) -> Vec<String> {
    summaries
        .iter()
        .map(|summary| {
            summary["CertificateArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a summary carried no ARN: {summary}"))
                .to_string()
        })
        .collect()
}

/// A string member of a summary, failing the test when it is absent.
fn text_of(case: &str, summary: &Value, member: &str) -> String {
    summary[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: no {member} in {summary}"))
        .to_string()
}

/// The value a summary reports at `member`, as a key that compares the way that member's
/// own values do: a string by its text, a flag with `false` before `true`, a timestamp by
/// its epoch seconds — and a member the summary does not carry before every value, which
/// is where a certificate missing the sorted-on field belongs.
fn reported_key(case: &str, summary: &Value, member: &str) -> (u8, String, f64) {
    match &summary[member] {
        Value::Null => (0, String::new(), 0.0),
        Value::String(text) => (1, text.clone(), 0.0),
        Value::Bool(flag) => (1, String::new(), if *flag { 1.0 } else { 0.0 }),
        Value::Number(number) => (1, String::new(), number.as_f64().unwrap_or_default()),
        other => panic!("case {case}: {member} is not a sortable value: {other}"),
    }
}

/// Create the fixture every table below runs against and answer its ARNs, sorted.
///
/// The certificates differ along the members the sort keys read: a private-CA request
/// (nothing to prove, so the clock carries it to `ISSUED`, typed `PRIVATE`), one of those
/// managed by CloudFront, two public requests for names the public DNS delegates to nobody
/// (so the clock carries them to a terminal status that is not `ISSUED`) — one of them
/// opting in to export — a private certificate exported and then revoked, and two
/// certificates a client imported, whose own validity windows lie years apart.
async fn store_fixture(
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();

    // Exported and revoked: the one fixture certificate carrying `RevokedAt`, `Exported`
    // and the `REVOKED` status.
    let revoked = issued_certificate(
        router,
        engine,
        &revocable_request("revoked.sort.example.com", &[]),
    )
    .await;
    mark_exported(engine, &revoked);
    let (status, response) = call(
        router,
        "RevokeCertificate",
        &json!({ "CertificateArn": revoked, "RevocationReason": "KEY_COMPROMISE" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture's revocation must succeed, got {status} {response}"
    );
    arns.push(revoked);

    for body in [
        json!({
            "DomainName": "alpha.sort.example.com",
            "SubjectAlternativeNames": ["www.alpha.sort.example.com"],
            "CertificateAuthorityArn": PRIVATE_CA_ARN,
            "KeyAlgorithm": "RSA_2048",
            "ValidationMethod": "DNS",
        }),
        json!({
            "DomainName": "beta.sort.example.net",
            "CertificateAuthorityArn": PRIVATE_CA_ARN,
            "KeyAlgorithm": "EC_prime256v1",
            "ValidationMethod": "EMAIL",
            "ManagedBy": "CLOUDFRONT",
        }),
        json!({
            "DomainName": "*.delta.sort.example.io",
            "KeyAlgorithm": "EC_secp384r1",
            "ValidationMethod": "DNS",
            "Options": { "Export": "ENABLED" },
        }),
        json!({
            "DomainName": "gamma.sort.example.test",
            "KeyAlgorithm": "RSA_2048",
            "ValidationMethod": "HTTP",
        }),
    ] {
        arns.push(request_certificate(router, &body).await);
    }

    for (case, common_name, validity) in [
        ("an import valid from 2020", "epsilon.sort.example.com", (2020, 2100)),
        ("an import valid from 2022", "zeta.sort.example.com", (2022, 2090)),
    ] {
        arns.push(
            import(
                router,
                case,
                &import_body(&generate(&Blueprint {
                    common_name: Some(common_name),
                    validity,
                    ..Blueprint::default()
                })),
            )
            .await,
        );
    }

    // Every outcome the clock owes falls due now, so the statuses the listings order and
    // report are terminal ones rather than a race with the settle delay.
    make_validation_due_now(engine);

    arns.sort();
    arns
}

/// RULE 1 and 2: every accepted sort key orders the page by the value the summaries
/// report for its member, in the direction asked for, and paging walks that same order.
#[tokio::test]
async fn every_accepted_sort_key_orders_the_listing_and_pages_in_that_order() {
    let (router, engine) = router_with_engine();
    let all_arns = store_fixture(&router, &engine).await;

    for (key, member) in SORT_KEYS {
        for order in SORT_ORDERS {
            let case = format!("SortBy {key} {order}");
            let summaries = listed(&router, &case, &listing(Some((key, order)), None)).await;
            let unpaged = arns_of(&case, &summaries);
            let mut seen = unpaged.clone();
            seen.sort();
            assert_eq!(
                seen, all_arns,
                "case {case}: one page must report every certificate exactly once, got {unpaged:?}"
            );

            // The sequence is ordered by the member the key names, read off the summaries
            // the response itself carried.
            let descending = order == "DESCENDING";
            for pair in summaries.windows(2) {
                let left = reported_key(&case, &pair[0], member);
                let right = reported_key(&case, &pair[1], member);
                let ordered = if descending { left >= right } else { left <= right };
                assert!(
                    ordered,
                    "case {case}: {member} must not go from {left:?} to {right:?} in \
                     {unpaged:?}"
                );
            }

            // Every page size either side of the certificate count walks that same order.
            for max_items in 1..=all_arns.len() + 1 {
                let paged = listed(
                    &router,
                    &case,
                    &listing(Some((key, order)), Some(max_items)),
                )
                .await;
                assert_eq!(
                    arns_of(&case, &paged),
                    unpaged,
                    "case {case} with MaxItems {max_items}: paging must walk the unpaged \
                     order"
                );
            }
        }
    }
}

/// RULE 1: the order is the order of the VALUES, not an incidental one — asserted outright
/// for the two keys whose values are all distinct, and for the request that names no key.
#[tokio::test]
async fn the_page_order_is_the_order_of_the_values_the_summaries_report() {
    let (router, engine) = router_with_engine();
    let all_arns = store_fixture(&router, &engine).await;

    // By ARN: the stored order, and its exact reverse.
    let case = "SortBy CERTIFICATE_ARN ASCENDING";
    let by_arn = arns_of(
        case,
        &listed(
            &router,
            case,
            &listing(Some(("CERTIFICATE_ARN", "ASCENDING")), None),
        )
        .await,
    );
    assert_eq!(
        by_arn, all_arns,
        "case {case}: expected the ARN order, got {by_arn:?}"
    );
    let case = "SortBy CERTIFICATE_ARN DESCENDING";
    let mut reversed = all_arns.clone();
    reversed.reverse();
    let by_arn_descending = arns_of(
        case,
        &listed(
            &router,
            case,
            &listing(Some(("CERTIFICATE_ARN", "DESCENDING")), None),
        )
        .await,
    );
    assert_eq!(
        by_arn_descending, reversed,
        "case {case}: expected the reversed ARN order, got {by_arn_descending:?}"
    );

    // By domain name: the order of the names the summaries report, which the ARNs the
    // service minted are in no relation to.
    let case = "SortBy DOMAIN_NAME ASCENDING";
    let summaries = listed(
        &router,
        case,
        &listing(Some(("DOMAIN_NAME", "ASCENDING")), None),
    )
    .await;
    let mut expected: Vec<(String, String)> = summaries
        .iter()
        .map(|summary| {
            (
                text_of(case, summary, "DomainName"),
                text_of(case, summary, "CertificateArn"),
            )
        })
        .collect();
    expected.sort();
    assert_eq!(
        arns_of(case, &summaries),
        expected
            .into_iter()
            .map(|(_, arn)| arn)
            .collect::<Vec<String>>(),
        "case {case}: expected the reported domain-name order"
    );

    // No sort key at all: the store's own order, which is the ARN one.
    let case = "no SortBy";
    let defaulted = arns_of(case, &listed(&router, case, &listing(None, None)).await);
    assert_eq!(
        defaulted, all_arns,
        "case {case}: expected the stored ARN order, got {defaulted:?}"
    );
}

/// RULE 3: a `SortBy` outside the accepted set is refused with the clause stating that
/// whole set, whether or not the request also named a `SortOrder`, and the refusal echoes
/// nothing of the value it rejected.
#[tokio::test]
async fn a_sort_key_outside_the_accepted_set_is_refused_with_the_whole_set() {
    let (router, engine) = router_with_engine();
    store_fixture(&router, &engine).await;

    // The rows span the ways a key can miss: a sort field of this service's OTHER
    // certificate read that this operation has no key for, the spelling that read uses for
    // the key algorithm (this one names it `KEY_TYPE`), an accepted key in the wrong case,
    // one with a separator of its own, a value of another enum entirely, a name no enum of
    // this service declares, and the empty value.
    let rows: [&str; 8] = [
        "COMMON_NAME",
        "VALIDATION_METHOD",
        "KEY_ALGORITHM",
        "created_at",
        "DOMAIN-NAME",
        "CLOUDFRONT",
        "NOT_A_FIELD",
        "",
    ];

    for submitted in rows {
        // With the direction, and without it: the value set is judged at the input
        // boundary, so it is what the caller is told either way rather than the
        // paired-parameter rule this operation's sort members carry.
        for order in [Some("ASCENDING"), None] {
            let case = format!("SortBy {submitted:?} with SortOrder {order:?}");
            let mut body = json!({ "SortBy": submitted });
            if let Some(order) = order {
                body["SortOrder"] = json!(order);
            }
            let (status, response) = call(&router, "ListCertificates", &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case}: expected 400 ValidationException, got {status} {response}"
            );
            let stated = error_message(&response);
            assert_eq!(
                stated,
                expected_refusal(),
                "case {case}: expected the stated value set, got {stated:?}"
            );
            assert!(
                submitted.is_empty() || !stated.contains(submitted),
                "case {case}: the rejected value must not be echoed, got {stated:?}"
            );
        }
    }

    // And the set the refusal states is the set the operation serves: each key in it is
    // answered with a page.
    for (key, _) in SORT_KEYS {
        let case = format!("SortBy {key}");
        let (status, response) = call(
            &router,
            "ListCertificates",
            &listing(Some((key, "ASCENDING")), None),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: an accepted key must be served, got {status} {response}"
        );
        assert!(
            response["CertificateSummaryList"].is_array(),
            "case {case}: expected a certificate list, got {response}"
        );
    }
}

/// RULE 2: a `NextToken` names a position in the order it was cut in, so a token carried
/// into another order is not a token this operation issued for that page and is refused
/// with the sentence it words an unreadable token in.
#[tokio::test]
async fn a_token_is_read_only_in_the_order_it_was_cut_in() {
    let (router, engine) = router_with_engine();
    store_fixture(&router, &engine).await;

    let case = "a token cut by DOMAIN_NAME ASCENDING";
    let body = listing(Some(("DOMAIN_NAME", "ASCENDING")), Some(1));
    let (status, page) = call(&router, "ListCertificates", &body).await;
    assert_eq!(
        status, 200,
        "case {case}: the first page must succeed, got {status} {page}"
    );
    let token = page["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a page that stopped short issues a token: {page}"))
        .to_string();

    // The order it was cut in reads it.
    let mut resumed = body.clone();
    resumed["NextToken"] = json!(token);
    let (status, response) = call(&router, "ListCertificates", &resumed).await;
    assert_eq!(
        status, 200,
        "case {case}: its own order must resume, got {status} {response}"
    );

    // Any other order does not.
    for (what, other) in [
        (
            "the other direction",
            listing(Some(("DOMAIN_NAME", "DESCENDING")), Some(1)),
        ),
        (
            "another key",
            listing(Some(("CREATED_AT", "ASCENDING")), Some(1)),
        ),
        ("no key at all", listing(None, Some(1))),
    ] {
        let mut request = other;
        request["NextToken"] = json!(token);
        let (status, response) = call(&router, "ListCertificates", &request).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidArgsException"),
            "case {case} in {what}: expected 400 InvalidArgsException, got {status} {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("Invalid Next Token received {token}"),
            "case {case} in {what}: expected the unreadable-token sentence, got {response}"
        );
    }
}
