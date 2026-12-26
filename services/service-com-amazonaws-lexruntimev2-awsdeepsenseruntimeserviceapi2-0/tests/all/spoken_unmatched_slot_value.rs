// SPDX-License-Identifier: CC0-1.0

//! What a SPOKEN turn does with a word the slot's type declares nowhere.
//!
//! RULE: a slot takes a value only where the user SAID one of that value's
//! words. `SlotValueSelectionSetting$resolutionStrategy` documents
//! `TopResolution` as "if there is a resolution list for the slot, return the
//! first value in the resolution list as the slot type value. If there is no
//! resolution list, null is returned", so an answer that is no sample value or
//! synonym of the slot type resolves to nothing: the slot keeps the `null` an
//! unfilled slot is reported with ("if a slot has not been filled, the value is
//! null", `Intent$slots`), the dialog stays on `ElicitSlot` for it with the
//! prompt its `promptSpecification` authors, and the conversation reads back
//! that way. A spoken turn is the same turn a typed one takes once the words are
//! known, so this holds whichever carried the utterance — the words of a slot
//! the recogniser cannot hear as any value of the type are heard as no value at
//! all rather than as whichever value of the type happens to sit closest to
//! them.
//!
//! The rows span what the rule generalises over: which value of the type was
//! said (each one fills the slot), and which word outside the type's values was
//! said instead (none of them fills it). The caller's audio is synthesised with
//! the emulator's own Amazon Polly, which is what a voice client holds and
//! sends; nothing of the recogniser is reused to make it.
//!
//! The bot is AUTHORED through the Lex Models V2 control plane mounted beside
//! the runtime, and every turn is read back with `GetSession`, so what is
//! asserted is what the turn STORED.

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_polly_parrot_v1::ops::synthesize_speech as polly;

use crate::harness::Emulator;
use crate::recognize_text_nlu::{build, control, id, Bot, LOCALE, ROLE_ARN, THRESHOLD};

/// The intent the conversations are about, its slot and that slot's type.
const ORDER_SHAKE: &str = "OrderShake";
/// See [`ORDER_SHAKE`].
const FLAVOR: &str = "Flavor";

/// The values the slot type declares (`SlotTypeValue$sampleValue`), under the
/// `TopResolution` strategy: only a value of this list, or a synonym of one,
/// resolves at all.
const FLAVORS: [&str; 3] = ["chocolate", "vanilla", "strawberry"];

/// The sample utterance naming the slot in the position its value is said in,
/// and the one that names no slot.
const SLOT_UTTERANCE: &str = "i want a {Flavor} shake";
/// See [`SLOT_UTTERANCE`].
const PLAIN_UTTERANCE: &str = "i would like a shake";

/// The prompt authored on the slot (`PromptSpecification`), which is what the
/// bot says while the slot has no value.
const FLAVOR_PROMPT: &str = "Which flavor would you like";

/// The PCM spelling the spoken payloads are declared in, with the rate its
/// parameters give — the lowest rate `requestContentType` lists, which is what a
/// voice client sends.
const PCM_CONTENT_TYPE: &str =
    "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; is-big-endian=false";
/// See [`PCM_CONTENT_TYPE`].
const PCM_RATE: u32 = 8000;

/// `words`, spoken as the signed 16-bit little-endian mono samples
/// [`PCM_CONTENT_TYPE`] declares.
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

/// Author the shake bot: one locale, one slot type declaring [`FLAVORS`] under
/// `TopResolution`, one intent carrying the two sample utterances, and one
/// `Required` slot of that type with [`FLAVOR_PROMPT`] on it — built, so the
/// runtime can serve a turn against it.
async fn shake_bot(emulator: &Emulator) -> Bot {
    let created = control(
        emulator,
        "PUT",
        "/bots",
        json!({
            "botName": "SpokenShakeBot",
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

    let slot_type = control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/slottypes"),
        json!({
            "slotTypeName": "ShakeFlavor",
            "slotTypeValues": FLAVORS
                .iter()
                .map(|value| json!({"sampleValue": {"value": value}}))
                .collect::<Vec<Value>>(),
            "valueSelectionSetting": {"resolutionStrategy": "TopResolution"},
        }),
        200,
        "CreateSlotType",
    )
    .await;
    let slot_type_id = id(&slot_type, "slotTypeId");

    let sample_utterances = json!([
        {"utterance": SLOT_UTTERANCE},
        {"utterance": PLAIN_UTTERANCE},
    ]);
    let intent = control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents"),
        json!({"intentName": ORDER_SHAKE, "sampleUtterances": sample_utterances}),
        200,
        "CreateIntent",
    )
    .await;
    let intent_id = id(&intent, "intentId");

    let slot = control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents/{intent_id}/slots"),
        json!({
            "slotName": FLAVOR,
            "slotTypeId": slot_type_id,
            "valueElicitationSetting": {
                "slotConstraint": "Required",
                "promptSpecification": {
                    "messageGroups": [
                        {"message": {"plainTextMessage": {"value": FLAVOR_PROMPT}}},
                    ],
                    "maxRetries": 1,
                },
            },
        }),
        200,
        "CreateSlot",
    )
    .await;
    let slot_id = id(&slot, "slotId");

    control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents/{intent_id}"),
        json!({
            "intentName": ORDER_SHAKE,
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
    Bot {
        bot_id,
        bot_alias_id,
        locale_id: LOCALE.to_string(),
    }
}

/// The value a reported dialog state holds for the slot, as its
/// `interpretedValue`, or `None` for a slot the state reports no value for.
fn flavor(state: &Value) -> Option<String> {
    state
        .pointer(&format!("/intent/slots/{FLAVOR}/value/interpretedValue"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// RULE: a word the slot type declares nowhere leaves the slot unfilled and the
/// dialog eliciting it with its prompt, while a value of the type fills it —
/// said in the utterance that named the intent, over a spoken turn, and read
/// back from the session.
#[tokio::test]
async fn a_spoken_word_outside_the_slot_types_values_fills_no_slot() {
    let emulator = Emulator::new();
    let bot = shake_bot(&emulator).await;

    // (case, the words the caller speaks, the value the slot must then hold)
    let rows: [(&str, &str, Option<&str>); 5] = [
        (
            "a value of the slot type, said in the utterance",
            "i want a chocolate shake",
            Some("chocolate"),
        ),
        (
            "another value of the same type",
            "i want a strawberry shake",
            Some("strawberry"),
        ),
        (
            "the third value of the type",
            "i want a vanilla shake",
            Some("vanilla"),
        ),
        (
            "a word the slot type declares nowhere",
            "i want a pickle shake",
            None,
        ),
        (
            "another word outside the type's values",
            "i want a cardboard shake",
            None,
        ),
    ];

    for (index, (case, said, owed)) in rows.iter().enumerate() {
        let session = format!("spoken-unmatched-{index}");
        let reply = emulator
            .send_raw(
                "POST",
                &format!("{}/utterance", bot.session(&session)),
                spoken(said),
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
        let state = reply
            .lex_header("x-amz-lex-session-state")
            .unwrap_or_else(|| panic!("case {case:?}: a turn reports its session state"));

        // The intent the words named is the intent of the turn either way: what
        // the slot's own words were heard as does not change which utterance was
        // said.
        assert_eq!(
            state.pointer("/intent/name"),
            Some(&json!(ORDER_SHAKE)),
            "case {case:?}: the utterance names the intent, got {state}"
        );
        let held = flavor(&state);
        assert_eq!(
            held.as_deref(),
            *owed,
            "case {case:?}: expected the slot to hold {owed:?}, got {state}"
        );

        match owed {
            // A slot with no value keeps the dialog on its elicitation, and the
            // bot says the prompt authored on it.
            None => {
                assert_eq!(
                    state.pointer("/dialogAction"),
                    Some(&json!({"type": "ElicitSlot", "slotToElicit": FLAVOR})),
                    "case {case:?}: an unfilled required slot is elicited, got {state}"
                );
                assert_eq!(
                    state.pointer("/intent/state"),
                    Some(&json!("InProgress")),
                    "case {case:?}: the intent is still being elicited, got {state}"
                );
                assert_eq!(
                    state.pointer(&format!("/intent/slots/{FLAVOR}")),
                    Some(&Value::Null),
                    "case {case:?}: an unfilled slot is reported null, got {state}"
                );
                let messages = reply
                    .lex_header("x-amz-lex-messages")
                    .unwrap_or_else(|| panic!("case {case:?}: the turn carries its messages"));
                assert_eq!(
                    messages,
                    json!([{"content": FLAVOR_PROMPT, "contentType": "PlainText"}]),
                    "case {case:?}: the slot's own prompt is what is said, got {messages}"
                );
            }
            // A slot that has its value is not elicited again.
            Some(_) => {
                assert_ne!(
                    state.pointer("/dialogAction/slotToElicit"),
                    Some(&json!(FLAVOR)),
                    "case {case:?}: a filled slot is not elicited, got {state}"
                );
            }
        }

        // ROUND TRIP: what the turn made of the words is session state, so the
        // conversation reads back with it.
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
            flavor(stored_state).as_deref(),
            *owed,
            "case {case:?}: the session holds what the turn made of the words, got {stored}"
        );
        if owed.is_none() {
            assert_eq!(
                stored_state.pointer("/dialogAction"),
                Some(&json!({"type": "ElicitSlot", "slotToElicit": FLAVOR})),
                "case {case:?}: the session is still eliciting the slot, got {stored}"
            );
        }
    }
}
