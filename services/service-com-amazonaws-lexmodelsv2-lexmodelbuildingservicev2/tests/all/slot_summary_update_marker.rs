// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the update marker a `ListSlots` summary carries.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the paging and the timestamp serialization are
//! exercised exactly as a client sees them. The harness, the bot, locale, intent and slot
//! helpers are the other suites', reused rather than copied.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one case:
//! `SlotSummary.lastUpdatedDateTime` is modelled as "the timestamp of the last date and time
//! that the slot was updated"
//! (`smithy_query(query="shape",shape="SlotSummary")`), so a slot summary carries it only
//! once an update has replaced the slot's definition — the instant of the most recent such
//! update — and a slot that has only been created carries no such member at all, whatever
//! the slot's definition, however the listing was asked for, and in whichever version of the
//! bot holds the slot. The slot's own reader keeps reporting the instant its definition was
//! last written, which for a slot nothing has updated is the instant it was created at
//! (`smithy_query(query="shape",shape="DescribeSlotResponse")`: "a timestamp of the date and
//! time that the slot was last updated", beside `creationDateTime`).

use serde_json::{json, Map, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, member, seconds, text};
use crate::intents_and_builds::{create_intent, intent_body};
use crate::slot_type::host_locale;
use crate::slots::{slot_body, slot_uri, slots_uri};

/// The locale every slot of this suite is defined in.
const LOCALE: &str = "en_US";

/// The most pages one listing of this suite is read over: every one of its intents holds a
/// handful of slots, so a listing that asks for one entry per page is exhausted long before
/// this, and a listing that never stopped handing out a token is a failure rather than a
/// loop.
const MAX_PAGES: usize = 10;

/// One slot of the intent under test: how its definition reads, and how many times an
/// update has replaced that definition.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The members the create carries beside the two required ones.
    extra: Value,
    updates: usize,
}

/// What the service itself reported about one stored slot, as the listing is then read
/// against.
struct Reported {
    case: &'static str,
    slot_id: String,
    updates: usize,
    /// The instant `CreateSlot` reported as the slot's `creationDateTime`.
    created_at: f64,
    /// The `lastUpdatedDateTime` each `UpdateSlot` of this slot reported, in order.
    update_stamps: Vec<Value>,
}

/// Create one slot of `intent_id`, then replace its definition `updates` times, and answer
/// what the service reported for it.
async fn stored_slot(
    router: &MultiServiceRouter,
    bot_id: &str,
    intent_id: &str,
    row: &Row,
) -> Reported {
    let case = row.case;
    let (status, created) = call(
        router,
        "PUT",
        &slots_uri(bot_id, state::DRAFT_BOT_VERSION, LOCALE, intent_id),
        Some(slot_body(row.name, row.extra.clone())),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateSlot to answer 200, got {status} {created:?}"
    );
    let slot_id = text(&created, "slotId");
    let created_at = seconds(&created, "creationDateTime");

    let mut update_stamps = Vec::new();
    for round in 0..row.updates {
        let (status, replaced) = call(
            router,
            "PUT",
            &slot_uri(bot_id, state::DRAFT_BOT_VERSION, LOCALE, intent_id, &slot_id),
            Some(slot_body(
                row.name,
                json!({ "description": format!("replaced {round}") }),
            )),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateSlot to answer 200, got {status} {replaced:?}"
        );
        update_stamps.push(member(&replaced, "lastUpdatedDateTime"));
    }

    Reported {
        case,
        slot_id,
        updates: row.updates,
        created_at,
        update_stamps,
    }
}

/// Every summary a listing reports, read over as many pages as it hands out tokens for.
async fn all_summaries(
    router: &MultiServiceRouter,
    case: &str,
    uri: &str,
    request: &Value,
) -> Vec<Value> {
    let mut summaries = Vec::new();
    let mut next_token: Option<String> = None;
    for page in 0..MAX_PAGES {
        let mut body: Map<String, Value> = request
            .as_object()
            .cloned()
            .expect("the listing request is a JSON object");
        if let Some(token) = next_token.take() {
            body.insert("nextToken".to_string(), Value::String(token));
        }
        let (status, listed) = call(router, "POST", uri, Some(Value::Object(body))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSlots to answer 200 on page {page}, got {status} \
             {listed:?}"
        );
        summaries.extend(
            member(&listed, "slotSummaries")
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        match member(&listed, "nextToken").as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => return summaries,
        }
    }
    panic!("case {case:?}: the listing handed out a token on every one of {MAX_PAGES} pages");
}

/// The one summary of `summaries` that reports `slot_id`.
fn summary_of(case: &str, summaries: &[Value], slot_id: &str) -> Value {
    let found: Vec<&Value> = summaries
        .iter()
        .filter(|entry| text(entry, "slotId") == slot_id)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: the listing must hold exactly one entry for {slot_id}, got \
         {summaries:?}"
    );
    found[0].clone()
}

#[tokio::test]
async fn a_slot_summary_carries_an_update_instant_only_once_an_update_replaced_the_slot() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotUpdateMarkerBot", LOCALE).await;
    let intent_id = create_intent(
        &router,
        &bot_id,
        LOCALE,
        &intent_body(
            "OrderPizza",
            json!({ "sampleUtterances": [{ "utterance": "I want to order a pizza" }] }),
        ),
    )
    .await;

    // The rows differ in HOW MANY times the definition was replaced — none, once, twice —
    // and in what the definition carries, so what decides the member is the update rather
    // than the slot's shape. Several slots of one intent are listed in one page together, so
    // the marked and the unmarked entries are read off the same response.
    let rows = [
        Row {
            case: "only the required members, never updated",
            name: "PizzaSize",
            extra: json!({}),
            updates: 0,
        },
        Row {
            case: "a description and a built-in slot type, never updated",
            name: "PizzaCount",
            extra: json!({
                "description": "how many pizzas",
                "slotTypeId": "AMAZON.Number",
            }),
            updates: 0,
        },
        Row {
            case: "only the required members, updated once",
            name: "PizzaCrust",
            extra: json!({}),
            updates: 1,
        },
        Row {
            case: "an obfuscation setting, updated twice",
            name: "PizzaAddress",
            extra: json!({
                "obfuscationSetting": { "obfuscationSettingType": "DefaultObfuscation" },
            }),
            updates: 2,
        },
    ];

    let mut reported = Vec::new();
    for row in &rows {
        reported.push(stored_slot(&router, &bot_id, &intent_id, row).await);
    }

    let uri = slots_uri(&bot_id, state::DRAFT_BOT_VERSION, LOCALE, &intent_id);
    let summaries = all_summaries(&router, "one page of every slot", &uri, &json!({})).await;

    for slot in &reported {
        let case = slot.case;
        let summary = summary_of(case, &summaries, &slot.slot_id);
        let marker = member(&summary, "lastUpdatedDateTime");

        match slot.update_stamps.last() {
            None => assert_eq!(
                marker,
                Value::Null,
                "case {case:?}: a slot nothing has updated must carry no \
                 lastUpdatedDateTime, got {summary:?}"
            ),
            Some(latest) => {
                assert_eq!(
                    &marker, latest,
                    "case {case:?}: the summary must report the instant of the most recent \
                     update, got {summary:?}"
                );
                // An update never stamps an instant before the slot existed, and a second
                // update never moves the marker backwards.
                let at = marker.as_f64().unwrap_or(f64::NAN);
                assert!(
                    at >= slot.created_at,
                    "case {case:?}: the update instant {at} must not precede the creation \
                     instant {}, got {summary:?}",
                    slot.created_at
                );
                for earlier in &slot.update_stamps[..slot.updates - 1] {
                    let earlier_at = earlier.as_f64().unwrap_or(f64::NAN);
                    assert!(
                        at >= earlier_at,
                        "case {case:?}: the marker {at} must not precede an earlier update's \
                         {earlier_at}, got {summary:?}"
                    );
                }
            }
        }

        // The slot's own reader reports the instant its definition was last WRITTEN, so it
        // carries the member whether or not an update has happened: the create is that write
        // while nothing has replaced it.
        let (status, described) = call(
            &router,
            "GET",
            &slot_uri(
                &bot_id,
                state::DRAFT_BOT_VERSION,
                LOCALE,
                &intent_id,
                &slot.slot_id,
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
        );
        match slot.update_stamps.last() {
            None => assert!(
                (seconds(&described, "lastUpdatedDateTime") - slot.created_at).abs() < 1e-3,
                "case {case:?}: a read of a slot nothing has updated must report the instant \
                 it was created at ({}), got {described:?}",
                slot.created_at
            ),
            Some(latest) => assert_eq!(
                &member(&described, "lastUpdatedDateTime"),
                latest,
                "case {case:?}: a read of an updated slot must report the update's instant, \
                 got {described:?}"
            ),
        }
    }
}

#[tokio::test]
async fn the_update_marker_is_the_slot_s_whatever_the_listing_asked_for() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotMarkerPagingBot", LOCALE).await;
    let intent_id = create_intent(
        &router,
        &bot_id,
        LOCALE,
        &intent_body(
            "OrderDrink",
            json!({ "sampleUtterances": [{ "utterance": "I want a drink" }] }),
        ),
    )
    .await;

    let untouched = stored_slot(
        &router,
        &bot_id,
        &intent_id,
        &Row {
            case: "the slot nothing updated",
            name: "DrinkSize",
            extra: json!({}),
            updates: 0,
        },
    )
    .await;
    let replaced = stored_slot(
        &router,
        &bot_id,
        &intent_id,
        &Row {
            case: "the slot an update replaced",
            name: "DrinkFlavour",
            extra: json!({}),
            updates: 1,
        },
    )
    .await;
    let update_stamp = replaced
        .update_stamps
        .last()
        .cloned()
        .expect("the update reported an instant");

    // The rows differ in HOW the listing was asked for — the whole page, one entry per page,
    // either sort attribute, either order, and a filter over the name — because the marker is
    // a property of the slot rather than of the request.
    let requests: [(&str, Value); 6] = [
        ("the whole page", json!({})),
        ("one entry per page", json!({ "maxResults": 1 })),
        (
            "sorted by name, descending",
            json!({ "sortBy": { "attribute": "SlotName", "order": "Descending" } }),
        ),
        (
            "sorted by last update, ascending",
            json!({ "sortBy": { "attribute": "LastUpdatedDateTime", "order": "Ascending" } }),
        ),
        (
            "sorted by last update, descending, one entry per page",
            json!({
                "maxResults": 1,
                "sortBy": { "attribute": "LastUpdatedDateTime", "order": "Descending" },
            }),
        ),
        (
            "filtered to the slots whose name contains Drink",
            json!({ "filters": [{ "name": "SlotName", "operator": "CO", "values": ["Drink"] }] }),
        ),
    ];

    let uri = slots_uri(&bot_id, state::DRAFT_BOT_VERSION, LOCALE, &intent_id);
    for (case, request) in &requests {
        let summaries = all_summaries(&router, case, &uri, request).await;
        let quiet = summary_of(case, &summaries, &untouched.slot_id);
        assert_eq!(
            member(&quiet, "lastUpdatedDateTime"),
            Value::Null,
            "case {case:?}: a slot nothing has updated must carry no lastUpdatedDateTime, \
             got {summaries:?}"
        );
        let touched = summary_of(case, &summaries, &replaced.slot_id);
        assert_eq!(
            member(&touched, "lastUpdatedDateTime"),
            update_stamp,
            "case {case:?}: an updated slot must report its update instant, got {summaries:?}"
        );
    }

    // A numbered version is a snapshot of the locale it was taken from, so each slot's
    // marker is snapshotted with it: the copy of the updated slot still reports that update
    // and the copy of the untouched one still reports nothing.
    let (status, created) = call(
        &router,
        "PUT",
        &format!("/bots/{bot_id}/botversions"),
        Some(json!({
            "botVersionLocaleSpecification": {
                LOCALE: { "sourceBotVersion": state::DRAFT_BOT_VERSION },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected CreateBotVersion to answer 202, got {status} {created:?}"
    );
    let numbered = text(&created, "botVersion");
    let case = "the copy a numbered version snapshotted";
    let summaries = all_summaries(
        &router,
        case,
        &slots_uri(&bot_id, &numbered, LOCALE, &intent_id),
        &json!({}),
    )
    .await;
    let quiet = summary_of(case, &summaries, &untouched.slot_id);
    assert_eq!(
        member(&quiet, "lastUpdatedDateTime"),
        Value::Null,
        "case {case:?}: the snapshot of a slot nothing has updated must carry no \
         lastUpdatedDateTime, got {summaries:?}"
    );
    let touched = summary_of(case, &summaries, &replaced.slot_id);
    assert_eq!(
        member(&touched, "lastUpdatedDateTime"),
        update_stamp,
        "case {case:?}: the snapshot of an updated slot must report that update's instant, \
         got {summaries:?}"
    );
}
