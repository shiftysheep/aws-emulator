// SPDX-License-Identifier: CC0-1.0

//! How many values a MONETIZATION FILTER may carry, end to end over the wire.
//!
//! A filter normally holds a SET of values a transaction's own value for that field has to be
//! among, so listing several widens it — the sibling suite `crate::settlement_records` is the
//! reading of that. `CurrencyMode` is not such a field: it chooses WHICH ledger the query
//! reads, because "when no CurrencyMode filter is provided, results default to REAL" (every
//! monetization operation's own documentation), so the production and the test ledgers are two
//! bodies of records rather than two values of one field.
//!
//! RULE asserted here: `CurrencyMode` takes exactly ONE value. Each value on its own is
//! served, and a filter carrying more than one is refused with HTTP 400
//! `WAFInvalidParameterException` whose message names the filter and the values the request
//! sent, rendered as a bracketed, comma-space separated list — and whose body carries that
//! sentence alone, because what is wrong is the cardinality of the list rather than any one
//! value in it. Every other filter name keeps its set semantics.
//!
//! The suites assert that over a TABLE spanning what the rule generalises over: every ordered
//! pair of values the vocabulary declares, a value repeated, every monetization query of the
//! family, and — on the other side — every value on its own and the sibling filters carrying
//! several values at once.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::CURRENCY_MODE_VALUES;
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    FILTER_CURRENCY_MODE, SCOPE_CLOUDFRONT,
};

use crate::parameter_validation::error_message;
use crate::settlement_records::{filter, request, window, with};
use crate::web_acl_lifecycle::Waf;

/// The error type a refused filter answers.
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// The time window every query below asks over: one hour of the suite's fixed base instant,
/// so no case depends on a wall clock.
fn an_hour() -> Value {
    window(0, 3_600)
}

/// A request for each monetization query of the family carrying `filters`, keyed by the
/// operation it is sent to: the three take the same `Filters` member through different
/// required members.
fn queries(filters: Value) -> Vec<(&'static str, Value)> {
    vec![
        (
            "ListSettlementRecords",
            with(
                request(SCOPE_CLOUDFRONT, an_hour()),
                json!({ "Filters": [filters.clone()] }),
            ),
        ),
        (
            "GetRevenueStatisticsSummary",
            with(
                request(SCOPE_CLOUDFRONT, an_hour()),
                json!({ "Filters": [filters.clone()] }),
            ),
        ),
        (
            "GetRevenueStatisticsTimeSeries",
            with(
                request(SCOPE_CLOUDFRONT, an_hour()),
                json!({
                    "StatisticType": "DATE_HISTOGRAM",
                    "Interval": "HOURLY",
                    "Filters": [filters],
                }),
            ),
        ),
    ]
}

/// Every list of more than one value a caller can give the filter: each ordered pair of the
/// values the vocabulary declares, each value repeated, and the whole vocabulary at once.
fn over_one_value() -> Vec<Vec<&'static str>> {
    let mut lists: Vec<Vec<&'static str>> = Vec::new();
    for first in CURRENCY_MODE_VALUES {
        for second in CURRENCY_MODE_VALUES {
            lists.push(vec![first, second]);
        }
    }
    lists.push(CURRENCY_MODE_VALUES.to_vec());
    lists
}

/// RULE: a `CurrencyMode` filter carrying more than one value is refused by every monetization
/// query, with the filter name and the values the request sent in the message.
#[tokio::test]
async fn a_currency_mode_filter_carrying_several_values_is_refused() {
    let waf = Waf::new();
    for values in over_one_value() {
        for (operation, body) in queries(filter(FILTER_CURRENCY_MODE, &values)) {
            let case = format!("{operation}, {FILTER_CURRENCY_MODE}={values:?}");
            let refused = waf
                .refused(operation, body, INVALID_PARAMETER, &case)
                .await;
            assert_eq!(
                error_message(&refused),
                format!(
                    "{FILTER_CURRENCY_MODE} filter allows only one value, got: [{}]",
                    values.join(", ")
                ),
                "case {case:?}: the refusal must name the filter and the values the request \
                 sent, got {refused}"
            );
            // What is wrong is the list rather than one value of it, so WAF reports no
            // field, no parameter and no reason.
            assert_eq!(
                (
                    refused["Field"].as_str(),
                    refused["Parameter"].as_str(),
                    refused["Reason"].as_str(),
                ),
                (None, None, None),
                "case {case:?}: a cardinality refusal names no single value, got {refused}"
            );
            // A refused query answers no page and no breakdown.
            assert!(
                refused["Settlements"].is_null() && refused["TotalAmount"].is_null(),
                "case {case:?}: a refusal carries no answer, got {refused}"
            );
        }
    }
}

/// The other side of the rule: every value the vocabulary declares is served ON ITS OWN, so
/// what the rows above are refused for is the count and not the value.
#[tokio::test]
async fn every_currency_mode_value_is_served_on_its_own() {
    let waf = Waf::new();
    for value in CURRENCY_MODE_VALUES {
        for (operation, body) in queries(filter(FILTER_CURRENCY_MODE, &[value])) {
            let case = format!("{operation}, {FILTER_CURRENCY_MODE}={value:?}");
            let (status, answered) = waf.call(operation, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: one value must be served, got status {status} and body \
                 {answered}"
            );
        }
    }
}

/// RULE, on its boundary: the cardinality rule is `CurrencyMode`'s alone. Every other filter
/// name holds a SET of values, so one carrying several is served — asserted over the sibling
/// enum-restricted names and a free-text one.
#[tokio::test]
async fn every_other_filter_still_takes_several_values() {
    let waf = Waf::new();
    // (the filter name, two values it takes) — the enum-restricted siblings with values from
    // their own vocabularies, and a free-text name.
    let rows: &[(&str, [&str; 2])] = &[
        ("SettlementStatus", ["SETTLED", "PENDING"]),
        ("ChainName", ["BASE", "SOLANA"]),
        ("HttpSourceName", ["CF", "ALB"]),
        ("SourceName", ["gptbot", "claudebot"]),
    ];
    for (name, values) in rows {
        for (operation, body) in queries(filter(name, values)) {
            let case = format!("{operation}, {name}={values:?}");
            let (status, answered) = waf.call(operation, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a filter that holds a set must take several values, got \
                 status {status} and body {answered}"
            );
        }
    }
}
