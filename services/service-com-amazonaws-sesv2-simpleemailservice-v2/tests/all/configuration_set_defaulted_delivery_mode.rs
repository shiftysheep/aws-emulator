// SPDX-License-Identifier: CC0-1.0

//! Which configuration sets a read reports `DeliveryOptions` for, and what is inside it.
//!
//! The rule under test, in one sentence: a read of an existing configuration set always reports
//! the `DeliveryOptions` structure — a set is delivered under some delivery configuration from
//! the moment it exists, so the structure is there whether or not a write ever configured a
//! member of it (recorded response) — stating the members a write configured and, always, the
//! shared-pool delivery mode the set is delivered under, which for a set that stated none is the
//! `ACCOUNT` value the member documents for exactly that case ("if you don't specify a value,
//! the configuration set uses the shared pool delivery mode of your account"); a member the
//! model gives no such value for is absent where no write stated it, rather than standing for
//! what a send falls back to.
//!
//! What a set that DOES carry a delivery configuration reports, member for member and through
//! each operation that writes one, is the sibling [`crate::configuration_set_reported_defaults`]
//! and [`crate::configuration_set_option_writes`] suites' table; this one is about the structure
//! itself and the mode every read of it states.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so what is asserted is the body an SESv2 client reads.
//!
//! The rows span what the rule generalises over: HOW the set came to have no delivery
//! configuration of its own (created naming no delivery object at all, created naming an empty
//! one, created naming each of the other option objects instead, and written back to none by a
//! `PutConfigurationSetDeliveryOptions` that states no member), with sets that DO state a
//! delivery configuration created beside them — another member alone, and each value the mode's
//! own enum declares — so a reader that loses a member, one that invents members inside the
//! structure and one that overwrites a stated mode with the defaulted value all fail.

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::ops::types::SHARED_POOL_DELIVERY_MODE_VALUES;

use crate::configuration_sets::{
    reported_delivery_options, Ses, DEFAULTED_SHARED_POOL_DELIVERY_MODE,
};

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

/// The `DeliveryOptions` the read of `set` reports, or `Value::Null` where it reports none.
async fn reported(ses: &Ses, set: &str) -> Value {
    ses.get_set(set).await.member("DeliveryOptions")
}

#[tokio::test]
async fn a_set_that_states_no_mode_is_read_back_under_the_accounts_mode() {
    let ses = Ses::new();

    // (case, the create body, the delivery options to write afterwards when the row covers the
    // per-option write). None of these rows leaves the set stating a mode of its own, so each
    // one reads back under the defaulted value — whatever else the create configured.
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

    // The whole structure such a set reports: the documented mode and nothing else, since none
    // of these rows configured a member the model gives no defaulted value for.
    let defaulted = json!({"SharedPoolDeliveryMode": DEFAULTED_SHARED_POOL_DELIVERY_MODE});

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
            answered, defaulted,
            "case {case:?}: expected the delivery structure {defaulted:?}, got {answered:?}"
        );
        // A read reports the set without changing it, so the next read reports the same.
        let again = reported(&ses, set).await;
        assert_eq!(
            again, defaulted,
            "case {case:?}: a read must leave the set as it was, got {again:?}"
        );
    }

    // Sets that DO state a delivery configuration, created beside them, report their own — so
    // the rows above pin the defaulted mode rather than a reader that loses or invents members.
    let mut stated: Vec<(String, Value)> = vec![(
        "delivering".to_string(),
        json!({"TlsPolicy": "REQUIRE"}),
    )];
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

    // And the sets beside them still state no configuration of their own.
    for (case, body, _) in &rows {
        let set = body["ConfigurationSetName"].as_str().unwrap_or_default();
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered, defaulted,
            "case {case:?}: another set's delivery configuration is not this one's, got \
             {answered:?}"
        );
    }
}
