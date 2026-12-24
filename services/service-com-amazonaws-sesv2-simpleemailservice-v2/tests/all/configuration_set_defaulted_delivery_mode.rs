// SPDX-License-Identifier: CC0-1.0

//! Which configuration sets a read reports `DeliveryOptions` for, and what is inside it.
//!
//! The rule under test, in one sentence: a read of an existing configuration set always reports
//! the `DeliveryOptions` structure — a set is delivered under some delivery configuration from
//! the moment it exists, so the structure is there whether or not a write ever configured a
//! member of it (recorded response) — carrying exactly the members a write configured and
//! nothing else, so a set nothing configured delivery for reads back as an EMPTY structure
//! rather than no member at all or one standing for what a send falls back to.
//!
//! What a set that DOES carry a delivery configuration reports, member for member and through
//! each operation that writes one, is the sibling [`crate::configuration_set_reported_defaults`]
//! and [`crate::configuration_set_option_writes`] suites' table; this one is about the presence
//! of the structure itself.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so what is asserted is the body an SESv2 client reads.
//!
//! The rows span what the rule generalises over: HOW the set came to have no delivery
//! configuration (created naming no delivery object at all, created naming an empty one,
//! created naming each of the other option objects instead, and written back to none by a
//! `PutConfigurationSetDeliveryOptions` that states no member), with a set that does configure
//! delivery created beside them, so a reader that lost the member and one that invents members
//! inside it both fail.

use serde_json::{json, Value};

use crate::configuration_sets::Ses;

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
async fn a_set_nothing_configured_delivery_for_reports_an_empty_delivery_options() {
    let ses = Ses::new();

    // (case, the create body, the delivery options to write afterwards when the row covers the
    // per-option write). None of these rows leaves the set with a configured member, so each
    // one reads back as the empty structure — whatever else the create configured.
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
                "DeliveryOptions": {"TlsPolicy": "REQUIRE", "MaxDeliverySeconds": 900},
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
            json!({}),
            "case {case:?}: expected an empty DeliveryOptions structure, got {answered:?}"
        );
        // A read reports the set without changing it, so the next read reports the same.
        let again = reported(&ses, set).await;
        assert_eq!(
            again,
            json!({}),
            "case {case:?}: a read must leave the set as it was, got {again:?}"
        );
    }

    // A set that DOES configure delivery, created beside them, reports its own configuration —
    // so the rows above pin an empty structure rather than a reader that lost the members.
    create(
        &ses,
        "a create naming a delivery configuration",
        json!({
            "ConfigurationSetName": "delivering",
            "DeliveryOptions": {"TlsPolicy": "REQUIRE"},
        }),
    )
    .await;
    let answered = reported(&ses, "delivering").await;
    assert_eq!(
        answered,
        json!({"TlsPolicy": "REQUIRE"}),
        "expected the created delivery configuration to be reported, got {answered:?}"
    );
    // And the sets beside it still report none of their own.
    for (case, body, _) in &rows {
        let set = body["ConfigurationSetName"].as_str().unwrap_or_default();
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered,
            json!({}),
            "case {case:?}: another set's delivery configuration is not this one's, got \
             {answered:?}"
        );
    }
}
