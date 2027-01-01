// SPDX-License-Identifier: CC0-1.0

//! Which feature a `GetBillingPreferences` request may narrow with `filters`, and
//! what one value of that filter has to identify, over the awsJson1_0 wire.
//!
//! Every assertion here is about ONE rule: the `filters` member is read against
//! the FEATURE the request names
//! (`smithy_query(query="doc", shape="GetBillingPreferencesRequest",
//! member="filters")` states the filter's rule per feature, and
//! `smithy_query(query="doc", shape="UpdateBillingPreferencesRequest",
//! member="billingPreferencesPerKey")` states which features have keys belonging
//! to an individual resource):
//!
//! * the two features whose preference keys belong to a resource — the one whose
//!   keys "must reference the same `creditId`" and the one whose keys "must
//!   reference the same Reserved Instance or Savings Plan" — take a filter, whose
//!   values identify that resource;
//! * every other feature's preferences are the account's own settings, reported
//!   whole ("`GetBillingPreferences` returns the group key that is in effect"),
//!   so filter input sent against one is REFUSED rather than dropped, which would
//!   answer a page the filter never narrowed;
//! * a value of the credit feature's filter has to identify a credit: its form is
//!   the `credit/{creditId}` prefix that feature's keys are scoped under — the
//!   same relation the benefit feature's filter value has to its keys — and the
//!   id it carries has to be one a credit ID can BE, since the same id travels as
//!   a `Long` elsewhere in this service. Whether a credit is STORED under it is
//!   not asked: a filter naming an entry the store has not got selects nothing,
//!   which is an empty page.
//!
//! The tables span what the rule generalises over: every `BillingFeature` the
//! model declares, the FORM the filter takes (named, nameless, carrying one
//! value, several values, or none at all), and — for the credit identifier — the
//! forms a value that is NOT one takes (another feature's identifier form, a
//! whole key, a bare id, an id segment that is no `CreditId`) and the spelling of
//! the id it carries (plain, padded with leading zeros, at the published bound
//! and one past it, at the modelled length maximum and one past that).
//!
//! The harness (`call`, `error_code`, `emulator_with_engine`) is the one
//! `billing_views.rs` owns; the caller it records manages an organization, so
//! the organization-wide features reach the filter rule rather than the access
//! gate (pinned in `tests/all/billing_feature_access.rs`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, error_code, emulator_with_engine, ACCOUNT_ID};

/// Every `BillingFeature` the model declares
/// (`ops::types::BILLING_FEATURE_VALUES`).
const ALL_FEATURES: &[&str] = &[
    "BENEFIT_LEVEL_SHARING",
    "BILLING_ALERTS",
    "CREDIT_LEVEL_SHARING",
    "CREDIT_PREFERENCE_OPTIONS",
    "CREDIT_SHARING",
    "CREDIT_SHARING_HISTORY",
    "RI_SHARING",
    "RI_SHARING_HISTORY",
];

/// The feature whose preference keys belong to a single credit.
const CREDIT_FEATURE: &str = "CREDIT_PREFERENCE_OPTIONS";

/// The feature whose preference keys belong to a single Reserved Instance or
/// Savings Plan.
const BENEFIT_FEATURE: &str = "BENEFIT_LEVEL_SHARING";

/// The whole sentence a read refuses filter input it cannot apply with — written
/// out here, independently of the service code that builds it.
const FILTER_NOT_ALLOWED: &str = "Filter input not allowed";

/// The `reason` that refusal carries.
const FILTERING_UNSUPPORTED: &str = "Filtering unsupported for this feature";

/// What the one `fieldList` entry beside it says about the member it names.
const FILTER_UNSUPPORTED_FIELD: &str = "unsupported";

/// The `ValidationExceptionReason` a refusal about one request member carries.
const FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// The whole sentence a read refuses a filter value outside the form a value of
/// the credit feature's filter takes.
const FILTER_VALUE_OFF_FORM: &str =
    "PREFERENCE_KEY filter must match pattern: credit/{creditId}";

/// The fixed first half of the sentence refusing an identifier that can name no
/// credit; the identifier the request carried completes it.
const INVALID_CREDIT_ID: &str = "Invalid credit ID: ";

/// The largest number a credit ID can denote: the same id travels as a `Long`
/// through `GetCreditAllocationHistory$creditId`
/// (`smithy_query(query="operation", operation="GetCreditAllocationHistory")`),
/// so the ids this service can issue are the ones that type holds.
const MAX_CREDIT_ID_NUMBER: u128 = i64::MAX as u128;

/// The credit the ledger holds, so a value naming it selects its keys; the rule
/// does not depend on it, which the rows naming a credit the ledger has not got
/// show.
const STORED_CREDIT_ID: &str = "42";

/// A world holding one credit and nothing else: every feature's preferences are
/// empty, which is deliberate — a refusal of filter input must not depend on the
/// feature having an entry to filter.
fn world() -> MultiServiceRouter {
    let (router, engine) = emulator_with_engine();
    crate::credits::seed(
        &engine,
        vec![crate::credits::credit(STORED_CREDIT_ID, ACCOUNT_ID)],
    );
    router
}

/// The `fieldList` entries a refusal carries, as `(name, message)` pairs.
fn fields(body: &Value) -> Vec<(String, String)> {
    body["fieldList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["name"].as_str().unwrap_or_default().to_string(),
                entry["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The forms filter input takes, as the `filters` member each sends: a named
/// filter carrying one value, a nameless one, one carrying several values, one
/// carrying none, and one naming nothing at all.
fn filter_forms() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a named filter carrying one value",
            json!([{ "name": "PREFERENCE_KEY", "value": ["sharing"] }]),
        ),
        (
            "a filter that omits its name",
            json!([{ "value": ["sharing"] }]),
        ),
        (
            "a filter carrying several values",
            json!([{ "name": "PREFERENCE_KEY", "value": ["sharing", "open-sharing"] }]),
        ),
        (
            "a filter carrying no value",
            json!([{ "name": "PREFERENCE_KEY" }]),
        ),
        ("a filter naming nothing at all", json!([{}])),
    ]
}

#[tokio::test]
async fn a_feature_whose_preferences_are_the_accounts_own_refuses_filter_input() {
    let router = world();
    let narrowable = [CREDIT_FEATURE, BENEFIT_FEATURE];

    for feature in ALL_FEATURES {
        if narrowable.contains(feature) {
            continue;
        }
        // The control: the very same read, with no filter, is answered — so the
        // refusal below is about the filter and not about the feature.
        let (status, answered) = call(
            &router,
            "GetBillingPreferences",
            &json!({ "features": [feature] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {feature:?}: expected an unfiltered read to be answered, got {status} \
             {answered:?}"
        );

        for (form, filters) in filter_forms() {
            let case = format!("{feature}, {form}");
            let (status, refused) = call(
                &router,
                "GetBillingPreferences",
                &json!({ "features": [feature], "filters": filters }),
            )
            .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} {refused:?}"
            );
            assert_eq!(
                refused["message"].as_str(),
                Some(FILTER_NOT_ALLOWED),
                "case {case:?}: expected {FILTER_NOT_ALLOWED:?}, got {refused:?}"
            );
            assert_eq!(
                refused["reason"].as_str(),
                Some(FILTERING_UNSUPPORTED),
                "case {case:?}: expected reason {FILTERING_UNSUPPORTED:?}, got {refused:?}"
            );
            assert_eq!(
                fields(&refused),
                vec![(
                    "filters".to_string(),
                    FILTER_UNSUPPORTED_FIELD.to_string()
                )],
                "case {case:?}: expected the one fieldList entry naming the member, got {refused:?}"
            );
            assert!(
                refused["billingPreferences"].is_null(),
                "case {case:?}: a refused read reports no preference, got {refused:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_filter_value_outside_the_form_it_takes_is_refused() {
    let router = world();
    // A value of this filter identifies the credit whose keys it selects, and
    // that is the only thing it can be. The rows span the forms a value that is
    // not one takes: another feature's identifier form, a key the same feature
    // stores, a bare id with no prefix, a prefix with no id, an id segment that
    // is no `CreditId` at all, and one longer than the modelled `CreditId`
    // (1..32 characters of `^[0-9]+$`).
    let too_long = "9".repeat(33);
    let rows: Vec<(&str, String)> = vec![
        (
            "the benefit feature's identifier form",
            "benefit/ri/AAA".to_string(),
        ),
        (
            "a whole key of a credit",
            format!("credit/{STORED_CREDIT_ID}/status"),
        ),
        (
            "a bare id, with no prefix at all",
            STORED_CREDIT_ID.to_string(),
        ),
        ("a key of no feature", "open-sharing".to_string()),
        ("the prefix with no id", "credit/".to_string()),
        ("an id segment that is no credit id", "credit/none".to_string()),
        (
            "an id one character past the modelled length maximum",
            format!("credit/{too_long}"),
        ),
    ];

    for (case, value) in rows {
        let (status, refused) = call(
            &router,
            "GetBillingPreferences",
            &json!({
                "features": [CREDIT_FEATURE],
                "filters": [{ "name": "PREFERENCE_KEY", "value": [value] }],
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException for {value:?}, got {status} \
             {refused:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(FILTER_VALUE_OFF_FORM),
            "case {case:?}: expected {FILTER_VALUE_OFF_FORM:?}, got {refused:?}"
        );
        assert_eq!(
            refused["reason"].as_str(),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: expected reason {FIELD_VALIDATION_FAILED:?}, got {refused:?}"
        );
        assert!(
            refused["fieldList"].is_null(),
            "case {case:?}: the refusal states the form rather than a field, got {refused:?}"
        );
        assert!(
            refused["billingPreferences"].is_null(),
            "case {case:?}: a refused read reports no preference, got {refused:?}"
        );
    }
}

#[tokio::test]
async fn an_identifier_carrying_an_id_no_credit_id_can_be_is_refused() {
    let router = world();
    // The id a value carries has to be one a credit ID can BE: the same id
    // travels as a `Long` elsewhere in this service, so an id whose digits
    // denote a larger number names no credit however the ledger grows. The rows
    // are the published bound and one past it, in both spellings an id takes,
    // and the largest id the modelled `CreditId` length admits.
    let past_the_bound = (MAX_CREDIT_ID_NUMBER + 1).to_string();
    let longest = "9".repeat(32);
    let rows: Vec<(&str, String, String)> = vec![
        (
            "one past the largest number a credit id can denote",
            format!("credit/{past_the_bound}"),
            past_the_bound.clone(),
        ),
        (
            "the same number padded with leading zeros",
            format!("credit/000{past_the_bound}"),
            format!("000{past_the_bound}"),
        ),
        (
            "the largest id the modelled length admits",
            format!("credit/{longest}"),
            longest,
        ),
    ];

    for (case, value, stated) in rows {
        let (status, refused) = call(
            &router,
            "GetBillingPreferences",
            &json!({
                "features": [CREDIT_FEATURE],
                "filters": [{ "name": "PREFERENCE_KEY", "value": [value] }],
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException for {value:?}, got {status} \
             {refused:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(format!("{INVALID_CREDIT_ID}{stated}").as_str()),
            "case {case:?}: expected the identifier {stated:?} stated, got {refused:?}"
        );
        assert_eq!(
            refused["reason"].as_str(),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: expected reason {FIELD_VALIDATION_FAILED:?}, got {refused:?}"
        );
        assert!(
            refused["fieldList"].is_null(),
            "case {case:?}: the refusal states the identifier rather than a field, got \
             {refused:?}"
        );
    }

    // One value out of several deciding the whole request: a filter that names
    // the stored credit AND an identifier no credit id can be is refused too, so
    // no page is built from the half of it that would have selected.
    let (status, refused) = call(
        &router,
        "GetBillingPreferences",
        &json!({
            "features": [CREDIT_FEATURE],
            "filters": [{
                "name": "PREFERENCE_KEY",
                "value": [
                    format!("credit/{STORED_CREDIT_ID}"),
                    format!("credit/{past_the_bound}"),
                ],
            }],
        }),
    )
    .await;
    assert_eq!(
        (status, refused["message"].as_str()),
        (
            400,
            Some(format!("{INVALID_CREDIT_ID}{past_the_bound}").as_str())
        ),
        "case \"one value no credit id can be among several\": expected the refusal, got \
         {status} {refused:?}"
    );
}

#[tokio::test]
async fn an_identifier_naming_a_credit_id_is_answered() {
    let router = world();
    // The control for the two rules above: a value in the form, carrying an id a
    // credit ID can be, is ANSWERED — whether or not the ledger holds a credit
    // under it, because a filter naming an entry the store has not got selects
    // nothing, which is the empty page. The rows span both spellings of the
    // stored credit's id, an id the ledger holds nothing under, and the largest
    // number a credit id can denote.
    for (case, value) in [
        (
            "the identifier of the credit the ledger holds",
            format!("credit/{STORED_CREDIT_ID}"),
        ),
        (
            "the same identifier with leading zeros",
            "credit/00042".to_string(),
        ),
        (
            "an identifier the ledger holds no credit under",
            "credit/9000001".to_string(),
        ),
        (
            "the largest number a credit id can denote",
            format!("credit/{MAX_CREDIT_ID_NUMBER}"),
        ),
    ] {
        let (status, answered) = call(
            &router,
            "GetBillingPreferences",
            &json!({
                "features": [CREDIT_FEATURE],
                "filters": [{ "name": "PREFERENCE_KEY", "value": [value] }],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to be answered, got {status} {answered:?}"
        );
        assert_eq!(
            answered["billingPreferences"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected the empty page of a credit with no preference, got \
             {answered:?}"
        );
    }
}
