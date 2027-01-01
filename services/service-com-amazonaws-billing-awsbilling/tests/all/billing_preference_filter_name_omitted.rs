// SPDX-License-Identifier: CC0-1.0

//! The `PREFERENCE_KEY` filter of `GetBillingPreferences` when the request leaves
//! the filter's optional `name` out, over the awsJson1_0 wire.
//!
//! Every assertion here is about ONE rule: `BillingFeatureFilter$name` is not
//! `@required` and `BillingFeatureFilterName` declares exactly one value
//! (`smithy_query(query="shape", shape="BillingFeatureFilter")`), so a filter
//! that omits the member still names that value — the values it carries narrow
//! what the read reports exactly as they do for a filter that spells the name
//! out, and a filter carrying no values narrows nothing either way.
//!
//! The rows run over the features a filter may narrow at all — the one whose
//! keys belong to a single credit and the one whose keys belong to a single
//! Reserved Instance or Savings Plan (`state::feature_supports_filters`, pinned
//! in `tests/all/billing_preference_filter_rule.rs`) — and span what the rule
//! generalises over: the FORM of the value (the `credit/{creditId}` identifier a
//! credit's keys are scoped under, a benefit identifier), how many values the
//! filter carries (one, several, the modelled maximum of ten), and whether a
//! value names a credit the store holds a key for. The same rule is pinned across
//! a paged walk, and a filter whose `name` IS present and unsupported is still
//! refused.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, error_code, standalone_emulator_with_engine};

/// A ceiling on the pages one walk below may take, so a walk that fails to make
/// progress fails the test instead of running forever.
const MAX_PAGES: usize = 32;

/// The feature whose preference keys belong to a single credit.
const CREDIT_FEATURE: &str = "CREDIT_PREFERENCE_OPTIONS";

/// The feature whose preference keys belong to a single Reserved Instance or
/// Savings Plan, read by NAMING that benefit.
const BENEFIT_FEATURE: &str = "BENEFIT_LEVEL_SHARING";

/// The benefit the world below holds keys for, in the documented
/// `benefit/{ri|sp}/{benefitId}` form.
const BENEFIT_IDENTIFIER: &str = "benefit/ri/AAA";

/// The credits the world below holds, so a key or a filter value naming one
/// resolves against the ledger.
const CREDIT_IDS: &[&str] = &["1", "7"];

/// `UpdateBillingPreferences` for one feature and one or more key/value pairs.
async fn update(router: &MultiServiceRouter, feature: &str, pairs: &[(&str, &str)]) {
    let keys: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| json!({ "key": key, "value": value }))
        .collect();
    let (status, body) = call(
        router,
        "UpdateBillingPreferences",
        &json!({ "feature": feature, "billingPreferencesPerKey": keys }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup: expected the update of {feature:?} to succeed, got {status} {body:?}"
    );
}

/// The `(key, value)` pairs a `GetBillingPreferences` body reports, in the order
/// it reported them.
fn reported(body: &Value) -> Vec<(String, String)> {
    body.get("billingPreferences")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry
                            .get("key")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        entry
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A `GetBillingPreferences` body for one feature, carrying one filter: the
/// values, with the filter's `name` spelled out or left out.
fn request(feature: &str, values: &[String], with_name: bool) -> Value {
    let mut filter = json!({ "value": values });
    if with_name {
        filter["name"] = json!("PREFERENCE_KEY");
    }
    json!({ "features": [feature], "filters": [filter] })
}

/// The entries a successful read reports for `body`.
async fn read(router: &MultiServiceRouter, body: &Value, case: &str) -> Vec<(String, String)> {
    let (status, reply) = call(router, "GetBillingPreferences", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the read to succeed, got {status} {reply:?}"
    );
    reported(&reply)
}

/// The world every row reads: the keys this suite stores under each of the two
/// features a filter narrows, in the order it writes them. Each
/// `CREDIT_PREFERENCE_OPTIONS` request carries one `creditId` throughout, which
/// is what the model requires of that feature's keys.
async fn seeded_emulator() -> MultiServiceRouter {
    let (router, engine) = standalone_emulator_with_engine();
    // A `credit/{creditId}/{option}` key names a credit the family holds, so
    // those credits go in the store exactly as the credit suites put them there.
    crate::credits::seed(
        &engine,
        CREDIT_IDS
            .iter()
            .map(|credit_id| crate::credits::credit(credit_id, crate::billing_views::ACCOUNT_ID))
            .collect(),
    );
    update(
        &router,
        CREDIT_FEATURE,
        &[
            ("credit/1/status", "ENABLED"),
            ("credit/1/sharing", "DISABLED"),
            ("credit/1/mode", "ENABLED"),
        ],
    )
    .await;
    update(&router, CREDIT_FEATURE, &[("credit/7/status", "DISABLED")]).await;
    update(
        &router,
        BENEFIT_FEATURE,
        &[
            (
                "benefit/ri/AAA/sharing/mode/prioritized",
                "ENABLED",
            ),
            ("benefit/ri/AAA/sharing/ruleName/team", "ENABLED"),
        ],
    )
    .await;
    router
}

/// One row of the filter table: the feature read, the values the one filter
/// carries, and the entries the read must report whether or not the filter
/// spells its `name` out.
struct Row {
    case: &'static str,
    feature: &'static str,
    values: Vec<String>,
    expected: Vec<(String, String)>,
}

/// `(key, value)` as the table spells it.
fn entry(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

fn rows() -> Vec<Row> {
    // Ten values — the modelled `BillingFeatureFilterValues` maximum — of which
    // two name a credit the store holds keys for.
    let mut ten_values = vec!["credit/1".to_string(), "credit/7".to_string()];
    ten_values.extend((0..8).map(|index| format!("credit/90000{index}")));
    vec![
        Row {
            case: "the credit its keys are scoped under",
            feature: CREDIT_FEATURE,
            values: vec!["credit/1".to_string()],
            expected: vec![
                entry("credit/1/mode", "ENABLED"),
                entry("credit/1/sharing", "DISABLED"),
                entry("credit/1/status", "ENABLED"),
            ],
        },
        Row {
            case: "the same credit, spelled with leading zeros",
            feature: CREDIT_FEATURE,
            values: vec!["credit/0001".to_string()],
            expected: vec![
                entry("credit/1/mode", "ENABLED"),
                entry("credit/1/sharing", "DISABLED"),
                entry("credit/1/status", "ENABLED"),
            ],
        },
        Row {
            case: "both credits the store holds keys for",
            feature: CREDIT_FEATURE,
            values: vec!["credit/1".to_string(), "credit/007".to_string()],
            expected: vec![
                entry("credit/1/mode", "ENABLED"),
                entry("credit/1/sharing", "DISABLED"),
                entry("credit/1/status", "ENABLED"),
                entry("credit/7/status", "DISABLED"),
            ],
        },
        Row {
            case: "a credit the store holds no key for",
            feature: CREDIT_FEATURE,
            values: vec!["credit/900".to_string()],
            expected: vec![],
        },
        Row {
            case: "ten values, two of them naming a credit with keys",
            feature: CREDIT_FEATURE,
            values: ten_values,
            expected: vec![
                entry("credit/1/mode", "ENABLED"),
                entry("credit/1/sharing", "DISABLED"),
                entry("credit/1/status", "ENABLED"),
                entry("credit/7/status", "DISABLED"),
            ],
        },
        Row {
            case: "a benefit identifier, which names every key of that benefit",
            feature: BENEFIT_FEATURE,
            values: vec![BENEFIT_IDENTIFIER.to_string()],
            expected: vec![
                entry("benefit/ri/AAA/sharing/mode/prioritized", "ENABLED"),
                entry("benefit/ri/AAA/sharing/ruleName/team", "ENABLED"),
            ],
        },
        Row {
            case: "a benefit nothing is stored for",
            feature: BENEFIT_FEATURE,
            values: vec!["benefit/sp/BBB".to_string()],
            expected: vec![],
        },
    ]
}

#[tokio::test]
async fn a_filter_that_omits_the_optional_name_narrows_by_its_values() {
    let router = seeded_emulator().await;
    for row in rows() {
        let named = read(&router, &request(row.feature, &row.values, true), row.case).await;
        assert_eq!(
            named, row.expected,
            "case {:?}: expected the named filter to select the entries it names, got {named:?}",
            row.case
        );
        let nameless = read(&router, &request(row.feature, &row.values, false), row.case).await;
        assert_eq!(
            nameless, row.expected,
            "case {:?}: expected a filter omitting its name to select the same entries, got {nameless:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_filter_carrying_no_value_narrows_nothing_whether_or_not_it_is_named() {
    let router = seeded_emulator().await;
    // A filter that names nothing to match narrows nothing, so the read reports
    // the feature's whole set — the rows are the forms such a filter takes. The
    // benefit feature is not among them: its filter is REQUIRED to name exactly
    // one benefit (`tests/all/benefit_level_sharing_filter.rs`).
    let unfiltered = read(
        &router,
        &json!({ "features": [CREDIT_FEATURE] }),
        CREDIT_FEATURE,
    )
    .await;
    assert!(
        !unfiltered.is_empty(),
        "case {CREDIT_FEATURE:?}: expected the feature to hold entries, got {unfiltered:?}"
    );
    for (case, filter) in [
        ("the filter names nothing at all", json!({})),
        (
            "the filter names only its name",
            json!({ "name": "PREFERENCE_KEY" }),
        ),
    ] {
        let reported = read(
            &router,
            &json!({ "features": [CREDIT_FEATURE], "filters": [filter] }),
            case,
        )
        .await;
        assert_eq!(
            reported, unfiltered,
            "case {case:?}: expected the whole set, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_filter_omitting_its_name_pages_the_selection_it_names() {
    let router = seeded_emulator().await;
    let values: Vec<String> = vec!["credit/1".to_string()];
    let expected = vec![
        entry("credit/1/mode", "ENABLED"),
        entry("credit/1/sharing", "DISABLED"),
        entry("credit/1/status", "ENABLED"),
    ];

    // One entry to a page: the walk reports exactly the selected entries, so the
    // filter narrows every page of it, not just the first.
    for page_size in [1_u64, 2, 50] {
        let case = format!("{page_size} selected entries to a page");
        let mut body = request(CREDIT_FEATURE, &values, false);
        body["maxResults"] = json!(page_size);
        let mut walked: Vec<(String, String)> = Vec::new();
        for taken in 0..MAX_PAGES {
            let (status, reply) = call(&router, "GetBillingPreferences", &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the page to succeed, got {status} {reply:?}"
            );
            walked.extend(reported(&reply));
            match reply.get("nextToken").and_then(Value::as_str) {
                Some(token) => body["nextToken"] = json!(token),
                None => break,
            }
            assert!(
                taken + 1 < MAX_PAGES,
                "case {case:?}: the walk must terminate, got {MAX_PAGES} pages"
            );
        }
        assert_eq!(
            walked, expected,
            "case {case:?}: expected every selected entry exactly once in key order, got {walked:?}"
        );
    }

    // The two filter forms select the SAME entries, so a token one of them
    // minted continues the walk for the other: a page boundary is a position in
    // the selection, and both forms name one selection.
    let mut nameless = request(CREDIT_FEATURE, &values, false);
    nameless["maxResults"] = json!(1);
    let (status, reply) = call(&router, "GetBillingPreferences", &nameless).await;
    assert_eq!(
        status, 200,
        "case \"the nameless first page\": expected the page to succeed, got {status} {reply:?}"
    );
    let token = reply
        .get("nextToken")
        .and_then(Value::as_str)
        .expect("a selection of three entries taken one to a page has a second page")
        .to_string();
    let mut named = request(CREDIT_FEATURE, &values, true);
    named["maxResults"] = json!(1);
    named["nextToken"] = json!(token);
    let continued = read(&router, &named, "the named form continues the walk").await;
    assert_eq!(
        continued,
        vec![entry("credit/1/sharing", "DISABLED")],
        "case \"the named form continues the walk\": expected the entry after the boundary, got {continued:?}"
    );
}

#[tokio::test]
async fn a_filter_naming_an_unsupported_filter_name_is_still_refused() {
    let router = seeded_emulator().await;
    // `BillingFeatureFilterName` declares exactly one value, so a name the model
    // does not declare is a bad request — including one that differs only in
    // case.
    for name in ["BOGUS", "preference_key", "PREFERENCE_KEYS", ""] {
        let (status, body) = call(
            &router,
            "GetBillingPreferences",
            &json!({
                "features": [CREDIT_FEATURE],
                "filters": [{ "name": name, "value": ["credit/1"] }],
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected HTTP 400 for a filter name this service does not support, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {name:?}: expected ValidationException, got {body:?}"
        );
    }
}
