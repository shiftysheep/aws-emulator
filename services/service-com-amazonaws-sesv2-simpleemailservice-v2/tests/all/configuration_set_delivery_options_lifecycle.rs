// SPDX-License-Identifier: CC0-1.0

//! The lifecycle of a configuration set's delivery options, end to end over HTTP: the
//! structure a read reports before anything configured it, what a write puts inside it, that
//! a send through the set leaves it alone, and what a later write that states one member
//! leaves of the members an earlier one stored.
//!
//! The rule these cases pin, in one sentence: a read of an existing configuration set always
//! reports its `DeliveryOptions` structure, carrying the members a write configured and the
//! shared-pool delivery mode the set is delivered under — the one a write stated, or the
//! `ACCOUNT` value the member documents for a set that states none — so a set nothing
//! configured delivery for reads back under that defaulted mode and with no `TlsPolicy` inside
//! it, and a later write that states one member leaves the members an earlier write stored
//! absent rather than retaining them.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in the sibling [`crate::configuration_sets`]
//! suite, so routing, deserialization, the handler and serialization are all exercised.
//!
//! The rows span what the rule generalises over: which member the later write states (each
//! member of the structure on its own, including the one the first write had stored, and a
//! write that states no member at all), with each row taken through the same four steps —
//! read before any write, write the TLS policy, send a message through the set, write the
//! row's member — so the reported structure is pinned at every stage of the lifecycle.

use serde_json::{json, Value};

use crate::configuration_sets::{reported_delivery_options, Reply, Ses};

/// The domain the sends in this suite are from, verified before any of them is made.
const SENDER_DOMAIN: &str = "senders.example.com";

/// The dedicated IP pool the account holds, so a row may state `SendingPoolName`:
/// `DeliveryOptions$SendingPoolName` names "the dedicated IP pool to associate with the
/// configuration set", which has to be one the account holds.
const POOL: &str = "delivery-pool";

/// `PutConfigurationSetDeliveryOptions`: `PUT
/// /v2/email/configuration-sets/{ConfigurationSetName}/delivery-options`.
async fn put_delivery(ses: &Ses, set: &str, body: Value) -> Reply {
    ses.call(
        "PUT",
        &format!("/v2/email/configuration-sets/{set}/delivery-options"),
        Some(body),
    )
    .await
}

/// The `DeliveryOptions` a read of `set` reports, asserting the modelled 200 of the read.
async fn reported(ses: &Ses, case: &str, set: &str) -> Value {
    let read = ses.get_set(set).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected 200 from GetConfigurationSet, got {} ({})",
        read.status,
        read.message()
    );
    read.member("DeliveryOptions")
}

/// `SendEmail` of a simple message through `set`, asserting that SES minted a `MessageId`
/// for it.
async fn send_through(ses: &Ses, case: &str, set: &str) {
    let sent = ses
        .call(
            "POST",
            "/v2/email/outbound-emails",
            Some(json!({
                "FromEmailAddress": format!("sender@{SENDER_DOMAIN}"),
                "ConfigurationSetName": set,
                "Destination": {"ToAddresses": [format!("recipient@{SENDER_DOMAIN}")]},
                "Content": {"Simple": {
                    "Subject": {"Data": "delivery options"},
                    "Body": {"Text": {"Data": "the body"}},
                }},
            })),
        )
        .await;
    assert_eq!(
        sent.status,
        200,
        "case {case:?}: expected 200 from SendEmail through {set:?}, got {} ({})",
        sent.status,
        sent.message()
    );
    let message_id = sent.member("MessageId");
    assert!(
        message_id.as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected SendEmail to mint a MessageId, got {message_id:?}"
    );
}

/// An emulator with the sending domain verified, the dedicated IP pool created and the
/// account out of the sandbox, so every row's send is accepted.
async fn seeded() -> Ses {
    let ses = Ses::new();
    // These cases are about what a read reports of a set's delivery options, not about the
    // sandbox's destination gate.
    ses.grant_production_access();
    ses.verify_identity(SENDER_DOMAIN).await;
    let pool = ses
        .call(
            "POST",
            "/v2/email/dedicated-ip-pools",
            Some(json!({"PoolName": POOL})),
        )
        .await;
    assert_eq!(
        pool.status,
        200,
        "the dedicated IP pool must be created first, got {} ({})",
        pool.status,
        pool.message()
    );
    ses
}

/// One row of the lifecycle table: the delivery options the LATER write states, and the
/// whole structure a read must report once it was written.
struct Row {
    case: &'static str,
    set: &'static str,
    written: Value,
    reported: Value,
}

/// The rows: each member of the structure stated on its own by the later write — including
/// the TLS policy the first write stored, written to its other value — and a write that
/// states no member at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the delivery window alone replaces the stored policy",
            set: "lifecycle-window",
            written: json!({"MaxDeliverySeconds": 900}),
            reported: reported_delivery_options(json!({"MaxDeliverySeconds": 900})),
        },
        Row {
            case: "the sending pool alone replaces the stored policy",
            set: "lifecycle_pool",
            written: json!({"SendingPoolName": POOL}),
            reported: reported_delivery_options(json!({"SendingPoolName": POOL})),
        },
        Row {
            case: "the shared-pool delivery mode alone replaces the stored policy",
            set: "lifecycle-mode",
            written: json!({"SharedPoolDeliveryMode": "REGIONAL"}),
            reported: reported_delivery_options(json!({"SharedPoolDeliveryMode": "REGIONAL"})),
        },
        Row {
            case: "the policy written to its other value",
            set: "lifecycle-policy",
            written: json!({"TlsPolicy": "OPTIONAL"}),
            reported: reported_delivery_options(json!({"TlsPolicy": "OPTIONAL"})),
        },
        Row {
            case: "a write that states no member leaves the set on the account's mode",
            set: "lifecycle-none",
            written: json!({}),
            reported: reported_delivery_options(json!({})),
        },
    ]
}

#[tokio::test]
async fn a_sets_delivery_options_are_reported_at_every_stage_of_its_lifecycle() {
    let ses = seeded().await;

    for row in rows() {
        let Row {
            case,
            set,
            written,
            reported: expected,
        } = row;

        let created = ses.create_set(json!({"ConfigurationSetName": set})).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected 200 from CreateConfigurationSet, got {} ({})",
            created.status,
            created.message()
        );

        // Nothing has configured the set's delivery: the read reports the structure, stating
        // the mode such a set is delivered under and nothing else — the TLS policy included,
        // which no write has stated.
        let fresh = reported(&ses, case, set).await;
        let defaulted = reported_delivery_options(json!({}));
        assert_eq!(
            fresh, defaulted,
            "case {case:?}: a freshly created set must report the delivery structure \
             {defaulted:?}, got {fresh:?}"
        );
        assert_eq!(
            fresh.get("TlsPolicy"),
            None,
            "case {case:?}: no write has stated a TLS policy, so the structure must carry \
             none, got {fresh:?}"
        );

        // A write of the policy is read back inside the structure.
        let first = put_delivery(&ses, set, json!({"TlsPolicy": "REQUIRE"})).await;
        assert_eq!(
            first.status,
            200,
            "case {case:?}: expected 200 from PutConfigurationSetDeliveryOptions, got {} ({})",
            first.status,
            first.message()
        );
        let stored = reported(&ses, case, set).await;
        let with_policy = reported_delivery_options(json!({"TlsPolicy": "REQUIRE"}));
        assert_eq!(
            stored, with_policy,
            "case {case:?}: expected the written policy to be read back, got {stored:?}"
        );

        // A send through the set reads its delivery configuration; it does not change it.
        send_through(&ses, case, set).await;
        let after_send = reported(&ses, case, set).await;
        assert_eq!(
            after_send, with_policy,
            "case {case:?}: a send through the set must leave its delivery options as they \
             were, got {after_send:?}"
        );

        // The later write owns the whole structure: the members it does not state are left
        // absent rather than keeping what the first write stored.
        let later = put_delivery(&ses, set, written.clone()).await;
        assert_eq!(
            later.status,
            200,
            "case {case:?}: expected 200 from the later write {written:?}, got {} ({})",
            later.status,
            later.message()
        );
        let answered = reported(&ses, case, set).await;
        assert_eq!(
            answered,
            expected,
            "case {case:?}: expected DeliveryOptions {expected:?} after the later write, got \
             {answered:?}"
        );
        assert_eq!(
            answered.get("TlsPolicy"),
            expected.get("TlsPolicy"),
            "case {case:?}: the later write states the whole structure, so the policy it does \
             not state must be absent, got {answered:?}"
        );

        // A read reports the set without changing it, so the next read answers the same.
        let again = reported(&ses, case, set).await;
        assert_eq!(
            again, expected,
            "case {case:?}: a read must not change what a later reader sees, got {again:?}"
        );
    }
}
