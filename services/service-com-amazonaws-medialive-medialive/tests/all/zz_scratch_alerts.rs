// SPDX-License-Identifier: CC0-1.0

//! Which request forms a multiplex's alert listing SERVES, over the restJson1
//! wire.
//!
//! The suite drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted
//! is the emulator's wire behaviour, not an internal function's return value.
//!
//! The rule the alerts of this service are read through is that an alert is a
//! condition the service OBSERVED on a resource, so a read of an alert log
//! answers what that log holds — nothing, for a log nothing was ever written to
//! — and never a refusal. The suite is the TABLE of request forms that rule has
//! to hold for: the bare listing, each paginated member the operation binds, and
//! an id the account holds no multiplex for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::multiplex_lifecycle::{create_body, created, settings, MULTIPLEXES};
use crate::wire::{call, medialive};

/// `ListMultiplexAlerts` on `multiplex_id` with `query` appended verbatim
/// (`smithy_query(query="operation", operation="ListMultiplexAlerts")`: GET
/// `/prod/multiplexes/{MultiplexId}/alerts`, with `MaxResults`, `NextToken` and
/// `StateFilter` as `@httpQuery` members).
async fn list_alerts(
    router: &MultiServiceRouter,
    multiplex_id: &str,
    query: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("{MULTIPLEXES}/{multiplex_id}/alerts{query}"),
        None,
    )
    .await
}

/// RULE: the alert listing answers 200 with the `alerts` member holding the
/// alerts the named log holds — an empty list where it holds none — for every
/// form of the request the operation's own members allow, and for an id the
/// account holds no multiplex for just as for one it does: the emptiness of an
/// alert log never decides the status of the read that reports it.
#[tokio::test]
async fn the_alert_listing_serves_every_form_of_the_request() {
    let router = medialive();
    let multiplex = created(
        &router,
        "a multiplex nothing was observed on",
        create_body("quiet", "token-quiet", settings(5_000_000, 1)),
    )
    .await;
    let held = multiplex["id"].as_str().unwrap_or_default().to_string();

    // (case, the multiplex id the request names, the query it carries)
    for (case, multiplex_id, query) in [
        ("the bare listing", held.as_str(), ""),
        ("a page size", held.as_str(), "?maxResults=10"),
        ("every alert whatever its state", held.as_str(), "?stateFilter=ALL"),
        ("the alerts still happening", held.as_str(), "?stateFilter=SET"),
        ("the alerts that stopped", held.as_str(), "?stateFilter=CLEARED"),
        (
            "a page size and a filter together",
            held.as_str(),
            "?maxResults=1&stateFilter=ALL",
        ),
        ("an id no multiplex of the account has", "6999999", ""),
        (
            "an id no multiplex has, with a filter",
            "6999999",
            "?stateFilter=SET",
        ),
    ] {
        let (status, body) = list_alerts(&router, multiplex_id, query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status}: {body}"
        );
        assert_eq!(
            body["alerts"],
            json!([]),
            "case {case:?}: expected the member on the wire holding no alert, got {body}"
        );
        assert_eq!(
            body["nextToken"],
            Value::Null,
            "case {case:?}: expected no token beside a page that ends the walk, got {body}"
        );
    }
}
