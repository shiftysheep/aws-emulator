// SPDX-License-Identifier: CC0-1.0

//! The `shape` a reported slot carries: the member it NAMES a reader's value as
//! being in.
//!
//! RULE: `shape` names which member holds a slot's value — "when the `shape`
//! value is `List`, it indicates that the `values` field contains a list of slot
//! values. When the value is `Scalar`, it indicates that the `value` field
//! contains a single value" (`Slot$shape`, whose target enum is
//! `smithy_query(query="shape",shape="Shape")`: Scalar | List | Composite) — so
//! every filled slot names the shape of the member its value is in: `List` beside
//! the `values` of a slot holding a list of values, and `Scalar` beside the
//! `value` of a slot holding one, each entry of a list being a slot holding one
//! value of its own and so a `Scalar` too. A slot nothing has filled holds no
//! value at all and is the documented `null` of `Intent$slots`.
//!
//! The rows span what the rule generalises over: the ARITY the bot authored for
//! the slot (one slot of the intent single-valued, its sibling multi-valued),
//! the step the value arrived at (the words of the utterance that named the
//! intent, or the answer to the slot's own prompt), how the value was written
//! (the slot type's own sample value, or a synonym of it), and HOW MANY values
//! the multi-valued slot was given (one, two, three). The shape is asserted on
//! both halves of what a turn leaves behind — the turn's own session state and
//! the state `GetSession` reports — because a slot's shape is session state and
//! not a per-turn decoration.
//!
//! The bot is AUTHORED through the Lex Models V2 control plane mounted beside
//! the runtime, so the arity under test is the one a bot author wrote.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::Emulator;
use crate::recognize_text_nlu::{build, control, id, say, Bot, LOCALE, ROLE_ARN, THRESHOLD};

/// The intent the conversations are about, and its two slots: one the bot
/// authored as single-valued and one it authored as multi-valued.
const INTENT: &str = "OrderFlatbread";
/// See [`INTENT`].
const SIZE: &str = "Size";
/// See [`INTENT`].
const TOPPINGS: &str = "Toppings";

/// The sample utterances authored on [`INTENT`]: one naming both slots in the
/// positions their values are said in, and one naming neither.
const UTTERANCES: [&str; 2] = [
    "I want a {Size} flatbread with {Toppings}",
    "a flatbread please",
];

/// The prompts authored on the two slots, which is what the dialog asks with
/// while a slot has no value.
const SIZE_PROMPT: &str = "Which size?";
/// See [`SIZE_PROMPT`].
const TOPPINGS_PROMPT: &str = "Which toppings?";

/// `TopResolution` of the modelled `SlotValueResolutionStrategy` enum
/// (`smithy_query(query="shape",shape="SlotValueResolutionStrategy")` on the
/// control plane's model: OriginalValue | TopResolution | Concatenation), under
/// which a synonym resolves to the sample value it is a synonym of — so a row
/// may fill a slot by a word that is not the value it ends up holding.
const TOP_RESOLUTION: &str = "TopResolution";

/// The members of the modelled `Shape` enum this service marks a slot with: the
/// slots holding their values in `values` rather than in `value`, and the slots
/// holding the single value in `value`.
const LIST: &str = "List";
/// See [`LIST`].
const SCALAR: &str = "Scalar";

/// One slot type of the fixture: its name and its declared values, each with the
/// synonyms that resolve to it.
fn slot_type(name: &str, values: &[(&str, &str)]) -> Value {
    let declared: Vec<Value> = values
        .iter()
        .map(|(value, synonym)| {
            json!({"sampleValue": {"value": value}, "synonyms": [{"value": synonym}]})
        })
        .collect();
    json!({
        "slotTypeName": name,
        "slotTypeValues": declared,
        "valueSelectionSetting": {"resolutionStrategy": TOP_RESOLUTION},
    })
}

/// One `Required` slot of the fixture intent: its name, its type, the prompt
/// authored on it and the arity the bot gives it
/// (`MultipleValuesSetting$allowMultipleValues` "indicates whether a slot can
/// return multiple values … when false, the slot returns only a single value").
fn slot(name: &str, slot_type_id: &str, prompt: &str, multiple: bool) -> Value {
    let mut body = json!({
        "slotName": name,
        "slotTypeId": slot_type_id,
        "valueElicitationSetting": {
            "slotConstraint": "Required",
            "promptSpecification": {
                "messageGroups": [{"message": {"plainTextMessage": {"value": prompt}}}],
                "maxRetries": 2,
            },
        },
    });
    if multiple {
        body["multipleValuesSetting"] = json!({"allowMultipleValues": true});
    }
    body
}

/// Author the fixture bot: one built locale whose one intent declares the
/// single-valued [`SIZE`] and the multi-valued [`TOPPINGS`], each of a slot type
/// carrying synonyms, elicited in that order.
async fn flatbread_bot(emulator: &Emulator) -> Bot {
    let created = control(
        emulator,
        "PUT",
        "/bots",
        json!({
            "botName": "SlotShapeBot",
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

    let slot_types = format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/slottypes");
    let size_type = control(
        emulator,
        "PUT",
        &slot_types,
        slot_type(SIZE, &[("large", "big"), ("small", "little")]),
        200,
        "CreateSlotType",
    )
    .await;
    let topping_type = control(
        emulator,
        "PUT",
        &slot_types,
        slot_type(
            TOPPINGS,
            &[
                ("olive", "olives"),
                ("mushroom", "mushrooms"),
                ("basil", "herbs"),
            ],
        ),
        200,
        "CreateSlotType",
    )
    .await;

    let sample_utterances: Vec<Value> = UTTERANCES
        .iter()
        .map(|utterance| json!({"utterance": utterance}))
        .collect();
    let intent = control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents"),
        json!({"intentName": INTENT, "sampleUtterances": sample_utterances.clone()}),
        200,
        "CreateIntent",
    )
    .await;
    let intent_id = id(&intent, "intentId");

    let slots =
        format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents/{intent_id}/slots");
    let size_slot = control(
        emulator,
        "PUT",
        &slots,
        slot(SIZE, &id(&size_type, "slotTypeId"), SIZE_PROMPT, false),
        200,
        "CreateSlot",
    )
    .await;
    let toppings_slot = control(
        emulator,
        "PUT",
        &slots,
        slot(
            TOPPINGS,
            &id(&topping_type, "slotTypeId"),
            TOPPINGS_PROMPT,
            true,
        ),
        200,
        "CreateSlot",
    )
    .await;

    // A build requires every slot of the intent to appear in its
    // `slotPriorities`, and that order is the order the dialog elicits them in.
    control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents/{intent_id}"),
        json!({
            "intentName": INTENT,
            "sampleUtterances": sample_utterances,
            "slotPriorities": [
                {"priority": 1, "slotId": id(&size_slot, "slotId")},
                {"priority": 2, "slotId": id(&toppings_slot, "slotId")},
            ],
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

/// One slot entry of a reported dialog state.
fn entry(state: &Value, name: &str) -> Value {
    state
        .pointer(&format!("/intent/slots/{name}"))
        .cloned()
        .unwrap_or_else(|| panic!("the intent's slot map must name {name}, got {state}"))
}

/// The members one slot entry carries.
fn members(entry: &Value) -> BTreeSet<String> {
    entry
        .as_object()
        .map(|entry| entry.keys().cloned().collect())
        .unwrap_or_default()
}

/// Assert `entry` is a slot holding ONE value: the `value` that holds it, under
/// the shape `Scalar` that names that member, and no list of values beside it.
fn assert_scalar(case: &str, where_: &str, entry: &Value, expected: &str) {
    assert_eq!(
        entry
            .pointer("/value/interpretedValue")
            .and_then(Value::as_str),
        Some(expected),
        "case {case:?} at {where_}: the value the slot holds, got {entry}"
    );
    assert_eq!(
        members(entry),
        ["shape".to_string(), "value".to_string()]
            .into_iter()
            .collect::<BTreeSet<String>>(),
        "case {case:?} at {where_}: the value is the single one in `value`, so the entry \
         carries that value and the shape naming it — no list of values, got {entry}"
    );
    assert_eq!(
        entry.pointer("/shape").and_then(Value::as_str),
        Some(SCALAR),
        "case {case:?} at {where_}: a slot holding one value is reported under the shape \
         that says the value is in `value`, got {entry}"
    );
}

/// Assert `entry` is a slot holding a LIST of values: the shape `List` that says
/// where they are, the `values` that hold them, and each of those entries a slot
/// holding its one value in its own `value` under the shape `Scalar`.
fn assert_list(case: &str, where_: &str, entry: &Value, expected: &[&str]) {
    assert_eq!(
        entry.pointer("/shape").and_then(Value::as_str),
        Some(LIST),
        "case {case:?} at {where_}: a slot holding a list of values is reported under the shape \
         that says the values are in `values`, got {entry}"
    );
    let values = entry
        .pointer("/values")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?} at {where_}: the List shape carries its values, got {entry}")
        });
    let held: Vec<&str> = values
        .iter()
        .filter_map(|held| held.pointer("/value/interpretedValue").and_then(Value::as_str))
        .collect();
    assert_eq!(
        held, expected,
        "case {case:?} at {where_}: the values the slot holds, got {entry}"
    );
    for (index, held) in values.iter().enumerate() {
        assert_eq!(
            members(held),
            ["shape".to_string(), "value".to_string()]
                .into_iter()
                .collect::<BTreeSet<String>>(),
            "case {case:?} at {where_}: entry {index} of the list holds its one value in \
             `value` and names that member's shape beside it, got {held}"
        );
        assert_eq!(
            held.pointer("/shape").and_then(Value::as_str),
            Some(SCALAR),
            "case {case:?} at {where_}: entry {index} of the list holds one value, so it is \
             reported under the shape Scalar, got {held}"
        );
    }
}

/// The state `GetSession` reports for one conversation.
async fn stored(emulator: &Emulator, bot: &Bot, session: &str, case: &str) -> Value {
    let read = emulator.send("GET", &bot.session(session), None).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: the session must read back, got {} {:?}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.json()
        .get("sessionState")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: GetSession reports the session state"))
}

/// A filled slot names the shape of the member its value is in — `Scalar` for the
/// slot the bot authored single-valued, `List` for its multi-valued sibling and
/// `Scalar` for each entry of that list — whatever filled it, and in the state
/// read back.
#[tokio::test]
async fn a_filled_slot_names_the_shape_of_the_member_its_value_is_in() {
    let emulator = Emulator::new();
    let bot = flatbread_bot(&emulator).await;

    // (case, the utterances to say in order, the one value the single-valued
    //  slot must then hold, the values the multi-valued one must hold)
    let rows: [(&str, &[&str], &str, &[&str]); 4] = [
        (
            "both slots filled by the one utterance that named the intent",
            &["I want a large flatbread with olive and mushroom"],
            "large",
            &["olive", "mushroom"],
        ),
        (
            "a synonym for the single-valued slot, and one value for the list",
            &["I want a big flatbread with basil"],
            "large",
            &["basil"],
        ),
        (
            "each slot answered at its own prompt, three values for the list",
            &["a flatbread please", "small", "basil, olive and mushroom"],
            "small",
            &["basil", "olive", "mushroom"],
        ),
        (
            "a synonym answering the slot's own prompt, and a synonym in the list",
            &["a flatbread please", "little", "olives"],
            "small",
            &["olive"],
        ),
    ];

    for (index, (case, utterances, size, toppings)) in rows.iter().enumerate() {
        let session = format!("shaped-{index}");
        let mut turn = Value::Null;
        for utterance in *utterances {
            turn = say(&emulator, &bot, &session, utterance).await;
        }
        let answered = turn
            .get("sessionState")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: a turn reports its session state"));
        let read_back = stored(&emulator, &bot, &session, case).await;

        for (where_, state) in [("the turn", &answered), ("GetSession", &read_back)] {
            assert_scalar(case, where_, &entry(state, SIZE), size);
            assert_list(case, where_, &entry(state, TOPPINGS), toppings);
        }
    }
}

/// A slot nothing has filled holds no value for a shape to describe: it is the
/// documented `null`, at either arity, while the dialog is still asking for it.
#[tokio::test]
async fn a_slot_nothing_has_filled_carries_no_shape() {
    let emulator = Emulator::new();
    let bot = flatbread_bot(&emulator).await;

    // (case, the utterances to say in order, the slots that must then be null)
    let rows: [(&str, &[&str], &[&str]); 2] = [
        (
            "an opening turn that filled neither slot",
            &["a flatbread please"],
            &[SIZE, TOPPINGS],
        ),
        (
            "the answer that filled the single-valued slot, the list still open",
            &["a flatbread please", "large"],
            &[TOPPINGS],
        ),
    ];

    for (index, (case, utterances, unfilled)) in rows.iter().enumerate() {
        let session = format!("unshaped-{index}");
        let mut turn = Value::Null;
        for utterance in *utterances {
            turn = say(&emulator, &bot, &session, utterance).await;
        }
        let answered = turn
            .get("sessionState")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: a turn reports its session state"));
        let read_back = stored(&emulator, &bot, &session, case).await;

        for (where_, state) in [("the turn", &answered), ("GetSession", &read_back)] {
            for name in *unfilled {
                let reported = entry(state, name);
                assert!(
                    reported.is_null(),
                    "case {case:?} at {where_}: nothing has filled {name}, so it is the \
                     documented null rather than a slot naming a shape, got {reported}"
                );
            }
        }
    }
}
