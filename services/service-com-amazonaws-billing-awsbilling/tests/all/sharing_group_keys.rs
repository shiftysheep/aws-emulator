// SPDX-License-Identifier: CC0-1.0

//! The ONE group key an account-group sharing feature is configured by, end to
//! end over the awsJson1_0 wire.
//!
//! One rule: for a feature whose account-group sharing the model configures with
//! a closed set of GROUP KEYS, those keys are mutually exclusive modes of one
//! setting, so a request names at most one of them ("Send exactly one of these
//! group keys with the value `ENABLED`") and putting one in effect takes every
//! other one out of effect, which is what lets `GetBillingPreferences` report
//! "the group key that is in effect"
//! (`smithy_query(query="doc", shape="UpdateBillingPreferencesRequest",
//! member="billingPreferencesPerKey")`).
//!
//! The rows span what the rule generalises over: both features the model
//! enumerates group keys for, every documented form of each — the key that
//! carries nothing and each prefix that carries a Cost Category ARN, including
//! the two prefixes documented for one feature alone — every unordered pair of
//! them, two different Cost Categories under one prefix, three keys at once, the
//! value each key carries, the order a request sends them in, and a feature the
//! model enumerates no group keys for, whose keys of the same spelling are
//! ordinary caller-chosen keys.
//!
//! The wire harness (`call`, `error_code`, `message`) and the organization
//! standing an organization-wide feature needs are the ones `billing_views.rs`,
//! `rejection_fidelity.rs` and `billing_feature_access.rs` own.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_feature_access::manage_an_organization;
use crate::billing_views::{call, error_code, ACCOUNT_ID};
use crate::rejection_fidelity::message;

/// The two `BillingFeature` values the model enumerates group keys for: "For
/// `RI_SHARING` and `CREDIT_SHARING`, you can share benefits by account group."
const GROUP_FEATURES: &[&str] = &["RI_SHARING", "CREDIT_SHARING"];

/// The feature whose group keys may also name a Cost Category of the
/// benefit-group resource type, which the model documents for it alone.
const RI_SHARING: &str = "RI_SHARING";

/// A Cost Category ARN, whose rules are the account groups a group key shares
/// by. Inside the modelled `PreferenceKey` pattern
/// (`^[-a-zA-Z0-9_\/\*: ]+$`), so the boundary validator admits the whole key.
const GROUPS_ARN: &str = "arn:aws:ce::000000000000:costcategory/teams";

/// A second Cost Category: another set of groups, so two keys under one prefix
/// are two different group settings.
const OTHER_GROUPS_ARN: &str = "arn:aws:ce::000000000000:costcategory/departments";

/// A key of a sharing feature the model leaves to the caller
/// (`PreferenceKey`'s "Format depends on the feature"): an account-list key
/// naming the account every request here authenticates as, which its own
/// consolidated billing family holds. No group key, so the rule never touches
/// it.
fn caller_chosen_key() -> String {
    format!("account/{ACCOUNT_ID}")
}

/// The group keys the model enumerates for `feature`, each spelled out from the
/// documented form.
///
/// Source: `UpdateBillingPreferencesRequest$billingPreferencesPerKey` —
/// "`open-sharing`", "`costcategory-prioritized/{costCategoryArn}`",
/// "`costcategory-restricted/{costCategoryArn}`", and, "For `RI_SHARING` … use
/// the `benefitgroup-prioritized/` or `benefitgroup-restricted/` prefix
/// instead".
fn group_keys(feature: &str) -> Vec<String> {
    let mut keys = vec![
        "open-sharing".to_string(),
        format!("costcategory-prioritized/{GROUPS_ARN}"),
        format!("costcategory-restricted/{GROUPS_ARN}"),
    ];
    if feature == RI_SHARING {
        keys.push(format!("benefitgroup-prioritized/{GROUPS_ARN}"));
        keys.push(format!("benefitgroup-restricted/{GROUPS_ARN}"));
    }
    keys
}

/// One router over ONE shared engine, with the caller managing an organization
/// — the standing an organization-wide feature's preferences are reachable
/// behind (`state::ORGANIZATION_SCOPED_FEATURES`, which `RI_SHARING` is one of).
/// The caller is the management account of its consolidated billing family by
/// default, which is what a sharing key requires of whoever sets it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    manage_an_organization(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// `UpdateBillingPreferences` for one feature and one or more key/value pairs.
async fn update(
    router: &MultiServiceRouter,
    feature: &str,
    pairs: &[(&str, &str)],
) -> (u16, Value) {
    let keys: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| json!({ "key": key, "value": value }))
        .collect();
    call(
        router,
        "UpdateBillingPreferences",
        &json!({ "feature": feature, "billingPreferencesPerKey": keys }),
    )
    .await
}

/// The `(key, value)` pairs `GetBillingPreferences` reports for one feature.
async fn stored(router: &MultiServiceRouter, feature: &str) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        "GetBillingPreferences",
        &json!({ "features": [feature] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {feature:?}: the preference read must answer, got {status} {body:?}"
    );
    body["billingPreferences"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            let field = |name: &str| entry[name].as_str().unwrap_or_default().to_string();
            (field("key"), field("value"))
        })
        .collect()
}

/// The group keys `GetBillingPreferences` reports as `ENABLED` for one feature —
/// the "group key that is in effect", of which there can be at most one.
async fn in_effect(router: &MultiServiceRouter, feature: &str) -> Vec<String> {
    let keys = group_keys(feature);
    stored(router, feature)
        .await
        .into_iter()
        .filter(|(key, value)| value == "ENABLED" && keys.contains(key))
        .map(|(key, _)| key)
        .collect()
}

/// Every unordered pair of `keys`, as `(first, second)` in request order.
fn pairs_of(keys: &[String]) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for (index, first) in keys.iter().enumerate() {
        for second in &keys[index + 1..] {
            pairs.push((first.clone(), second.clone()));
        }
    }
    pairs
}

#[tokio::test]
async fn two_group_keys_in_one_request_are_refused() {
    for feature in GROUP_FEATURES {
        let keys = group_keys(feature);
        // Every unordered pair of the feature's documented group keys, plus two
        // Cost Categories under one prefix (two different group settings) and
        // one pair sent in both orders with the second key DISABLED: whichever
        // two modes a request names, it names two at once.
        let mut rows = pairs_of(&keys);
        rows.push((
            format!("costcategory-restricted/{GROUPS_ARN}"),
            format!("costcategory-restricted/{OTHER_GROUPS_ARN}"),
        ));
        for (first, second) in rows {
            for value in ["ENABLED", "DISABLED"] {
                let router = emulator();
                let (status, body) = update(
                    &router,
                    feature,
                    &[(first.as_str(), "ENABLED"), (second.as_str(), value)],
                )
                .await;
                let case = format!("{feature} {first} with {second}={value}");
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: expected the modeled refusal, got {status} {body:?}"
                );
                let stated = message(&body);
                for named in [first.as_str(), second.as_str(), *feature] {
                    assert!(
                        stated.contains(named),
                        "case {case:?}: the refusal names {named:?}, got {stated:?}"
                    );
                }
                assert_eq!(
                    stored(&router, feature).await,
                    Vec::new(),
                    "case {case:?}: a refused request stores nothing"
                );
            }
        }
    }
}

#[tokio::test]
async fn three_group_keys_in_one_request_are_refused() {
    for feature in GROUP_FEATURES {
        let router = emulator();
        let keys = group_keys(feature);
        let pairs: Vec<(&str, &str)> = keys
            .iter()
            .take(3)
            .map(|key| (key.as_str(), "ENABLED"))
            .collect();
        let (status, body) = update(&router, feature, &pairs).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {feature:?}: three group keys at once are refused, got {status} {body:?}"
        );
        assert_eq!(
            stored(&router, feature).await,
            Vec::new(),
            "case {feature:?}: a refused request stores nothing"
        );
    }
}

#[tokio::test]
async fn one_group_key_is_accepted_and_read_back() {
    for feature in GROUP_FEATURES {
        for key in group_keys(feature) {
            let router = emulator();
            // The one group key, beside a key the model leaves to the caller:
            // the rule is about the enumerated keys, so a request may carry any
            // number of the others with it.
            let caller_key = caller_chosen_key();
            let (status, body) = update(
                &router,
                feature,
                &[(key.as_str(), "ENABLED"), (caller_key.as_str(), "ENABLED")],
            )
            .await;
            let case = format!("{feature} {key}");
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to succeed, got {status} {body:?}"
            );
            let mut expected = vec![
                (key.clone(), "ENABLED".to_string()),
                (caller_key.clone(), "ENABLED".to_string()),
            ];
            expected.sort();
            assert_eq!(
                stored(&router, feature).await,
                expected,
                "case {case:?}: expected the group key and the caller's key read back"
            );
            assert_eq!(
                in_effect(&router, feature).await,
                vec![key.clone()],
                "case {case:?}: expected exactly that group key in effect"
            );
        }
    }
}

#[tokio::test]
async fn enabling_a_group_key_takes_every_other_one_out_of_effect() {
    for feature in GROUP_FEATURES {
        let router = emulator();
        let caller_key = caller_chosen_key();
        let (status, body) = update(&router, feature, &[(caller_key.as_str(), "ENABLED")]).await;
        assert_eq!(
            status, 200,
            "case {feature:?}: the caller's own key is set first, got {status} {body:?}"
        );
        // Each documented mode in turn, each in its own request: after every one
        // of them the feature reports exactly one group key in effect — the one
        // the last request enabled.
        for key in group_keys(feature) {
            let case = format!("{feature} {key}");
            let (status, body) = update(&router, feature, &[(key.as_str(), "ENABLED")]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to succeed, got {status} {body:?}"
            );
            assert_eq!(
                in_effect(&router, feature).await,
                vec![key.clone()],
                "case {case:?}: expected only the group key just enabled in effect"
            );
            // Every superseded mode is reported, and reported as not in effect;
            // a key the model leaves to the caller is untouched by the
            // supersession.
            let reported = stored(&router, feature).await;
            for (stored_key, value) in &reported {
                let expected = if stored_key == &key || stored_key == &caller_key {
                    "ENABLED"
                } else {
                    "DISABLED"
                };
                assert_eq!(
                    value, expected,
                    "case {case:?}: expected {stored_key:?} to read {expected}, got {reported:?}"
                );
            }
        }

        // Taking the last mode out of effect says nothing about the others, so
        // the feature is left with no group key in effect at all.
        let last = group_keys(feature).last().cloned().unwrap_or_default();
        let (status, body) = update(&router, feature, &[(last.as_str(), "DISABLED")]).await;
        assert_eq!(
            status, 200,
            "case {feature:?}: disabling a group key succeeds, got {status} {body:?}"
        );
        assert_eq!(
            in_effect(&router, feature).await,
            Vec::<String>::new(),
            "case {feature:?}: expected no group key in effect"
        );
    }
}

#[tokio::test]
async fn a_superseded_group_key_is_a_recorded_change() {
    // `BILLING_FEATURE_VALUES` pairs each of these features with the history
    // feature that reports its changes, and taking a mode out of effect IS a
    // change to that key: the history reports it like any other.
    for (feature, history) in [
        ("RI_SHARING", "RI_SHARING_HISTORY"),
        ("CREDIT_SHARING", "CREDIT_SHARING_HISTORY"),
    ] {
        let router = emulator();
        let keys = group_keys(feature);
        let (first, second) = (keys[0].clone(), keys[2].clone());
        for key in [&first, &second] {
            let (status, body) = update(&router, feature, &[(key.as_str(), "ENABLED")]).await;
            assert_eq!(
                status, 200,
                "case {feature:?}: expected the update to succeed, got {status} {body:?}"
            );
        }
        assert_eq!(
            stored(&router, history).await,
            vec![
                (first.clone(), "ENABLED".to_string()),
                (second.clone(), "ENABLED".to_string()),
                (first.clone(), "DISABLED".to_string()),
            ],
            "case {feature:?}: expected the supersession recorded oldest first"
        );
    }
}

#[tokio::test]
async fn a_feature_the_model_enumerates_no_group_keys_for_keeps_every_key() {
    // The rule is scoped to the features the quoted sentences name, so under
    // every other feature a key of the same spelling is one the model leaves to
    // the caller ("Format depends on the feature"): several of them in one
    // request are several keys, not several modes of one setting. The
    // `benefitgroup-` prefixes are documented for `RI_SHARING` alone, so under
    // `CREDIT_SHARING` they are caller-chosen keys too.
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "CREDIT_LEVEL_SHARING",
            vec![
                "open-sharing".to_string(),
                format!("costcategory-restricted/{GROUPS_ARN}"),
            ],
        ),
        (
            "BILLING_ALERTS",
            vec![
                "open-sharing".to_string(),
                format!("costcategory-prioritized/{GROUPS_ARN}"),
            ],
        ),
        (
            "CREDIT_SHARING",
            vec![
                format!("benefitgroup-prioritized/{GROUPS_ARN}"),
                format!("benefitgroup-restricted/{GROUPS_ARN}"),
            ],
        ),
    ];
    for (feature, keys) in rows {
        let router = emulator();
        let pairs: Vec<(&str, &str)> = keys.iter().map(|key| (key.as_str(), "ENABLED")).collect();
        let (status, body) = update(&router, feature, &pairs).await;
        assert_eq!(
            status, 200,
            "case {feature:?}: expected the update to succeed, got {status} {body:?}"
        );
        let mut expected: Vec<(String, String)> = keys
            .iter()
            .map(|key| (key.clone(), "ENABLED".to_string()))
            .collect();
        expected.sort();
        assert_eq!(
            stored(&router, feature).await,
            expected,
            "case {feature:?}: expected every key the request named to be stored"
        );
    }
}
