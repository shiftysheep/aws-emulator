// SPDX-License-Identifier: CC0-1.0

//! What a read of a configuration set reports for its DELIVERY configuration while the other
//! option groups of the same set are written.
//!
//! The rule these cases pin, in one sentence: a read of a configuration set reports the
//! `DeliveryOptions` structure for every set the account holds, carrying exactly the members a
//! write of that set's delivery configuration stated — beside the shared-pool delivery mode the
//! member documents for a configuration that states none — so a set no delivery write has
//! touched reports that mode alone, and a write of ANOTHER option group of the set neither adds
//! to, drops nor changes the structure.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in the sibling [`crate::configuration_sets`] suite,
//! so routing, deserialization, the handler and serialization are all exercised, and every
//! expectation is read back through `GetConfigurationSet` rather than taken from a write's own
//! answer.
//!
//! The rows span WHICH other option group is written — the reputation-metrics switch, the
//! sending switch, the suppression preferences, the VDM preferences, the message-threading
//! options and the contact list the set applies, the last two through `UpdateConfigurationSet` —
//! and each row is driven over both stages of a set's
//! delivery life, a set no delivery write has touched and one a write configured members on, so
//! a reader that drops the structure for the first or loses the configured members of the
//! second fails. The archiving write is left out of the table because the archive it names is
//! held by another service, which the sibling
//! [`crate::configuration_set_mail_manager_archiving`] suite assembles.

use serde_json::{json, Value};

use crate::configuration_sets::{reported_delivery_options, Reply, Ses};

/// The contact list the row that applies one to the set needs the account to hold:
/// `ListManagementOptions$ContactListName` names a list the account holds.
const CONTACT_LIST: &str = "subscribers";

/// The reply display name the row that writes the set's message-threading options states
/// (`MessageThreading$ReplyToDisplayName`).
const REPLY_DISPLAY_NAME: &str = "Example Replies";

/// The delivery configuration the configured leg of every row writes before the row's own
/// write: TWO members of the structure, so a reader that keeps one of them and loses the other
/// fails too. The delivery window is inside the published range of `MaxDeliverySeconds`
/// (`smithy_query(query="operation",operation="PutConfigurationSetDeliveryOptions")`: range
/// 300..50400).
fn configured_delivery() -> Value {
    json!({"TlsPolicy": "REQUIRE", "MaxDeliverySeconds": 900})
}

/// Where a row's write goes.
enum Target {
    /// A sub-resource route of the set itself: `PUT
    /// /v2/email/configuration-sets/{ConfigurationSetName}<suffix>`.
    SubResource(&'static str),
    /// `UpdateConfigurationSet`: `POST /v2/email/update-configuration-sets`, which carries the
    /// set's name in its body rather than in its path.
    UpdateSet,
}

/// What a read must show for the option group a row wrote, so no row can pass while its write
/// quietly did nothing.
enum Evidence {
    /// A boolean member at a JSON pointer, where an absent member reads as `false` — the
    /// modelled default of every boolean on a configuration set.
    Flag(&'static str, bool),
    /// A member at a JSON pointer, as the read must report it.
    Member(&'static str, Value),
}

/// One row: the other option group written, and the evidence a read shows it landed.
struct Row {
    case: &'static str,
    target: Target,
    body: Value,
    evidence: Evidence,
}

/// The rows: one per option group of a configuration set this surface writes on its own, with
/// the member a read reports it by.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the reputation-metrics switch",
            target: Target::SubResource("/reputation-options"),
            body: json!({"ReputationMetricsEnabled": false}),
            evidence: Evidence::Flag("/ReputationOptions/ReputationMetricsEnabled", false),
        },
        Row {
            case: "the sending switch",
            target: Target::SubResource("/sending"),
            body: json!({"SendingEnabled": false}),
            evidence: Evidence::Flag("/SendingOptions/SendingEnabled", false),
        },
        Row {
            case: "the suppression preferences",
            target: Target::SubResource("/suppression-options"),
            body: json!({"SuppressedReasons": ["COMPLAINT"]}),
            evidence: Evidence::Member(
                "/SuppressionOptions/SuppressedReasons",
                json!(["COMPLAINT"]),
            ),
        },
        Row {
            case: "the VDM preferences",
            target: Target::SubResource("/vdm-options"),
            body: json!({"VdmOptions": {"DashboardOptions": {"EngagementMetrics": "ENABLED"}}}),
            evidence: Evidence::Member(
                "/VdmOptions/DashboardOptions/EngagementMetrics",
                json!("ENABLED"),
            ),
        },
        Row {
            // `UpdateConfigurationSet` writes the MESSAGE-THREADING part of a set's tracking
            // options ("To change the custom tracking domain, use
            // PutConfigurationSetTrackingOptions"), which is the tracking write this emulator
            // serves: that put still answers the scaffold's 501 and has its own issue.
            case: "the message-threading options",
            target: Target::UpdateSet,
            body: json!({"TrackingOptions": {"MessageThreading": {"ReplyToDisplayName": REPLY_DISPLAY_NAME}}}),
            evidence: Evidence::Member(
                "/TrackingOptions/MessageThreading/ReplyToDisplayName",
                json!(REPLY_DISPLAY_NAME),
            ),
        },
        Row {
            case: "the contact list the set applies",
            target: Target::UpdateSet,
            body: json!({
                "ContactListOptions": {"ListManagementOptions": {"ContactListName": CONTACT_LIST}},
            }),
            evidence: Evidence::Member(
                "/ContactListOptions/ListManagementOptions/ContactListName",
                json!(CONTACT_LIST),
            ),
        },
    ]
}

/// An emulator with the contact list created, so every row's write is accepted.
async fn seeded() -> Ses {
    let ses = Ses::new();
    let list = ses
        .call(
            "POST",
            "/v2/email/contact-lists",
            Some(json!({"ContactListName": CONTACT_LIST})),
        )
        .await;
    assert_eq!(
        list.status,
        200,
        "the contact list must be created first, got {} ({})",
        list.status,
        list.message()
    );
    ses
}

/// Create the configuration set `set`, asserting the modelled 200.
async fn create(ses: &Ses, case: &str, set: &str) {
    let created = ses.create_set(json!({"ConfigurationSetName": set})).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected 200 from CreateConfigurationSet, got {} ({})",
        created.status,
        created.message()
    );
}

/// `PutConfigurationSetDeliveryOptions`: `PUT
/// /v2/email/configuration-sets/{ConfigurationSetName}/delivery-options`.
async fn put_delivery(ses: &Ses, case: &str, set: &str, body: Value) {
    let written = ses
        .call(
            "PUT",
            &format!("/v2/email/configuration-sets/{set}/delivery-options"),
            Some(body),
        )
        .await;
    assert_eq!(
        written.status,
        200,
        "case {case:?}: expected 200 from PutConfigurationSetDeliveryOptions, got {} ({})",
        written.status,
        written.message()
    );
}

/// The row's own write, onto the route the target names.
async fn write_other_options(ses: &Ses, set: &str, target: &Target, body: &Value) -> Reply {
    match target {
        Target::SubResource(suffix) => {
            ses.call(
                "PUT",
                &format!("/v2/email/configuration-sets/{set}{suffix}"),
                Some(body.clone()),
            )
            .await
        }
        Target::UpdateSet => {
            let mut request = json!({"ConfigurationSetName": set});
            for (member, value) in body.as_object().cloned().unwrap_or_default() {
                request[member] = value;
            }
            ses.call("POST", "/v2/email/update-configuration-sets", Some(request))
                .await
        }
    }
}

/// The whole read of `set`, asserting the modelled 200 of `GetConfigurationSet`.
async fn read(ses: &Ses, case: &str, set: &str) -> Reply {
    let answered = ses.get_set(set).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected 200 from GetConfigurationSet, got {} ({})",
        answered.status,
        answered.message()
    );
    answered
}

/// Assert the row's write landed, so the row is about a set something really happened to.
fn assert_landed(answered: &Reply, case: &str, evidence: &Evidence) {
    match evidence {
        Evidence::Flag(pointer, expected) => assert_eq!(
            answered.flag(pointer),
            *expected,
            "case {case:?}: expected {pointer} to read {expected}, got {:?}",
            answered.pointer(pointer)
        ),
        Evidence::Member(pointer, expected) => assert_eq!(
            answered.pointer(pointer).as_ref(),
            Some(expected),
            "case {case:?}: expected {pointer} to read {expected:?}, got {:?}",
            answered.pointer(pointer)
        ),
    }
}

#[tokio::test]
async fn no_other_option_write_changes_what_a_sets_delivery_read_reports() {
    let ses = seeded().await;

    for (index, row) in rows().into_iter().enumerate() {
        // Both stages of a set's delivery life: one no delivery write has touched, which
        // follows the account's delivery behaviour, and one a write configured members on.
        let legs: [(&str, Option<Value>, Value); 2] = [
            ("bare", None, reported_delivery_options(json!({}))),
            (
                "configured",
                Some(configured_delivery()),
                reported_delivery_options(configured_delivery()),
            ),
        ];
        for (leg, delivery, expected) in legs {
            let set = format!("set-{index}-{leg}");
            let case = format!("{} on a {leg} set", row.case);

            create(&ses, &case, &set).await;
            if let Some(delivery) = delivery {
                put_delivery(&ses, &case, &set, delivery).await;
            }

            // What the read reports before the row's own write.
            let before = read(&ses, &case, &set).await.member("DeliveryOptions");
            assert_eq!(
                before, expected,
                "case {case:?}: expected DeliveryOptions {expected:?} before the write, got \
                 {before:?}"
            );

            let written = write_other_options(&ses, &set, &row.target, &row.body).await;
            assert_eq!(
                written.status,
                200,
                "case {case:?}: expected 200 from the write of {}, got {} ({})",
                row.body,
                written.status,
                written.message()
            );
            assert!(
                written.is_empty_body(),
                "case {case:?}: the write's response shape declares no members, got {:?}",
                written.text_body()
            );

            // ... and the same afterwards: the write owns its own option group alone.
            let answered = read(&ses, &case, &set).await;
            let after = answered.member("DeliveryOptions");
            assert_eq!(
                after, expected,
                "case {case:?}: expected DeliveryOptions {expected:?} after the write, got \
                 {after:?}"
            );
            assert_landed(&answered, &case, &row.evidence);

            // A read reports the set without changing it, so the next read answers the same.
            let again = read(&ses, &case, &set).await.member("DeliveryOptions");
            assert_eq!(
                again, expected,
                "case {case:?}: a read must not change what a later reader sees, got {again:?}"
            );
        }
    }
}

/// RULE: the structure a read reports states the delivery configuration of the set that exists
/// NOW, so a set created under a name whose earlier set configured delivery follows the
/// account's delivery behaviour like any other freshly created set.
#[tokio::test]
async fn a_set_recreated_under_the_name_of_a_configured_one_configures_no_delivery_of_its_own() {
    let ses = Ses::new();
    let set = "recreated-set";
    let case = "a name whose earlier set configured delivery";

    create(&ses, case, set).await;
    put_delivery(&ses, case, set, configured_delivery()).await;
    let configured = read(&ses, case, set).await.member("DeliveryOptions");
    assert_eq!(
        configured,
        reported_delivery_options(configured_delivery()),
        "case {case:?}: the written delivery configuration must be read back, got {configured:?}"
    );

    let deleted = ses
        .call("DELETE", &format!("/v2/email/configuration-sets/{set}"), None)
        .await;
    assert_eq!(
        deleted.status,
        200,
        "case {case:?}: expected 200 from DeleteConfigurationSet, got {} ({})",
        deleted.status,
        deleted.message()
    );

    create(&ses, case, set).await;
    let fresh = read(&ses, case, set).await.member("DeliveryOptions");
    assert_eq!(
        fresh,
        reported_delivery_options(json!({})),
        "case {case:?}: the recreated set configures no delivery of its own, so the read must \
         report the account's delivery behaviour, got {fresh:?}"
    );
}
