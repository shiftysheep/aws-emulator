// SPDX-License-Identifier: CC0-1.0

//! What a read of a configuration set reports for the two members whose value is not simply
//! what a write stored, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in the sibling [`crate::configuration_sets`]
//! suite, so routing, deserialization, the handler and serialization are all exercised.
//!
//! The rules these cases pin:
//!
//! * A set's delivery configuration is reported only for a set that carries one of its own —
//!   a set no create and no `PutConfigurationSetDeliveryOptions` gave one overrides no delivery
//!   behaviour and reads back with NO `DeliveryOptions` member — and the structure a configured
//!   set reports carries the members that write configured and, always, the mode the set is
//!   delivered under: the `SharedPoolDeliveryMode` a write stated, or the `ACCOUNT` value the
//!   member documents for a configuration that states none. A write that states no member
//!   leaves the set following the account's delivery behaviour again.
//! * `ReputationOptions$LastFreshStart` states WHEN the set's reputation metrics were last
//!   given a fresh start, which disabling sending for the set and later re-enabling it is
//!   what does, so a set that has had none reports none and the member appears on the
//!   disabled-to-enabled transition alone.
//!
//! The tables span what the rules generalise over: which members of the delivery structure a
//! write carries (none, the structure with nothing in it, each member alone, several
//! together), every value of `SharedPoolDeliveryMode`, which operation wrote them (the
//! create and the per-option write), and the order and repetition of the sending writes
//! (already-held value, each direction, twice over).

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::ops::types::SHARED_POOL_DELIVERY_MODE_VALUES;

use crate::configuration_sets::{reported_delivery_options, Reply, Ses};

/// Write one configuration set's delivery options (`PutConfigurationSetDeliveryOptions`:
/// `PUT /v2/email/configuration-sets/{ConfigurationSetName}/delivery-options`).
async fn put_delivery(ses: &Ses, set: &str, body: Value) -> Reply {
    ses.call(
        "PUT",
        &format!("/v2/email/configuration-sets/{set}/delivery-options"),
        Some(body),
    )
    .await
}

/// Enable or disable sending through one configuration set
/// (`PutConfigurationSetSendingOptions`: `PUT
/// /v2/email/configuration-sets/{ConfigurationSetName}/sending`).
async fn put_sending(ses: &Ses, set: &str, enabled: bool) -> Reply {
    ses.call(
        "PUT",
        &format!("/v2/email/configuration-sets/{set}/sending"),
        Some(json!({"SendingEnabled": enabled})),
    )
    .await
}

/// Create the set `name` with `body`, and fail the case when the create is refused.
async fn create_set(ses: &Ses, case: &str, name: &str, body: Value) {
    let created = ses.create_set(body).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected 200 creating {name:?}, got {} ({})",
        created.status,
        created.message()
    );
}

/// One row of the delivery table: how the set is configured, and the whole `DeliveryOptions`
/// a read must report afterwards.
struct DeliveryCase {
    case: String,
    set: String,
    /// The `CreateConfigurationSet` body, so each row covers the create path.
    created_with: Value,
    /// The `PutConfigurationSetDeliveryOptions` body to write afterwards, when the row
    /// covers the per-option write too.
    written: Option<Value>,
    reported: Value,
}

/// The rows of the delivery table.
fn delivery_cases() -> Vec<DeliveryCase> {
    let mut cases = vec![
        DeliveryCase {
            case: "a create that carries no delivery options at all".to_string(),
            set: "delivery-absent".to_string(),
            created_with: json!({"ConfigurationSetName": "delivery-absent"}),
            written: None,
            reported: reported_delivery_options(json!({})),
        },
        DeliveryCase {
            case: "a create whose delivery structure states nothing".to_string(),
            set: "delivery-empty".to_string(),
            created_with: json!({
                "ConfigurationSetName": "delivery-empty",
                "DeliveryOptions": {},
            }),
            written: None,
            reported: reported_delivery_options(json!({})),
        },
        DeliveryCase {
            case: "another member configured, the mode left to the account".to_string(),
            set: "delivery-tls-only".to_string(),
            created_with: json!({
                "ConfigurationSetName": "delivery-tls-only",
                "DeliveryOptions": {"TlsPolicy": "REQUIRE"},
            }),
            written: None,
            reported: reported_delivery_options(json!({"TlsPolicy": "REQUIRE"})),
        },
        DeliveryCase {
            case: "the delivery window configured, the mode left to the account".to_string(),
            set: "delivery_window_only".to_string(),
            created_with: json!({
                "ConfigurationSetName": "delivery_window_only",
                "DeliveryOptions": {"MaxDeliverySeconds": 300},
            }),
            written: None,
            reported: reported_delivery_options(json!({"MaxDeliverySeconds": 300})),
        },
        DeliveryCase {
            case: "a later write that states no member resets the set to following the account"
                .to_string(),
            set: "delivery-reset".to_string(),
            created_with: json!({
                "ConfigurationSetName": "delivery-reset",
                "DeliveryOptions": {"SharedPoolDeliveryMode": "REGIONAL", "TlsPolicy": "REQUIRE"},
            }),
            written: Some(json!({})),
            reported: reported_delivery_options(json!({})),
        },
    ];
    // One row per value the member's own enum declares
    // (`smithy_query(query="shape",shape="SharedPoolDeliveryMode")`: GLOBAL, REGIONAL,
    // ACCOUNT), each written through the per-option write over a set created with no
    // delivery options: a mode a caller DID state is the one reported, including the value
    // that names the account's own mode.
    for mode in SHARED_POOL_DELIVERY_MODE_VALUES {
        let set = format!("delivery-mode-{}", mode.to_lowercase());
        cases.push(DeliveryCase {
            case: format!("the mode {mode} written on its own"),
            created_with: json!({"ConfigurationSetName": set}),
            written: Some(json!({"SharedPoolDeliveryMode": mode})),
            reported: reported_delivery_options(json!({"SharedPoolDeliveryMode": mode})),
            set,
        });
    }
    cases
}

#[tokio::test]
async fn a_read_reports_the_delivery_options_a_write_configured_and_no_others() {
    let ses = Ses::new();

    for case in delivery_cases() {
        create_set(&ses, &case.case, &case.set, case.created_with.clone()).await;
        if let Some(body) = case.written.clone() {
            let written = put_delivery(&ses, &case.set, body).await;
            assert_eq!(
                written.status,
                200,
                "case {:?}: expected 200 from PutConfigurationSetDeliveryOptions, got {} ({})",
                case.case,
                written.status,
                written.message()
            );
        }

        let read = ses.get_set(&case.set).await;
        assert_eq!(
            read.member("DeliveryOptions"),
            case.reported,
            "case {:?}: expected DeliveryOptions {:?}, got {:?}",
            case.case,
            case.reported,
            read.member("DeliveryOptions")
        );

        // The configuration is REPORTED, not minted by the read: a second read answers the
        // same, and so does one taken after another set was configured.
        let again = ses.get_set(&case.set).await;
        assert_eq!(
            again.member("DeliveryOptions"),
            case.reported,
            "case {:?}: a read must not change what a later reader sees, got {:?}",
            case.case,
            again.member("DeliveryOptions")
        );
    }

    // And every set still reports its own configuration once the others were written: what a
    // read reports is each set's own, not one record shared between them.
    for case in delivery_cases() {
        let read = ses.get_set(&case.set).await;
        assert_eq!(
            read.member("DeliveryOptions"),
            case.reported,
            "case {:?}: expected DeliveryOptions {:?} after the later writes, got {:?}",
            case.case,
            case.reported,
            read.member("DeliveryOptions")
        );
    }
}

/// The instant the set `set` reports its reputation metrics were last given a fresh start,
/// as the seconds-since-epoch the timestamp is serialized as, or `None` where it reports
/// none.
async fn reported_fresh_start(ses: &Ses, set: &str) -> Option<f64> {
    let read = ses.get_set(set).await;
    assert_eq!(
        read.status,
        200,
        "reading {set:?}: expected 200, got {} ({})",
        read.status,
        read.message()
    );
    let reported = read.pointer("/ReputationOptions/LastFreshStart")?;
    Some(reported.as_f64().unwrap_or_else(|| {
        panic!("reading {set:?}: expected LastFreshStart as an epoch timestamp, got {reported:?}")
    }))
}

#[tokio::test]
async fn a_fresh_start_is_reported_only_once_sending_was_disabled_and_re_enabled() {
    // Each row is one way to reach a set whose sending is enabled and has never been
    // disabled: created with nothing stated, created with the switch stated explicitly, and
    // created paused and then written back to the value it already held.
    let rows: Vec<(&str, Value, Vec<bool>)> = vec![
        (
            "nothing stated at create",
            json!({"ConfigurationSetName": "fresh-plain"}),
            Vec::new(),
        ),
        (
            "sending stated as enabled at create",
            json!({
                "ConfigurationSetName": "fresh_stated",
                "SendingOptions": {"SendingEnabled": true},
            }),
            vec![true],
        ),
        (
            "created paused, then written the value it already held",
            json!({
                "ConfigurationSetName": "fresh-paused",
                "SendingOptions": {"SendingEnabled": false},
            }),
            vec![false, false],
        ),
    ];

    for (case, created_with, writes) in rows {
        let ses = Ses::new();
        let set = created_with
            .get("ConfigurationSetName")
            .and_then(Value::as_str)
            .expect("the row names the set it creates")
            .to_string();
        create_set(&ses, case, &set, created_with.clone()).await;

        assert_eq!(
            reported_fresh_start(&ses, &set).await,
            None,
            "case {case:?}: a set whose reputation metrics have had no fresh start must \
             report none"
        );

        for enabled in writes {
            let written = put_sending(&ses, &set, enabled).await;
            assert_eq!(
                written.status,
                200,
                "case {case:?}: expected 200 writing SendingEnabled {enabled}, got {} ({})",
                written.status,
                written.message()
            );
            assert_eq!(
                reported_fresh_start(&ses, &set).await,
                None,
                "case {case:?}: writing SendingEnabled {enabled} over the state the set held \
                 must give it no fresh start"
            );
        }

        // Pausing the set is not a fresh start either: the metrics are reset when sending is
        // turned back ON.
        let paused = put_sending(&ses, &set, false).await;
        assert_eq!(
            paused.status,
            200,
            "case {case:?}: expected 200 pausing the set, got {} ({})",
            paused.status,
            paused.message()
        );
        assert_eq!(
            reported_fresh_start(&ses, &set).await,
            None,
            "case {case:?}: pausing a set must not give its metrics a fresh start"
        );

        // The transition that DOES: disabled to enabled.
        let resumed = put_sending(&ses, &set, true).await;
        assert_eq!(
            resumed.status,
            200,
            "case {case:?}: expected 200 resuming the set, got {} ({})",
            resumed.status,
            resumed.message()
        );
        let first = reported_fresh_start(&ses, &set)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: re-enabling sending must stamp a fresh start"));

        // A read reports it without moving it, and so does a write of the value the set now
        // holds.
        assert_eq!(
            reported_fresh_start(&ses, &set).await,
            Some(first),
            "case {case:?}: a read must not move the fresh-start instant"
        );
        let again = put_sending(&ses, &set, true).await;
        assert_eq!(
            again.status,
            200,
            "case {case:?}: expected 200 from the repeated write, got {} ({})",
            again.status,
            again.message()
        );
        assert_eq!(
            reported_fresh_start(&ses, &set).await,
            Some(first),
            "case {case:?}: enabling a set that is already enabled must reset nothing"
        );

        // A second disable-and-re-enable gives the metrics another fresh start, no earlier
        // than the first.
        for enabled in [false, true] {
            let written = put_sending(&ses, &set, enabled).await;
            assert_eq!(
                written.status,
                200,
                "case {case:?}: expected 200 writing SendingEnabled {enabled}, got {} ({})",
                written.status,
                written.message()
            );
        }
        let second = reported_fresh_start(&ses, &set)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the second re-enable must stamp one too"));
        assert!(
            second >= first,
            "case {case:?}: expected the later fresh start not to precede {first}, got {second}"
        );
    }
}
