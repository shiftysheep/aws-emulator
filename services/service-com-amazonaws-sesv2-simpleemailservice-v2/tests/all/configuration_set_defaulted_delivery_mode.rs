// SPDX-License-Identifier: CC0-1.0

//! Which configuration sets a read reports `DeliveryOptions` for, and what is inside it.
//!
//! The rule under test, in one sentence: a read of a configuration set reports the
//! `DeliveryOptions` structure for EVERY set — a set that carries a delivery configuration of
//! its own is read back with the members that configured it, and a set no write configured
//! delivery for follows the account's delivery behaviour, which the read states as the
//! shared-pool delivery mode alone (RECORDED: a set created naming no delivery object is read
//! back with `DeliveryOptions` carrying that mode and no other member) — and the mode every
//! read states for a configuration that names none is the `ACCOUNT` value the member documents
//! for exactly that case ("if you don't specify a value, the configuration set uses the shared
//! pool delivery mode of your account").
//!
//! What a set that DOES carry a delivery configuration reports, member for member and through
//! each operation that writes one, is the sibling [`crate::configuration_set_reported_defaults`]
//! and [`crate::configuration_set_option_writes`] suites' table; this one is about what a set
//! that configured no delivery of its own reports and the mode every read of one states.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so what is asserted is the body an SESv2 client reads.
//!
//! The rows span what the rule generalises over: HOW the set came to have no delivery
//! configuration of its own (created naming no delivery object at all, created naming an empty
//! one, created naming each of the other option objects instead, and written back to none by a
//! `PutConfigurationSetDeliveryOptions` that states no member), with sets that DO state a
//! delivery configuration created beside them — each member that may stand alone, and each
//! value the mode's own enum declares — so a reader that drops the structure for a set that
//! configured nothing, one that loses it for a set that configured something, one that invents
//! members inside it and one that overwrites a stated mode with the defaulted value all fail.

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::ops::types::SHARED_POOL_DELIVERY_MODE_VALUES;

use crate::configuration_sets::{reported_delivery_options, Ses};

/// Create the set `body` names, asserting the modelled 200.
async fn create(ses: &Ses, case: &str, body: Value) {
    let created = ses.create_set(body).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected 200 from CreateConfigurationSet, got {} ({})",
        created.status,
        created.message()
    );
}

/// The `DeliveryOptions` the read of `set` reports.
async fn reported(ses: &Ses, set: &str) -> Value {
    ses.get_set(set).await.member("DeliveryOptions")
}

#[tokio::test]
async fn a_set_that_configured_no_delivery_is_read_back_with_the_accounts_behaviour() {
    let ses = Ses::new();

    // (case, the create body, the delivery options to write afterwards when the row covers the
    // per-option write). None of these rows leaves the set carrying a delivery configuration of
    // its own, so each reports the account's behaviour — the shared-pool delivery mode alone —
    // whatever else the create configured.
    let rows: [(&str, Value, Option<Value>); 6] = [
        (
            "a create naming nothing but the name",
            json!({"ConfigurationSetName": "bare"}),
            None,
        ),
        (
            "a create naming a delivery object that states nothing",
            json!({"ConfigurationSetName": "empty-object", "DeliveryOptions": {}}),
            None,
        ),
        (
            "a create naming the reputation and sending switches",
            json!({
                "ConfigurationSetName": "switches",
                "ReputationOptions": {"ReputationMetricsEnabled": true},
                "SendingOptions": {"SendingEnabled": false},
            }),
            None,
        ),
        (
            "a create naming the suppression options",
            json!({
                "ConfigurationSetName": "suppressing",
                "SuppressionOptions": {"SuppressedReasons": ["BOUNCE"]},
            }),
            None,
        ),
        (
            "a create naming the VDM preferences",
            json!({
                "ConfigurationSetName": "vdm",
                "VdmOptions": {"DashboardOptions": {"EngagementMetrics": "ENABLED"}},
            }),
            None,
        ),
        (
            "a write that states no member over a configured set",
            json!({
                "ConfigurationSetName": "reset",
                "DeliveryOptions": {
                    "TlsPolicy": "REQUIRE",
                    "MaxDeliverySeconds": 900,
                    "SharedPoolDeliveryMode": "REGIONAL",
                },
            }),
            Some(json!({})),
        ),
    ];

    for (case, body, written) in &rows {
        let set = body["ConfigurationSetName"].as_str().unwrap_or_default();
        create(&ses, case, body.clone()).await;
        if let Some(body) = written.clone() {
            let reply = ses
                .call(
                    "PUT",
                    &format!("/v2/email/configuration-sets/{set}/delivery-options"),
                    Some(body),
                )
                .await;
            assert_eq!(
                reply.status,
                200,
                "case {case:?}: expected 200 from PutConfigurationSetDeliveryOptions, got {} ({})",
                reply.status,
                reply.message()
            );
        }
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered,
            reported_delivery_options(json!({})),
            "case {case:?}: a set that overrides no delivery behaviour must report the \
             account's own, got {answered:?}"
        );
        // A read reports the set without changing it, so the next read reports the same.
        let again = reported(&ses, set).await;
        assert_eq!(
            again,
            reported_delivery_options(json!({})),
            "case {case:?}: a read must leave the set as it was, got {again:?}"
        );
    }

    // Sets that DO state a delivery configuration, created beside them, report their own — so
    // the rows above pin the account's behaviour rather than a reader that reports one thing
    // for every set.
    let mut stated: Vec<(String, Value)> = vec![
        ("delivering".to_string(), json!({"TlsPolicy": "REQUIRE"})),
        (
            "delivering-window".to_string(),
            json!({"MaxDeliverySeconds": 900}),
        ),
    ];
    // One row per value the member's own enum declares
    // (`smithy_query(query="shape",shape="SharedPoolDeliveryMode")`: GLOBAL, REGIONAL, ACCOUNT),
    // the value a caller states to say the set follows the account included.
    for mode in SHARED_POOL_DELIVERY_MODE_VALUES {
        stated.push((
            format!("delivering-{}", mode.to_lowercase()),
            json!({"SharedPoolDeliveryMode": mode}),
        ));
    }
    for (set, options) in &stated {
        create(
            &ses,
            &format!("a create naming the delivery configuration {options:?}"),
            json!({"ConfigurationSetName": set, "DeliveryOptions": options}),
        )
        .await;
        let expected = reported_delivery_options(options.clone());
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered, expected,
            "case {set:?}: expected the configured delivery options {expected:?}, got \
             {answered:?}"
        );
    }

    // And the sets beside them still carry no delivery configuration of their own.
    for (case, body, _) in &rows {
        let set = body["ConfigurationSetName"].as_str().unwrap_or_default();
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered,
            reported_delivery_options(json!({})),
            "case {case:?}: another set's delivery configuration is not this one's, got \
             {answered:?}"
        );
    }
}

/// The names the rule is driven over: one character, the separators a set name may carry
/// (`-` and `_`, the ones this service admits beside alphanumerics), a digits-only name, and
/// one at the 64-character maximum a configuration set name may carry
/// (`crate::state::MAX_CONFIGURATION_SET_NAME_LEN`, the bound this service refuses a longer
/// name on) — the structure a read reports does not depend on any of it.
const NAMES: &[&str] = &[
    "a",
    "delivery-reported_set-1",
    "20261227",
    "a-configuration-set-name-long-enough-to-sit-at-the-wire-limit-64",
];

/// RULE: `DeliveryOptions` is reported by a read of EVERY configuration set, whatever its name
/// and whatever stage of its life it is read at — before anything configured delivery (the
/// account's behaviour: the shared-pool delivery mode alone), after a write configured members
/// of its own (those members, beside the mode), and after a write reset it to none (the
/// account's behaviour again).
///
/// Driven once per name, so the structure cannot be reported for one set and dropped for
/// another, and the members asserted at each stage are read back through `GetConfigurationSet`
/// rather than taken from the write's own answer.
#[tokio::test]
async fn every_configuration_set_reports_delivery_options_at_every_stage_of_its_life() {
    let ses = Ses::new();

    for name in NAMES {
        let case = format!("ConfigurationSetName={name:?}");
        create(&ses, &case, json!({"ConfigurationSetName": name})).await;

        // Nothing configured delivery for it yet: the set follows the account.
        let fresh = reported(&ses, name).await;
        assert_eq!(
            fresh,
            reported_delivery_options(json!({})),
            "case {case}: a freshly created set must report the account's delivery behaviour, \
             got {fresh:?}"
        );

        // A write of its own: the members it states, beside the mode every read states.
        let configured = json!({"TlsPolicy": "REQUIRE", "MaxDeliverySeconds": 900});
        let written = ses
            .call(
                "PUT",
                &format!("/v2/email/configuration-sets/{name}/delivery-options"),
                Some(configured.clone()),
            )
            .await;
        assert_eq!(
            written.status,
            200,
            "case {case}: expected 200 from PutConfigurationSetDeliveryOptions, got {} ({})",
            written.status,
            written.message()
        );
        let after_write = reported(&ses, name).await;
        assert_eq!(
            after_write,
            reported_delivery_options(configured.clone()),
            "case {case}: expected the configured members beside the account's mode, got \
             {after_write:?}"
        );

        // And a write that states no member resets the set to following the account, which the
        // read states the same way it did before anything configured delivery.
        let reset = ses
            .call(
                "PUT",
                &format!("/v2/email/configuration-sets/{name}/delivery-options"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            reset.status,
            200,
            "case {case}: expected 200 from the resetting PutConfigurationSetDeliveryOptions, \
             got {} ({})",
            reset.status,
            reset.message()
        );
        let after_reset = reported(&ses, name).await;
        assert_eq!(
            after_reset,
            reported_delivery_options(json!({})),
            "case {case}: a set reset to configuring no delivery must report the account's \
             delivery behaviour, got {after_reset:?}"
        );
    }
}
