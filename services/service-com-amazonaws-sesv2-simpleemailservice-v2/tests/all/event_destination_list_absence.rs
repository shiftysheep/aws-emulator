// SPDX-License-Identifier: CC0-1.0

//! What `GetConfigurationSetEventDestinations` reports for a configuration set that holds no
//! event destination, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — through the shared harness in [`crate::configuration_sets`], so routing, the
//! handler, the store and serialization are all exercised.
//!
//! The rule these cases pin: `EventDestinations` is "an array that includes all of the
//! events destinations that have been configured for the configuration set", so the read of
//! a set that holds none answers a 200 carrying that array EMPTY — the member is reported
//! whatever the set holds — and a call this service refused is a call that configured
//! nothing, so it leaves that array exactly as it was.
//!
//! The cases span every way a set comes to hold no destination: one freshly created, one
//! whose only create was refused, one whose destinations were all deleted one by one, and
//! one recreated under a name that used to hold destinations.

use serde_json::{json, Value};

use crate::configuration_set_event_destinations::{create_set, EventDestinations};
use crate::configuration_sets::{Reply, Ses};

/// The configuration set every case reads.
const SET: &str = "events";

/// A legal CloudWatch event destination, the smallest one this service accepts.
fn definition() -> Value {
    json!({
        "Enabled": true,
        "MatchingEventTypes": ["SEND"],
        "CloudWatchDestination": {"DimensionConfigurations": [{
            "DimensionName": "campaign",
            "DimensionValueSource": "MESSAGE_TAG",
            "DefaultDimensionValue": "none",
        }]},
    })
}

/// A declaration this service refuses: one dimension past the per-destination ceiling of
/// ten, so nothing is stored.
fn refused_definition() -> Value {
    let declared: Vec<Value> = (0..=10)
        .map(|index| {
            json!({
                "DimensionName": format!("d{index:02}"),
                "DimensionValueSource": "MESSAGE_TAG",
                "DefaultDimensionValue": "none",
            })
        })
        .collect();
    json!({
        "Enabled": true,
        "MatchingEventTypes": ["SEND"],
        "CloudWatchDestination": {"DimensionConfigurations": declared},
    })
}

/// The read of `SET`'s destinations, which must be a 200.
async fn read(ses: &Ses, case: &str) -> Reply {
    let reply = ses.get_destinations(SET).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200 from the read, got {} {:?}",
        reply.status,
        reply.message()
    );
    reply
}

/// Assert the read reports the array of destinations EMPTY rather than absent.
async fn assert_reports_the_empty_array(ses: &Ses, case: &str) {
    let reply = read(ses, case).await;
    assert_eq!(
        reply.member("EventDestinations"),
        json!([]),
        "case {case:?}: a set holding no destination must report the empty array, got {:?}",
        reply.member("EventDestinations")
    );
}

/// Assert the read reports exactly the destination names `expected`, in some order.
async fn assert_reports(ses: &Ses, case: &str, expected: &[&str]) {
    let reply = read(ses, case).await;
    let mut names: Vec<String> = match reply.member("EventDestinations") {
        Value::Array(destinations) => destinations
            .iter()
            .map(|destination| {
                destination
                    .get("Name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect(),
        other => panic!("case {case:?}: expected an array of destinations, got {other:?}"),
    };
    names.sort();
    let mut wanted: Vec<String> = expected.iter().map(ToString::to_string).collect();
    wanted.sort();
    assert_eq!(
        names, wanted,
        "case {case:?}: expected the destinations {wanted:?}, got {names:?}"
    );
}

#[tokio::test]
async fn a_set_that_has_had_no_destination_configured_reports_the_empty_array() {
    let ses = Ses::new();
    create_set(&ses, SET).await;
    assert_reports_the_empty_array(&ses, "a set just created").await;
    // Repeated reads report the same thing: what the set holds is its state and not a
    // one-off.
    assert_reports_the_empty_array(&ses, "the same set read again").await;

    // A create this service refuses configures nothing, so the set still holds no
    // destination at all.
    let refused = ses
        .create_destination(SET, "over-the-ceiling", refused_definition())
        .await;
    assert_eq!(
        refused.status, 400,
        "the over-the-ceiling create must be refused, got {} {:?}",
        refused.status,
        refused.message()
    );
    assert_reports_the_empty_array(&ses, "a set whose only create was refused").await;
}

#[tokio::test]
async fn the_array_holds_exactly_the_destinations_the_set_was_given() {
    let ses = Ses::new();
    create_set(&ses, SET).await;

    for name in ["first", "second"] {
        assert_eq!(
            ses.create_destination(SET, name, definition()).await.status,
            200,
            "case {name:?}: the create must answer HTTP 200"
        );
    }
    assert_reports(&ses, "two destinations", &["first", "second"]).await;

    assert_eq!(
        ses.delete_destination(SET, "first").await.status,
        200,
        "the delete of the first destination must answer HTTP 200"
    );
    assert_reports(&ses, "one destination left", &["second"]).await;

    assert_eq!(
        ses.delete_destination(SET, "second").await.status,
        200,
        "the delete of the last destination must answer HTTP 200"
    );
    assert_reports_the_empty_array(&ses, "a set whose destinations were all deleted").await;

    // ... and a set recreated under the same name starts from no destination too.
    assert_eq!(
        ses.delete_set(SET).await.status,
        200,
        "the delete of the set must answer HTTP 200"
    );
    create_set(&ses, SET).await;
    assert_reports_the_empty_array(&ses, "a set recreated under a name that held destinations")
        .await;
}
