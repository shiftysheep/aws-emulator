// SPDX-License-Identifier: CC0-1.0

//! The numeric FORM every instant the dynamic instrumentation operations mint is reported in,
//! end to end over the `restJson1` surface the router production mounts.
//!
//! The rule under test: an instant one of these operations STATES is stated as WHOLE epoch
//! seconds. `restJson1` puts a `Timestamp` on the wire as a number of seconds since the epoch,
//! and every such member these operations report — a configuration's `CreatedAt`, its
//! `ExpiresAt`, and the `SyncedAt` a listing hands back for the next sync — carries no
//! sub-second part, so the number a client reads back is one it can send in again as an input
//! `Timestamp` or compare against an epoch-second clock, and the same configuration reports the
//! same digits however often and through whichever read it is asked for. An `ExpiresAt` the
//! REQUEST named is the caller's own instant, stated at the second it falls in rather than
//! re-timed from the service's clock.
//!
//! The rows vary what the rule generalises over: both `InstrumentationType` values, the member
//! that carries the instant (`CreatedAt`, `ExpiresAt`, `SyncedAt`, on the create, the read, the
//! listing and a repeat poll), how the expiry was arrived at (absent, so the service settles
//! it; named on a whole second; named with a sub-second part), and how many configurations the
//! listed scope holds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The wire helpers and the modelled value sets, written once for this crate's tests in the
// suite that drives the same routes.
use crate::instrumentation_configuration_status::{
    call, create_request, router, BREAKPOINT, PROBE, SNAPSHOT,
};

/// The service and environment every row's configurations are stored under.
const SERVICE: &str = "checkout";
const ENVIRONMENT: &str = "eks:cluster-prod/namespace";

/// How far ahead of the create a row that NAMES an expiry places it. Inside `ExpiresAt`'s
/// documented BREAKPOINT window ("must be between 5 min and 24 hours") with room on both sides,
/// so a slow host cannot carry the request past either bound.
const NAMED_EXPIRY_OFFSET_SECONDS: f64 = 3_600.0;

/// The sub-second part a row names its expiry with: exactly half a second, which both the wire's
/// `f64` and a `Timestamp`'s nanoseconds hold exactly, so an echo can be compared for equality.
const SUB_SECOND: f64 = 0.5;

/// How the row's create states `ExpiresAt`.
#[derive(Debug, Clone, Copy)]
enum Expiry {
    /// The member is absent, so the service settles the documented lifetime itself and the
    /// instant it reports is one it minted.
    Settled,
    /// The member is named on a whole second.
    NamedWholeSecond,
    /// The member is named with a sub-second part, which is stated at the second it falls in.
    NamedSubSecond,
    /// The type does not expire, so no instant is reported at all.
    None,
}

/// One create, and what it says about the instants the response carries.
#[derive(Debug, Clone, Copy)]
struct Case {
    label: &'static str,
    instrumentation_type: &'static str,
    file_path: &'static str,
    expiry: Expiry,
}

/// The table: both instrumentation types, and every way a BREAKPOINT create can arrive at its
/// expiry.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a BREAKPOINT whose expiry the service settles",
            instrumentation_type: BREAKPOINT,
            file_path: "src/main/java/Checkout.java",
            expiry: Expiry::Settled,
        },
        Case {
            label: "a BREAKPOINT expiring on a whole second the request named",
            instrumentation_type: BREAKPOINT,
            file_path: "src/main/java/Cart.java",
            expiry: Expiry::NamedWholeSecond,
        },
        Case {
            label: "a BREAKPOINT whose named expiry carries a sub-second part",
            instrumentation_type: BREAKPOINT,
            file_path: "src/main/java/Payment.java",
            expiry: Expiry::NamedSubSecond,
        },
        Case {
            label: "a PROBE, which does not expire",
            instrumentation_type: PROBE,
            file_path: "src/main/java/Shipping.java",
            expiry: Expiry::None,
        },
    ]
}

/// The epoch second this process is in, as a whole number: the anchor a row's named expiry is
/// placed ahead of.
fn now_second() -> f64 {
    aws_smithy_types::DateTime::from(std::time::SystemTime::now())
        .as_secs_f64()
        .trunc()
}

impl Case {
    /// The create request this row sends.
    fn create_body(&self, now: f64) -> Value {
        let mut body = create_request(
            SERVICE,
            ENVIRONMENT,
            self.instrumentation_type,
            self.file_path,
        );
        if let Some(expires_at) = self.named_expiry(now) {
            body["ExpiresAt"] = json!(expires_at);
        }
        body
    }

    /// The `ExpiresAt` this row's request carries, or `None` when it names none.
    fn named_expiry(&self, now: f64) -> Option<f64> {
        match self.expiry {
            Expiry::Settled | Expiry::None => None,
            Expiry::NamedWholeSecond => Some(now + NAMED_EXPIRY_OFFSET_SECONDS),
            Expiry::NamedSubSecond => Some(now + NAMED_EXPIRY_OFFSET_SECONDS + SUB_SECOND),
        }
    }

    /// The read request for the configuration this row stored, named by its location hash.
    fn get_body(&self, location_hash: &str) -> Value {
        json!({
            "Service": SERVICE,
            "Environment": ENVIRONMENT,
            "SignalType": SNAPSHOT,
            "InstrumentationType": self.instrumentation_type,
            "LocationIdentifier": { "LocationHash": location_hash },
        })
    }

    /// The listing request for the scope this row stored into.
    fn list_body(&self) -> Value {
        json!({
            "Service": SERVICE,
            "Environment": ENVIRONMENT,
            "InstrumentationType": self.instrumentation_type,
        })
    }
}

/// `value` as the epoch-seconds number a `Timestamp` crosses the wire as, asserting that it is
/// one at all.
fn epoch_seconds(case: &str, member: &str, value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} to be an epoch-seconds number, got {value}")
    })
}

/// Assert that `member` carries a WHOLE-second epoch instant, and answer it.
fn whole_second(case: &str, member: &str, value: &Value) -> f64 {
    let seconds = epoch_seconds(case, member, value);
    assert!(
        seconds.fract() == 0.0,
        "case {case:?}: expected {member} to be whole epoch seconds, got {seconds}"
    );
    seconds
}

/// `POST /create-instrumentation-configuration`.
async fn create(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "/create-instrumentation-configuration", body).await
}

/// `POST /get-instrumentation-configuration`.
async fn get(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "/get-instrumentation-configuration", body).await
}

/// `POST /list-instrumentation-configurations`.
async fn list(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "/list-instrumentation-configurations", body).await
}

/// What the create of one row reported about its configuration's instants.
#[derive(Debug, Clone)]
struct Created {
    location_hash: String,
    created_at: f64,
    expires_at: Option<f64>,
}

/// Create one row's configuration and assert the instants its own response states.
async fn create_one(router: &MultiServiceRouter, case: &Case, now: f64) -> Created {
    let (status, answer) = create(router, &case.create_body(now)).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from the create, got {status} with {answer}",
        case.label
    );

    let created_at = whole_second(case.label, "CreatedAt", &answer["CreatedAt"]);
    // The instant is this emulator's clock, so only its FORM is a requirement — but it is an
    // instant of this process, not a placeholder: it is at or after the second the row read.
    assert!(
        created_at >= now,
        "case {:?}: expected CreatedAt at or after the second the row started ({now}), got \
         {created_at}",
        case.label
    );

    let expires_at = match (case.expiry, case.named_expiry(now)) {
        // A lifetime the service settled is stated in the same form as every other instant.
        (Expiry::Settled, _) => Some(whole_second(
            case.label,
            "ExpiresAt",
            &answer["ExpiresAt"],
        )),
        // An instant the REQUEST named is the caller's own — the service never re-times it
        // from its own clock — stated at the second it falls in, whichever form it arrived in.
        (_, Some(named)) => {
            let reported = whole_second(case.label, "ExpiresAt", &answer["ExpiresAt"]);
            assert_eq!(
                reported,
                named.floor(),
                "case {:?}: expected the named ExpiresAt {named} stated at the second it falls \
                 in, got {reported}",
                case.label
            );
            Some(reported)
        }
        (Expiry::None, None) => {
            assert!(
                answer["ExpiresAt"].is_null(),
                "case {:?}: expected no expiry for a {} configuration, got {answer}",
                case.label,
                case.instrumentation_type
            );
            None
        }
        (Expiry::NamedWholeSecond | Expiry::NamedSubSecond, None) => {
            panic!("case {:?}: a row naming an expiry carries one", case.label)
        }
    };

    Created {
        location_hash: answer["LocationHash"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected the stored LocationHash, got {answer}",
                    case.label
                )
            })
            .to_string(),
        created_at,
        expires_at,
    }
}

/// Assert that `configuration` reports exactly the instants `created` carries, in the same
/// numeric form.
fn assert_same_instants(case: &str, where_read: &str, configuration: &Value, created: &Created) {
    let created_at = whole_second(
        case,
        &format!("{where_read} CreatedAt"),
        &configuration["CreatedAt"],
    );
    assert_eq!(
        created_at, created.created_at,
        "case {case:?}: expected {where_read} to report the stored CreatedAt {}, got {created_at}",
        created.created_at
    );
    match created.expires_at {
        Some(expected) => {
            let reported = whole_second(
                case,
                &format!("{where_read} ExpiresAt"),
                &configuration["ExpiresAt"],
            );
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {where_read} to report the stored ExpiresAt {expected}, \
                 got {reported}"
            );
        }
        None => assert!(
            configuration["ExpiresAt"].is_null(),
            "case {case:?}: expected {where_read} to report no expiry, got {configuration}"
        ),
    }
}

/// Every instant a create, a read and a listing of one configuration state is a whole-second
/// epoch number, and the same configuration reports the same digits however it is read.
#[tokio::test]
async fn the_instants_an_instrumentation_configuration_reports_are_whole_epoch_seconds() {
    for case in cases() {
        let router = router();
        let now = now_second();
        let created = create_one(&router, &case, now).await;

        // Read back: the create's instants are what the store holds, not a formatting slip in
        // the create's own serializer.
        for read in ["the first read", "the same read again"] {
            let (status, answer) = get(&router, &case.get_body(&created.location_hash)).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected HTTP 200 from {read}, got {status} with {answer}",
                case.label
            );
            assert_same_instants(case.label, read, &answer["Configuration"], &created);
        }

        // The listing projects the same record, and mints a `SyncedAt` of its own.
        let (status, page) = list(&router, &case.list_body()).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the listing, got {status} with {page}",
            case.label
        );
        let synced_at = whole_second(case.label, "SyncedAt", &page["SyncedAt"]);
        let entries = page["LatestConfigurations"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            entries.len(),
            1,
            "case {:?}: expected the scope's one configuration listed, got {page}",
            case.label
        );
        assert_same_instants(case.label, "the listing", &entries[0], &created);

        // A repeat poll — the path a syncing agent spends all its time on — mints another
        // `SyncedAt`, which is stated in the same form and never moves backwards.
        let mut poll = case.list_body();
        poll["SyncedAt"] = json!(synced_at);
        let (status, page) = list(&router, &poll).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from the repeat poll, got {status} with {page}",
            case.label
        );
        let polled_at = whole_second(case.label, "the repeat poll's SyncedAt", &page["SyncedAt"]);
        assert!(
            polled_at >= synced_at,
            "case {:?}: expected the next instant to sync from at or after {synced_at}, got \
             {polled_at}",
            case.label
        );
    }
}

/// A scope holding SEVERAL configurations reports every entry's instants in the same form: the
/// rule is about the member, not about a page of one.
#[tokio::test]
async fn every_listed_configuration_reports_whole_epoch_seconds() {
    let router = router();
    let now = now_second();

    // The BREAKPOINT rows share a scope, so one listing reports them together — each arrived at
    // its expiry a different way.
    let breakpoints: Vec<Case> = cases()
        .into_iter()
        .filter(|case| case.instrumentation_type == BREAKPOINT)
        .collect();
    let mut created = Vec::new();
    for case in &breakpoints {
        created.push(create_one(&router, case, now).await);
    }

    let (status, page) = list(&router, &breakpoints[0].list_body()).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from the listing, got {status} with {page}"
    );
    whole_second("a scope of several", "SyncedAt", &page["SyncedAt"]);

    let entries = page["LatestConfigurations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        breakpoints.len(),
        "expected every stored configuration listed, got {page}"
    );
    for record in &created {
        let entry = entries
            .iter()
            .find(|entry| entry["LocationHash"].as_str() == Some(record.location_hash.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "expected the configuration at {} listed, got {page}",
                    record.location_hash
                )
            });
        assert_same_instants("a scope of several", "the listing", entry, record);
    }
}
