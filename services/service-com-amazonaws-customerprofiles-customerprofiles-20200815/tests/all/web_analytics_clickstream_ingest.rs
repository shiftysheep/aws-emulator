// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ingesting the events of a web-analytics clickstream through the
//! object type built from the service-published template for them.
//!
//! The rule under test: a definition that names a `TemplateId` is read through the
//! template's own mapping — "when a user sends a ProfileObject, using the PutProfileObject
//! API, with an ObjectTypeName that matches one of the TemplateIds, it uses the mappings
//! from the template" — so that template's `Fields` name the members the SOURCE object
//! carries, as that source writes them (a member nested inside one of the source's own
//! structures addressed by the path it sits at), and its `Keys` resolve the two roles out
//! of those members: the object's own identifier as the `UNIQUE` key and the member naming
//! the profile the object belongs to as a `PROFILE` key. An object written the way the
//! source writes it therefore resolves both roles and is ingested onto the profile it names,
//! while one carrying neither role's value is still refused.
//!
//! For the web-analytics clickstream the source object is one browsing event: it identifies
//! itself by its event identifier and names the profile it was collected for inside its
//! `User` structure, and it carries no email or other identifier of a person.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The `TemplateId` of the published template the clickstream is ingested through, which is
/// also the `ObjectTypeName` a client following the getting-started flow defines it under.
const TEMPLATE_ID: &str = "WebAnalytics-Clickstream";

/// The sentence an object carrying none of a declared key role's values is refused with:
/// fixed text for the class, interpolating nothing of the request.
const KEY_DOES_NOT_EXIST: &str =
    "The UNIQUE key or PROFILE key does not exist in the profile object";

/// `PutProfileObjectType` naming the template, asserting the definition was stored.
async fn put_object_type(emulator: &Emulator, domain: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/object-types/{TEMPLATE_ID}"),
            Some(json!({
                "Description": "web analytics clickstream events",
                "TemplateId": TEMPLATE_ID,
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the type built from {TEMPLATE_ID:?} to be stored, got {status} {body:?}"
    );
}

/// `PutProfileObject` with one event, as the source writes it.
async fn put_event(emulator: &Emulator, domain: &str, event: &Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/profiles/objects"),
            Some(json!({
                "ObjectTypeName": TEMPLATE_ID,
                "Object": event.to_string(),
            })),
        )
        .await
}

/// `PutProfileObject` with one event, asserting it was served and returning the
/// `ProfileObjectUniqueKey` the service derived for it.
async fn ingest(emulator: &Emulator, domain: &str, case: &str, event: &Value) -> String {
    let (status, body) = put_event(emulator, domain, event).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the event to be ingested, got {status} {body:?}"
    );
    let key = body
        .get("ProfileObjectUniqueKey")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no ProfileObjectUniqueKey in {body:?}"))
        .to_string();
    assert!(
        !key.is_empty() && key.len() <= 255,
        "case {case:?}: expected a non-empty ProfileObjectUniqueKey within the modelled \
         1..255 characters, got {key:?}"
    );
    key
}

/// The `ProfileObjectUniqueKey`s `ListProfileObjects` reports for one profile, with the
/// `filter` merged into the request (an empty object for no filter).
async fn listed_keys(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
    filter: Value,
) -> Vec<String> {
    let mut request = json!({ "ObjectTypeName": TEMPLATE_ID, "ProfileId": profile_id });
    for (member, value) in filter.as_object().cloned().unwrap_or_default() {
        request
            .as_object_mut()
            .expect("the request is a JSON object")
            .insert(member, value);
    }
    let (status, body) = emulator
        .send(
            "POST",
            &format!("/domains/{domain}/profiles/objects"),
            Some(request.clone()),
        )
        .await;
    assert_eq!(
        status, 200,
        "listing {request:?}: expected 200, got {status} {body:?}"
    );
    let mut keys: Vec<String> = body
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            item.get("ProfileObjectUniqueKey")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    keys.sort();
    keys
}

/// One clickstream event, built from the members the source writes: the event's identity and
/// kind, the session it belongs to, the profile it was collected for, and whatever per-event
/// structure the event kind carries.
fn event(event_id: &str, event_type: &str, session: &str, profile_id: &str, extra: Value) -> Value {
    let mut built = json!({
        "EventId": event_id,
        "EventType": event_type,
        "EventTimestamp": 1_766_000_000_000_u64,
        "Session": { "Id": session, "StartTimestamp": 1_765_999_000_000_u64 },
        "User": { "ProfileId": profile_id },
    });
    for (member, value) in extra.as_object().cloned().unwrap_or_default() {
        built
            .as_object_mut()
            .expect("the event is a JSON object")
            .insert(member, value);
    }
    built
}

/// RULE: every event of a browsing session is ingested and lands on the profile its own
/// `User` structure names, identified by the event's own identifier.
///
/// The table spans the event kinds a clickstream carries and therefore which per-event
/// structure the event brings (a page view, a search, a click on an element, an event
/// carrying only the members the keys read), the session the event belongs to, the form the
/// event writes its timestamps in (epoch milliseconds and ISO-8601 text), and which of two
/// profiles the event names — so an object attaching to the profile it names rather than to
/// whichever profile the domain happens to hold is part of what is asserted.
#[tokio::test]
async fn every_clickstream_event_lands_on_the_profile_its_user_member_names() {
    let emulator = Emulator::new();
    let domain = "clickstreamdom";
    emulator.create_domain(domain, 7).await;
    put_object_type(&emulator, domain).await;

    let browsing = emulator
        .create_profile(domain, json!({ "FirstName": "Jane", "LastName": "Doe" }))
        .await;
    let other = emulator
        .create_profile(domain, json!({ "FirstName": "Ada", "LastName": "Lovelace" }))
        .await;

    // (case, the event, whether the browsing profile is the one it names)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a page view carrying the event's Page structure",
            event(
                "evt-page-view",
                "page_view",
                "session-1",
                &browsing,
                json!({ "Page": { "Title": "Compare plans", "Location": "https://www.example.com/plans" } }),
            ),
            true,
        ),
        (
            "a search carrying the event's Search structure",
            event(
                "evt-search",
                "search",
                "session-1",
                &browsing,
                json!({ "Search": { "Query": "annual plan price" } }),
            ),
            true,
        ),
        (
            "a click carrying the event's Element structure",
            event(
                "evt-click",
                "click",
                "session-1",
                &browsing,
                json!({ "Element": { "Id": "buy-now", "Text": "Buy now" } }),
            ),
            true,
        ),
        (
            "an event carrying only the members the keys read",
            json!({ "EventId": "evt-bare", "User": { "ProfileId": browsing.clone() } }),
            true,
        ),
        (
            "an event whose timestamps arrive as ISO-8601 text",
            json!({
                "EventId": "evt-text-timestamps",
                "EventType": "page_view",
                "EventTimestamp": "2026-12-17T10:56:56.000Z",
                "Session": { "Id": "session-2", "StartTimestamp": "2026-12-17T10:50:00.000Z" },
                "User": { "ProfileId": browsing.clone() },
                "Page": { "Title": "Checkout", "Location": "https://www.example.com/checkout" },
            }),
            true,
        ),
        (
            "an event of a second session, naming the other profile",
            event(
                "evt-other-profile",
                "page_view",
                "session-3",
                &other,
                json!({ "Page": { "Title": "Home", "Location": "https://www.example.com/" } }),
            ),
            false,
        ),
    ];

    let mut on_browsing: Vec<String> = Vec::new();
    let mut on_other: Vec<String> = Vec::new();
    for (case, submitted, names_browsing) in &rows {
        let key = ingest(&emulator, domain, case, submitted).await;
        assert!(
            !on_browsing.contains(&key) && !on_other.contains(&key),
            "case {case:?}: each event is its own object, so its key must differ from the \
             keys already derived, got {key:?}"
        );
        // The UNIQUE key is read from the event's own identifier, so the event is selectable
        // by it among the objects of the profile it landed on.
        let profile_id = if *names_browsing { &browsing } else { &other };
        let event_id = submitted
            .get("EventId")
            .and_then(Value::as_str)
            .expect("the event carries its identifier");
        let selected = listed_keys(
            &emulator,
            domain,
            profile_id,
            json!({ "ObjectFilter": { "KeyName": "_webAnalyticsEventId", "Values": [event_id] } }),
        )
        .await;
        assert_eq!(
            selected,
            vec![key.clone()],
            "case {case:?}: expected the event to be selectable by its own identifier \
             {event_id:?}, got {selected:?}"
        );
        if *names_browsing {
            on_browsing.push(key);
        } else {
            on_other.push(key);
        }
    }
    on_browsing.sort();
    on_other.sort();

    // Every event the session produced is held against the profile it named, and none of
    // them against the other profile.
    assert_eq!(
        listed_keys(&emulator, domain, &browsing, json!({})).await,
        on_browsing,
        "expected the browsing profile to hold exactly the events naming it"
    );
    assert_eq!(
        listed_keys(&emulator, domain, &other, json!({})).await,
        on_other,
        "expected the other profile to hold exactly the one event naming it"
    );

    // The event identifier is what identifies the object, so sending the first event again
    // is the same object rather than a second copy of it.
    let (case, repeated, _) = &rows[0];
    let again = ingest(&emulator, domain, case, repeated).await;
    assert!(
        on_browsing.contains(&again),
        "case {case:?}: re-sending one event must derive the key it already has, got \
         {again:?} against {on_browsing:?}"
    );
    assert_eq!(
        listed_keys(&emulator, domain, &browsing, json!({})).await,
        on_browsing,
        "case {case:?}: re-sending one event stores no second copy of it"
    );
}

/// RULE: the two key roles are resolved out of the event's own members, so an event carrying
/// neither its identifier nor the profile it belongs to is still refused with the service's
/// fixed sentence, and nothing is stored for it.
///
/// The table spans which role is missing, a role whose member is present but carries no
/// value, and a profile id written somewhere other than the member the key reads.
#[tokio::test]
async fn an_event_missing_a_key_role_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    let domain = "clickstreamkeydom";
    emulator.create_domain(domain, 7).await;
    put_object_type(&emulator, domain).await;
    let profile_id = emulator
        .create_profile(domain, json!({ "FirstName": "Jane", "LastName": "Doe" }))
        .await;

    let rows: Vec<(&str, Value)> = vec![
        (
            "an event naming no profile at all",
            json!({ "EventId": "evt-no-user", "EventType": "page_view" }),
        ),
        (
            "an event whose User carries an empty profile id",
            json!({ "EventId": "evt-empty-user", "User": { "ProfileId": "" } }),
        ),
        (
            "an event carrying no event identifier",
            json!({ "EventType": "page_view", "User": { "ProfileId": profile_id.clone() } }),
        ),
        (
            "an event naming the profile outside the member the key reads",
            json!({ "EventId": "evt-flat", "ProfileId": profile_id.clone() }),
        ),
        (
            "an event whose session carries the profile instead of User",
            json!({ "EventId": "evt-session", "Session": { "ProfileId": profile_id.clone() } }),
        ),
    ];

    for (case, submitted) in &rows {
        let (status, body) = put_event(&emulator, domain, submitted).await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (400, "BadRequestException", KEY_DOES_NOT_EXIST),
            "case {case:?}: expected 400 BadRequestException {KEY_DOES_NOT_EXIST:?}, got \
             {status} {body:?}"
        );
    }
    assert!(
        listed_keys(&emulator, domain, &profile_id, json!({}))
            .await
            .is_empty(),
        "a refused event stores nothing against the profile"
    );

    // The same event with both members the keys read is served, so what the refusals above
    // rejected is the missing role and nothing else.
    let served = event(
        "evt-complete",
        "page_view",
        "session-1",
        &profile_id,
        json!({ "Page": { "Title": "Compare plans", "Location": "https://www.example.com/plans" } }),
    );
    let key = ingest(&emulator, domain, "a complete event", &served).await;
    assert_eq!(
        listed_keys(&emulator, domain, &profile_id, json!({})).await,
        vec![key],
        "expected the complete event to be the one object the profile holds"
    );
}
