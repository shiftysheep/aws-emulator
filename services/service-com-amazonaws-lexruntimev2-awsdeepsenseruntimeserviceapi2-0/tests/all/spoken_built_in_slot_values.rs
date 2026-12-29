// SPDX-License-Identifier: CC0-1.0

//! What a SPOKEN turn resolves for a slot whose type Amazon Lex supplies, and the
//! members a slot holding one value is reported with.
//!
//! RULE 1: "interpret the user input using the machine learning model built for
//! the bot" — what a built locale can hear is the sample utterances of its
//! intents with each `{SlotName}` placeholder filled by a value of that slot's
//! TYPE, and each of those values on its own as the answer to the slot's prompt.
//! Which values those are is the type's business: the vocabulary the bot author
//! wrote for a type the bot declares, and the type's OWN values for one Amazon
//! Lex supplies, for which the bot holds no vocabulary at all. So a spoken
//! utterance naming a value of a built-in-typed slot is heard with that value and
//! the turn resolves the slot to it, exactly as the typed path does — the two
//! being one turn once the words are known.
//!
//! RULE 1a (the same rule, over what the bot WROTE around the value): which
//! values of a slot's type can be heard in its position does not depend on how
//! long the bot's own wording around that position is, nor on where in that
//! type's catalogue the value sits — the words the user says for the slot are the
//! type's, and the wording is the bot's. So a value said inside a long sample
//! utterance resolves the slot as the same value said inside a short one does,
//! and the last value the type names is heard as its first is; while words that
//! are no value of the type resolve nothing, whichever wording surrounds them.
//!
//! RULE 2: a slot holding a single value is reported with the `value` that holds
//! it, under the `shape` that names that member, and nothing else. Every member of
//! `Slot` is optional, and three of them carry a value — the `value` of a single
//! value, the `values` of a list and the `subSlots` of a composite — with `shape`
//! NAMING which of them a reader's value is in: "when the `shape` value is `List`,
//! it indicates that the `values` field contains a list of slot values. When the
//! value is `Scalar`, it indicates that the `value` field contains a single value"
//! (`Slot$shape`). So a slot holding one value is answered with that `value` under
//! the shape `Scalar`, and no list of values beside it.
//!
//! The rows span what each rule generalises over: for rule 1a, how long the bot's
//! own wording around the slot is (a short sample utterance against one of more
//! than twice the words), where in the type's catalogue the value said sits (its
//! first, one in its middle, its last) and whether what was said in the slot's
//! position is a value of the type at all; for rule 1, which built-in type
//! the slot names (one normalizing a number, one normalizing a time), which value
//! of it was said, and whether it was said inside the utterance that named the
//! intent or as the answer to the slot's own prompt; for rule 2, which path
//! filled the slot (an utterance that named it, an answer to its prompt), whether
//! its type is the bot's own or Amazon's, and whether the type determined one
//! reading or left several candidates.
//!
//! Every bot is AUTHORED through the Lex Models V2 control plane mounted beside
//! the runtime, and every value is read back with `GetSession`, so what is
//! asserted is what the turn STORED.

use std::collections::BTreeSet;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_polly_parrot_v1::ops::synthesize_speech as polly;

use crate::harness::Emulator;
use crate::recognize_text_nlu::{build, control, id, say, Bot, LOCALE, ROLE_ARN, THRESHOLD};

/// The built-in slot types the rows name, as a slot references one
/// (`BuiltInOrCustomSlotTypeId`'s own `^((AMAZON\.)[a-zA-Z_]+?|[0-9a-zA-Z]+)$`).
const AMAZON_NUMBER: &str = "AMAZON.Number";
/// See [`AMAZON_NUMBER`].
const AMAZON_TIME: &str = "AMAZON.Time";

/// The PCM spelling the spoken payloads below are declared in, with the rate its
/// parameters give — the lowest rate `requestContentType` lists, which is what a
/// voice client sends.
const PCM_CONTENT_TYPE: &str =
    "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; is-big-endian=false";
/// See [`PCM_CONTENT_TYPE`].
const PCM_RATE: u32 = 8000;

/// One bot of the spoken table: the intent, the slot of a built-in type it
/// elicits, the sample utterance that names that slot and the one that names no
/// slot at all.
struct SpokenBot {
    bot: Bot,
    slot: &'static str,
}

/// `words`, spoken as the signed 16-bit little-endian mono samples
/// [`PCM_CONTENT_TYPE`] declares — the audio a voice client sends.
///
/// Rendered through the same source-filter acoustic model the emulator's Amazon
/// Polly synthesises with, which is what a client holding audio of that sentence
/// sends; nothing of the recogniser itself is reused to make them.
fn spoken(words: &str) -> Bytes {
    let utterance = polly::plan::plan(words, "text", &polly::lexicon::Lexicons::default())
        .expect("the words plan into an utterance");
    let samples = polly::render::render(
        &utterance,
        PCM_RATE,
        polly::render::Timbre::for_gender(Some("Female")),
    );
    Bytes::from(polly::audio::pcm(&samples))
}

/// Author a bot whose intent declares `slot` of `slot_type`, the sample utterance
/// `naming` that names it in the position its value is said in, and `plain`,
/// which names no slot — built, so the runtime can serve a turn against it.
async fn spoken_bot(
    emulator: &Emulator,
    bot_name: &str,
    intent: &str,
    slot: &'static str,
    slot_type: &str,
    naming: &str,
    plain: &str,
) -> SpokenBot {
    let created = control(
        emulator,
        "PUT",
        "/bots",
        json!({
            "botName": bot_name,
            "roleArn": ROLE_ARN,
            "dataPrivacy": {"childDirected": false},
            "idleSessionTTLInSeconds": 300,
            "botType": "Bot",
        }),
        202,
        "CreateBot",
    )
    .await;
    let bot_id = id(&created, "botId");

    control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales"),
        json!({"localeId": LOCALE, "nluIntentConfidenceThreshold": THRESHOLD}),
        202,
        "CreateBotLocale",
    )
    .await;

    let sample_utterances = json!([{"utterance": naming}, {"utterance": plain}]);
    let authored = control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents"),
        json!({"intentName": intent, "sampleUtterances": sample_utterances}),
        200,
        "CreateIntent",
    )
    .await;
    let intent_id = id(&authored, "intentId");

    let created_slot = control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents/{intent_id}/slots"),
        json!({
            "slotName": slot,
            "slotTypeId": slot_type,
            "valueElicitationSetting": {
                "slotConstraint": "Required",
                "promptSpecification": {
                    "messageGroups": [{
                        "message": {"plainTextMessage": {"value": "Which one?"}},
                    }],
                    "maxRetries": 2,
                },
            },
        }),
        200,
        "CreateSlot",
    )
    .await;
    let slot_id = id(&created_slot, "slotId");

    control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents/{intent_id}"),
        json!({
            "intentName": intent,
            "sampleUtterances": sample_utterances,
            "slotPriorities": [{"priority": 1, "slotId": slot_id}],
        }),
        200,
        "UpdateIntent",
    )
    .await;

    let aliases = control(
        emulator,
        "POST",
        &format!("/bots/{bot_id}/botaliases"),
        json!({}),
        200,
        "ListBotAliases",
    )
    .await;
    let bot_alias_id = aliases
        .get("botAliasSummaries")
        .and_then(Value::as_array)
        .and_then(|summaries| summaries.first())
        .map(|summary| id(summary, "botAliasId"))
        .unwrap_or_else(|| panic!("the bot must have the test alias, got {aliases:?}"));

    build(emulator, &bot_id).await;
    SpokenBot {
        bot: Bot {
            bot_id,
            bot_alias_id,
            locale_id: LOCALE.to_string(),
        },
        slot,
    }
}

/// Speak `words` into one `RecognizeUtterance` of `session_id` and answer the
/// session state it reported.
async fn speak(emulator: &Emulator, bot: &Bot, session_id: &str, case: &str, words: &str) -> Value {
    let reply = emulator
        .send_raw(
            "POST",
            &format!("{}/utterance", bot.session(session_id)),
            spoken(words),
            PCM_CONTENT_TYPE,
            &[],
        )
        .await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: a spoken turn is served, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(
        reply.header("x-amz-lex-input-mode").as_deref(),
        Some("Speech"),
        "case {case:?}: the turn ran in the mode the request arrived in"
    );
    reply
        .lex_header("x-amz-lex-session-state")
        .unwrap_or_else(|| panic!("case {case:?}: a turn reports its session state"))
}

/// The members one slot entry of a reported dialog state carries, or `None` for
/// an entry the state reports as the documented `null`.
fn slot_members(state: &Value, slot: &str) -> Option<BTreeSet<String>> {
    let entry = state.pointer(&format!("/intent/slots/{slot}"))?;
    Some(entry.as_object()?.keys().cloned().collect())
}

/// The value the slot holds in a reported dialog state, as
/// (interpretedValue, resolvedValues).
fn slot_value(state: &Value, slot: &str) -> (Option<String>, Vec<String>) {
    let value = state.pointer(&format!("/intent/slots/{slot}/value"));
    let interpreted = value
        .and_then(|value| value.get("interpretedValue"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let resolved = value
        .and_then(|value| value.get("resolvedValues"))
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    (interpreted, resolved)
}

/// One row of the spoken table: the case's name, the bot it is said to, the
/// sentences said in order, and the value the slot must then hold — its
/// interpreted value and its resolutions. Factored into a `type` so the table's
/// shape has a name of its own.
type SpokenRow<'a> = (
    &'static str,
    &'a SpokenBot,
    Vec<&'static str>,
    &'static str,
    Vec<&'static str>,
);

/// RULE 1: a value of a slot's built-in type, SAID, is heard and resolved — in
/// the utterance that named the intent and as the answer to the slot's own
/// prompt.
#[tokio::test]
async fn a_spoken_value_of_a_built_in_slot_type_fills_the_slot() {
    let emulator = Emulator::new();
    let nights = spoken_bot(
        &emulator,
        "SpokenNumberBot",
        "ReserveCabin",
        "Nights",
        AMAZON_NUMBER,
        "reserve a cabin for {Nights} nights",
        "reserve a cabin",
    )
    .await;
    let pickup = spoken_bot(
        &emulator,
        "SpokenTimeBot",
        "BookTable",
        "Pickup",
        AMAZON_TIME,
        "book a table at {Pickup}",
        "book a table",
    )
    .await;

    // (case, the bot, the sentences to say in order, the value the slot must hold
    //  and the resolutions it must report)
    let rows: Vec<SpokenRow<'_>> = vec![
        (
            "a number said inside the utterance that named the intent",
            &nights,
            vec!["reserve a cabin for four nights"],
            "4",
            vec!["4"],
        ),
        (
            "another value of the same type, in the same utterance",
            &nights,
            vec!["reserve a cabin for two nights"],
            "2",
            vec!["2"],
        ),
        (
            "a number said as the answer to the slot's own prompt",
            &nights,
            vec!["reserve a cabin", "seven"],
            "7",
            vec!["7"],
        ),
        (
            "a time said inside the utterance that named the intent",
            &pickup,
            vec!["book a table at noon"],
            "12:00",
            vec!["12:00"],
        ),
        (
            "a time said as the answer to the slot's own prompt",
            &pickup,
            vec!["book a table", "midnight"],
            "00:00",
            vec!["00:00"],
        ),
    ];

    for (index, (case, spoken_bot, sentences, interpreted, resolved)) in rows.iter().enumerate() {
        let session = format!("spoken-built-in-{index}");
        let mut state = Value::Null;
        for words in sentences {
            state = speak(&emulator, &spoken_bot.bot, &session, case, words).await;
        }
        let held = slot_value(&state, spoken_bot.slot);
        assert_eq!(
            (held.0.as_deref(), held.1.clone()),
            (
                Some(*interpreted),
                resolved.iter().map(|value| (*value).to_string()).collect()
            ),
            "case {case:?}: the spoken value of the slot's type must fill it, got {state}"
        );

        // ROUND TRIP: what the turn resolved is session state, so the
        // conversation reads back with it.
        let read = emulator
            .send("GET", &spoken_bot.bot.session(&session), None)
            .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the session must read back, got {} {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let stored = read.json();
        let stored_state = stored
            .get("sessionState")
            .unwrap_or_else(|| panic!("case {case:?}: GetSession reports the session state"));
        assert_eq!(
            slot_value(stored_state, spoken_bot.slot),
            held,
            "case {case:?}: GetSession reports the value the turn stored, got {stored}"
        );
    }
}

/// RULE 1a: which values of a slot's type can be heard in its position is the
/// TYPE's business, so it does not depend on the bot's wording around that
/// position nor on where in the type's catalogue the value sits — and words that
/// are no value of the type resolve nothing, whichever wording surrounds them.
#[tokio::test]
async fn a_spoken_value_is_heard_whatever_wording_the_bot_wrote_around_it() {
    let emulator = Emulator::new();
    // The same intent and the same `AMAZON.Number` slot, written once with a
    // short utterance around the slot and once with one of more than twice the
    // words — the only difference between the two bots.
    let short = spoken_bot(
        &emulator,
        "ShortWordingBot",
        "ReserveCabin",
        "nights",
        AMAZON_NUMBER,
        "reserve a cabin for {nights} nights",
        "reserve a cabin",
    )
    .await;
    let long = spoken_bot(
        &emulator,
        "LongWordingBot",
        "ReserveCabin",
        "nights",
        AMAZON_NUMBER,
        "I would like to reserve a cabin for {nights} nights",
        "I would like to reserve a cabin",
    )
    .await;

    // (case, the bot, the sentence said, the value the slot must then hold)
    //
    // The rows differ along how long the bot's own wording around the slot is,
    // where in the catalogue of `AMAZON.Number` the value said sits — its first
    // one-word reading, one in the middle and its last, which a catalogue read
    // only as far as its first few values would never offer — and whether what
    // was said in the slot's position is a value of the type at all.
    let rows: Vec<(&str, &SpokenBot, &str, Option<&str>)> = vec![
        (
            "a value said inside a short wording",
            &short,
            "reserve a cabin for one nights",
            Some("1"),
        ),
        (
            "the same value said inside a long wording",
            &long,
            "I would like to reserve a cabin for one nights",
            Some("1"),
        ),
        (
            "a value from the middle of the catalogue, long wording",
            &long,
            "I would like to reserve a cabin for four nights",
            Some("4"),
        ),
        (
            "the same value, short wording",
            &short,
            "reserve a cabin for four nights",
            Some("4"),
        ),
        (
            "the last value of the catalogue, long wording",
            &long,
            "I would like to reserve a cabin for nine nights",
            Some("9"),
        ),
        (
            "the last value of the catalogue, short wording",
            &short,
            "reserve a cabin for nine nights",
            Some("9"),
        ),
        (
            "a word the type can read as no number, long wording",
            &long,
            "I would like to reserve a cabin for pickle nights",
            None,
        ),
        (
            "a word the type can read as no number, short wording",
            &short,
            "reserve a cabin for pickle nights",
            None,
        ),
        (
            "another word outside the type, long wording",
            &long,
            "I would like to reserve a cabin for cardboard nights",
            None,
        ),
    ];

    for (index, (case, spoken_bot, said, owed)) in rows.iter().enumerate() {
        let session = format!("spoken-wording-{index}");
        let state = speak(&emulator, &spoken_bot.bot, &session, case, said).await;
        let held = slot_value(&state, spoken_bot.slot);
        let owed_resolved: Vec<String> = owed.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            (held.0.as_deref(), held.1.as_slice()),
            (*owed, owed_resolved.as_slice()),
            "case {case:?}: expected the slot to hold {owed:?}, got {state}"
        );

        // ROUND TRIP: what the turn resolved is session state, so the
        // conversation reads back with it.
        let read = emulator
            .send("GET", &spoken_bot.bot.session(&session), None)
            .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the session must read back, got {} {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let stored = read.json();
        let stored_state = stored
            .get("sessionState")
            .unwrap_or_else(|| panic!("case {case:?}: GetSession reports the session state"));
        assert_eq!(
            slot_value(stored_state, spoken_bot.slot),
            held,
            "case {case:?}: GetSession reports what the turn stored, got {stored}"
        );
    }
}

/// RULE 2: a slot holding one value carries that `value` under the shape
/// `Scalar` and no list beside it — whatever filled it, whosever type it is, and
/// whether or not the type settled on one reading — in the turn's own session
/// state and in the state read back.
#[tokio::test]
async fn a_slot_holding_one_value_carries_that_value_under_the_scalar_shape() {
    let emulator = Emulator::new();
    // A slot of a type the BOT declares, with its own vocabulary and synonyms.
    let pizza = crate::recognize_text_nlu::pizza_bot(
        &emulator,
        "ScalarPizzaBot",
        Some("TopResolution"),
        true,
        None,
    )
    .await;
    // A slot of a type AMAZON supplies, whose values are normalized: one answer
    // the type settles on one reading of, and one it reads two ways.
    let clock = crate::built_in_slot_values::built_bot(&emulator, "ScalarClockBot", AMAZON_TIME)
        .await;

    // (case, the bot, the slot, the utterances to say in order)
    let rows: Vec<(&str, &Bot, &str, Vec<&str>)> = vec![
        (
            "a slot filled by the utterance that named the intent",
            &pizza,
            crate::recognize_text_nlu::PIZZA_SIZE,
            vec!["I want a large pizza"],
        ),
        (
            "a slot filled by a synonym answering its own prompt",
            &pizza,
            crate::recognize_text_nlu::PIZZA_SIZE,
            vec!["I want to order a pizza", "big"],
        ),
        (
            "a slot of a built-in type whose answer settles one reading",
            &clock,
            crate::built_in_slot_values::SLOT,
            vec!["book a table", "3:30 pm"],
        ),
        (
            "a slot of a built-in type whose answer is read two ways",
            &clock,
            crate::built_in_slot_values::SLOT,
            vec!["book a table", "7"],
        ),
    ];

    for (index, (case, bot, slot, utterances)) in rows.iter().enumerate() {
        let session = format!("scalar-{index}");
        let mut turn = Value::Null;
        for text in utterances {
            turn = say(&emulator, bot, &session, text).await;
        }
        let state = turn
            .get("sessionState")
            .unwrap_or_else(|| panic!("case {case:?}: a turn reports its session state"));
        let members = slot_members(state, slot).unwrap_or_else(|| {
            panic!("case {case:?}: the slot must be filled, got {turn}")
        });
        let due: BTreeSet<String> = ["shape".to_string(), "value".to_string()]
            .into_iter()
            .collect();
        assert_eq!(
            members, due,
            "case {case:?}: a slot holding one value carries that value and the shape \
             naming the member it is in, got {state}"
        );
        assert_eq!(
            state
                .pointer(&format!("/intent/slots/{slot}/shape"))
                .and_then(Value::as_str),
            Some("Scalar"),
            "case {case:?}: the one value is the slot's own `value`, which is the member \
             the shape Scalar names, got {state}"
        );

        let read = emulator.send("GET", &bot.session(&session), None).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the session must read back, got {} {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let stored = read.json();
        let stored_state = stored
            .get("sessionState")
            .unwrap_or_else(|| panic!("case {case:?}: GetSession reports the session state"));
        assert_eq!(
            slot_members(stored_state, slot),
            Some(due),
            "case {case:?}: the state read back carries the same members, got {stored}"
        );
    }
}
