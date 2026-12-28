// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `lastUpdatedDateTime` every read of a stored definition
//! reports — the member `DescribeSlot` is read for here, asserted over every resource of a
//! bot locale that carries it.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket, so the restJson1 routing and the timestamp serialization are exercised
//! exactly as a client sees them. The harness, the bot/locale setup and the intent, slot
//! type and slot helpers are the other suites', reused rather than copied.
//!
//! The rule under test, asserted over a TABLE of resource kinds rather than one case: a
//! read of a stored resource reports, as `lastUpdatedDateTime`, the instant its definition
//! was last WRITTEN — the instant of its create while nothing has replaced the definition,
//! and the instant of the most recent update afterwards — so the member is never absent
//! from a read of a resource the account holds, and the instant the resource was created
//! at keeps being reported beside it. Each row covers one resource kind of one locale, its
//! own reader (`DescribeSlot`, `DescribeSlotType`, `DescribeIntent`), its own listing
//! projection and its own update operation.
//!
//! A listing's per-item projection reports the member its own summary models. A slot
//! summary's is modelled as the instant the slot was UPDATED, so it is absent until an
//! update has happened and carries that update's instant afterwards
//! ([`Row::summary_marks_updates_only`]); the other summaries report their resource's last
//! write, the same instant their reader does.
//!
//! The stored record is AGED in the store between the create and the update
//! ([`AGE`]), so "the update re-stamped the member" is observable from the two values the
//! service itself reports rather than from how fast the host ran the test.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator_with_engine, member, seconds, text};
use crate::intents_and_builds::{create_intent, intent_body, intent_uri, intents_uri};
use crate::slot_type::{
    create_slot_type, host_locale, slot_type_body, slot_type_uri, slot_types_uri,
};
use crate::slots::{slot_body, slot_uri, slots_uri};

/// This service's store, as a test that ages a stored record reaches it.
type Store = state::ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State;

/// How far back a stored record is moved before it is updated: an hour, which is far
/// longer than any run of this suite, so the update's own stamp is unmistakably later than
/// the aged one whatever the host's speed. The service reports timestamps at millisecond
/// resolution, so a gap this size is still a gap after serialization.
const AGE: Duration = Duration::from_secs(3600);

/// The locale every resource of this suite is defined in.
const LOCALE: &str = "en_US";

/// One sample utterance, which every intent these tests create carries.
fn utterance() -> Value {
    json!({ "sampleUtterances": [{ "utterance": "I want to order a pizza" }] })
}

/// Move the stored slot's timestamps back by [`AGE`], the way the clock would have moved
/// them if the slot had been created an hour before this call. A slot nothing has updated
/// carries no update instant to move.
fn age_slot(store: &mut Store, id: &str) {
    for slot in store.slots.values_mut().filter(|slot| slot.slot_id == id) {
        slot.creation_date_time -= AGE;
        slot.updated_date_time = slot.updated_date_time.map(|updated| updated - AGE);
    }
}

/// [`age_slot`] for a stored slot type.
fn age_slot_type(store: &mut Store, id: &str) {
    for slot_type in store
        .slot_types
        .values_mut()
        .filter(|slot_type| slot_type.slot_type_id == id)
    {
        slot_type.creation_date_time -= AGE;
        slot_type.last_updated_date_time -= AGE;
    }
}

/// [`age_slot`] for a stored intent.
fn age_intent(store: &mut Store, id: &str) {
    for intent in store
        .intents
        .values_mut()
        .filter(|intent| intent.intent_id == id)
    {
        intent.creation_date_time -= AGE;
        intent.last_updated_date_time -= AGE;
    }
}

/// One resource kind of one locale: how it is read, how it is listed, how it is updated,
/// and how a test ages its stored record.
struct Row {
    case: &'static str,
    /// The id of the record this row reads, which is also how its listing entry is found.
    id: String,
    /// The reader's URI: `DescribeSlot`'s, `DescribeSlotType`'s, `DescribeIntent`'s.
    describe_uri: String,
    /// The listing's URI, which every one of these collections serves under `POST`.
    list_uri: String,
    /// The listing response member holding the summaries.
    summaries: &'static str,
    /// The summary member carrying the resource's id.
    id_member: &'static str,
    /// A complete new definition for the resource, which its update stores.
    update_body: Value,
    /// The status that update answers with.
    update_status: u16,
    /// Does this kind's summary report an UPDATE alone — the member absent until one has
    /// happened — rather than the instant the definition was last written?
    summary_marks_updates_only: bool,
    age: fn(&mut Store, &str),
}

/// Read the resource and assert the read was served.
async fn describe(router: &MultiServiceRouter, row: &Row) -> Value {
    let (status, described) = call(router, "GET", &row.describe_uri, None).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the read to answer 200, got {status} {described:?}",
        row.case
    );
    described
}

/// The listing entry for this row's resource, which the listing must hold exactly one of.
async fn listed(router: &MultiServiceRouter, row: &Row) -> Value {
    let (status, listing) = call(router, "POST", &row.list_uri, Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the listing to answer 200, got {status} {listing:?}",
        row.case
    );
    let entries: Vec<Value> = member(&listing, row.summaries)
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| text(entry, row.id_member) == row.id)
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "case {:?}: the listing must hold exactly one entry for {}, got {entries:?}",
        row.case,
        row.id
    );
    entries.into_iter().next().expect("the one listed entry")
}

#[tokio::test]
async fn every_read_reports_the_instant_the_definition_was_last_written() {
    let (router, engine) = emulator_with_engine();
    let bot_id = host_locale(&router, "LastUpdatedBot", LOCALE).await;
    let intent_id = create_intent(
        &router,
        &bot_id,
        LOCALE,
        &intent_body("OrderPizza", utterance()),
    )
    .await;
    let slot_type_id = create_slot_type(
        &router,
        &bot_id,
        LOCALE,
        &slot_type_body("PizzaSize", json!({})),
    )
    .await;
    let (status, created) = call(
        &router,
        "PUT",
        &slots_uri(&bot_id, "DRAFT", LOCALE, &intent_id),
        Some(slot_body(
            "Size",
            json!({ "slotTypeId": slot_type_id, "description": "the size of the pizza" }),
        )),
    )
    .await;
    assert_eq!(
        status, 200,
        "the slot must be created, got {status} {created:?}"
    );
    let slot_id = text(&created, "slotId");

    // Each row is one resource kind of the same locale, with the reader, the listing
    // projection and the update operation that kind has. They differ in the resource, in
    // the shape of the record behind it, and in the status its update answers with.
    let rows = vec![
        Row {
            case: "a slot of an intent",
            id: slot_id.clone(),
            describe_uri: slot_uri(&bot_id, "DRAFT", LOCALE, &intent_id, &slot_id),
            list_uri: slots_uri(&bot_id, "DRAFT", LOCALE, &intent_id),
            summaries: "slotSummaries",
            id_member: "slotId",
            update_body: slot_body("Size", json!({ "slotTypeId": "AMAZON.Number" })),
            update_status: 200,
            summary_marks_updates_only: true,
            age: age_slot,
        },
        Row {
            case: "a custom slot type of the locale",
            id: slot_type_id.clone(),
            describe_uri: slot_type_uri(&bot_id, "DRAFT", LOCALE, &slot_type_id),
            list_uri: slot_types_uri(&bot_id, "DRAFT", LOCALE),
            summaries: "slotTypeSummaries",
            id_member: "slotTypeId",
            update_body: slot_type_body(
                "PizzaSizes",
                json!({ "valueSelectionSetting": { "resolutionStrategy": "TopResolution" } }),
            ),
            update_status: 202,
            summary_marks_updates_only: false,
            age: age_slot_type,
        },
        Row {
            case: "an intent of the locale",
            id: intent_id.clone(),
            describe_uri: intent_uri(&bot_id, "DRAFT", LOCALE, &intent_id),
            list_uri: intents_uri(&bot_id, "DRAFT", LOCALE),
            summaries: "intentSummaries",
            id_member: "intentId",
            update_body: intent_body("OrderPizzas", utterance()),
            update_status: 200,
            summary_marks_updates_only: false,
            age: age_intent,
        },
    ];

    // What each row's reader reported once its resource had been updated, so the last
    // check can see that a later update of a sibling left it alone.
    let mut stamps: Vec<(&str, Value)> = Vec::new();

    for row in &rows {
        let case = row.case;

        // A resource nothing has updated yet reports the instant it was created at as the
        // instant its definition was last written.
        let described = describe(&router, row).await;
        assert_ne!(
            member(&described, "lastUpdatedDateTime"),
            Value::Null,
            "case {case:?}: a read must report lastUpdatedDateTime, got {described:?}"
        );
        let created_at = seconds(&described, "creationDateTime");
        assert!(
            (seconds(&described, "lastUpdatedDateTime") - created_at).abs() < 1e-3,
            "case {case:?}: a resource no update has replaced must report its creation \
             instant ({created_at}) as lastUpdatedDateTime, got {described:?}"
        );

        // Age the stored record. What the reader reports moves with it, which is what
        // "the member is read off the stored record" means: it is not an instant the read
        // itself invents.
        {
            let service_state =
                state::service_state(&*engine).expect("the Lex Models V2 store is there");
            let mut store = service_state.lock();
            (row.age)(&mut store, &row.id);
        }
        let aged = describe(&router, row).await;
        let aged_at = seconds(&aged, "lastUpdatedDateTime");
        assert!(
            (aged_at - (created_at - AGE.as_secs_f64())).abs() < 1e-3,
            "case {case:?}: a read must report the stored instant, so an aged record reads \
             back aged, got {aged:?}"
        );
        assert!(
            (seconds(&aged, "creationDateTime") - aged_at).abs() < 1e-3,
            "case {case:?}: the aged record was never updated, so both instants are the \
             same, got {aged:?}"
        );
        let listed_entry = listed(&router, row).await;
        if row.summary_marks_updates_only {
            assert_eq!(
                member(&listed_entry, "lastUpdatedDateTime"),
                Value::Null,
                "case {case:?}: a summary that marks updates alone must omit the member \
                 while nothing has updated the resource, got {listed_entry:?}"
            );
        } else {
            assert_eq!(
                member(&listed_entry, "lastUpdatedDateTime"),
                member(&aged, "lastUpdatedDateTime"),
                "case {case:?}: the listing must report the same instant the read does, got \
                 {listed_entry:?}"
            );
        }

        // The update REPLACES the definition, so it re-stamps the member, while the
        // instant the resource was created at stays exactly as it was.
        let (status, updated) = call(
            &router,
            "PUT",
            &row.describe_uri,
            Some(row.update_body.clone()),
        )
        .await;
        assert_eq!(
            status, row.update_status,
            "case {case:?}: expected the update to answer {}, got {status} {updated:?}",
            row.update_status
        );
        let after = describe(&router, row).await;
        let restamped = seconds(&after, "lastUpdatedDateTime");
        assert!(
            restamped > aged_at,
            "case {case:?}: an update must re-stamp lastUpdatedDateTime past the stored \
             {aged_at}, got {after:?}"
        );
        assert!(
            (seconds(&after, "creationDateTime") - seconds(&aged, "creationDateTime")).abs()
                < 1e-3,
            "case {case:?}: an update must leave creationDateTime as it was, got {after:?}"
        );
        assert_eq!(
            member(&after, "lastUpdatedDateTime"),
            member(&updated, "lastUpdatedDateTime"),
            "case {case:?}: the read must report the instant the update itself reported, \
             got {after:?}"
        );
        let listed_entry = listed(&router, row).await;
        assert_eq!(
            member(&listed_entry, "lastUpdatedDateTime"),
            member(&after, "lastUpdatedDateTime"),
            "case {case:?}: the listing must report the re-stamped instant too, got \
             {listed_entry:?}"
        );
        stamps.push((case, member(&after, "lastUpdatedDateTime")));
    }

    // Writing one resource of the locale is not a write of its siblings: every record
    // carries the instant of its OWN last write, so the rows updated after a row left that
    // row's instant exactly as its update set it.
    for (row, (case, stamp)) in rows.iter().zip(stamps) {
        let described = describe(&router, row).await;
        assert_eq!(
            member(&described, "lastUpdatedDateTime"),
            stamp,
            "case {case:?}: a write of another resource must not re-stamp this one, got \
             {described:?}"
        );
    }
}
