// SPDX-License-Identifier: CC0-1.0

//! What a built-in `AMAZON.Time` slot hands a code hook, across the three services
//! that own the halves of one turn: the Lex Models V2 control plane holds the bot
//! whose intent declares the slot and the alias that names a function, Lambda holds
//! and runs that function, and the Lex Runtime V2 data plane interprets the answer,
//! takes the passes the bot enabled and applies the reply.
//!
//! RULE: a slot of a built-in type that NORMALIZES its values holds the reading
//! that type makes of what was said — `Value$interpretedValue` is "the value that
//! Amazon Lex V2 determines for the slot", which it determines where the words
//! settle on ONE of the candidate readings in `Value$resolvedValues` ("a list of
//! values that Amazon Lex V2 determines are possible resolutions for the user
//! input. The first value matches the interpretedValue") and determines for none
//! of several, with the words themselves in `originalValue` — and for
//! `AMAZON.Time` an answer naming a RANGE of the day rather than one time in it is
//! normalized to the code the type publishes for that range. An answer the type
//! can read FILLS the slot, so a dialog with nothing left to elicit goes on to its
//! fulfilment pass and the function the addressed alias names is invoked with the
//! slot value object the turn determined; an answer the type cannot read fills
//! nothing, so the slot is still being elicited and no fulfilment pass is reached
//! at all.
//!
//! Only these three services together can show it: the reading and the dialog step
//! are the runtime's, the function's run is Lambda's, and the slot's type and the
//! alias that names the function belong to records the control plane holds. The
//! reading itself is pinned as a unit in the runtime crate
//! (`services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0`,
//! the `state::built_in_slot_types` tests and the `built_in_time_ranges` suite).
//!
//! The same reading reaches the DIALOG pass, which is the pass a hook branches on to
//! decide whether it still has to disambiguate: a hook asking whether the slot it was
//! handed carries a determined value is asking whether the words settled on one, so an
//! answer the type reads several ways reaches it with the candidates alone.
//!
//! The rows span what the rule generalises over: which range was named (each of the
//! four the type publishes, so the suite is not about one of them), how it was said
//! (the range word alone, with the words a user carries around it, and in another
//! case), a clock reading that names one time rather than a range — which still
//! reaches the same fulfilment — an hour whose clock face reads two ways, which fills
//! the slot with the candidates and no value determined from them, and words that are
//! no value of the type at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lex_signing_name_routing::{dispatch, ROLE_ARN};
use crate::lexv2_runtime_wire::lex_ok;

/// The working copy the locale is authored in (`CreateIntent`'s `botVersion` label
/// is `@pattern(^DRAFT$)`).
const DRAFT: &str = "DRAFT";

/// The locale the bot is built in, and the one the alias carries settings for.
const LOCALE: &str = "en_US";

/// The intent every conversation here is about, and the utterance that opens it.
const INTENT: &str = "BookDelivery";
/// See [`INTENT`].
const UTTERANCE: &str = "book a delivery";

/// The one `Required` slot of [`INTENT`], of the built-in type Amazon Lex supplies
/// for a time.
const SLOT: &str = "deliveryTime";
/// See [`SLOT`].
const SLOT_TYPE: &str = "AMAZON.Time";
/// The prompt authored on the slot.
const PROMPT: &str = "When should it arrive?";

/// The version of the request-response the alias asks the function to be invoked
/// with (`LambdaCodeHook$codeHookInterfaceVersion`, len 1..5).
const CODE_HOOK_INTERFACE_VERSION: &str = "1.0";

/// The `invocationSource` of the pass taken once the dialog is complete, which is
/// the pass the intent's `fulfillmentCodeHook` enables.
const FULFILMENT_SOURCE: &str = "FulfillmentCodeHook";

/// The `invocationSource` of the pass taken while the dialog is still being
/// conducted, which is the pass the intent's `dialogCodeHook` enables.
const DIALOG_SOURCE: &str = "DialogCodeHook";

/// The session attribute the function writes the pass it was invoked for into.
const SOURCE_ATTRIBUTE: &str = "source";
/// The session attribute the function writes the slot object it was handed into.
const SLOT_ATTRIBUTE: &str = "slot";

/// The function the alias names.
///
/// It answers FROM THE EVENT: the pass it was invoked for and the slot object the
/// turn determined, each echoed into a session attribute, so what a row asserts is
/// what the function itself was handed. It concludes the intent, which is what a
/// fulfilment hook does ("the next action is to close the conversation with the
/// user", `DialogActionType`).
const HANDLER_SOURCE: &str = r#"
import json


def handler(event, context):
    intent = event["sessionState"]["intent"]
    slots = intent.get("slots") or {}
    return {
        "sessionState": {
            "dialogAction": {"type": "Close"},
            "intent": {"name": intent["name"], "state": "Fulfilled"},
            "sessionAttributes": {
                "source": event["invocationSource"],
                "slot": json.dumps(slots.get("deliveryTime"), sort_keys=True),
            },
        },
    }
"#;

/// The function the alias names where BOTH passes are enabled.
///
/// It answers FROM THE EVENT, recording the slot object it was handed under the pass it
/// was invoked for, so a row reads what each pass itself was given; the record is kept
/// in the session attributes, which every reply carries forward. The dialog pass hands
/// the dialog back to the engine ("the next action is determined by Amazon Lex V2",
/// `DialogActionType`) and the fulfilment pass concludes the intent.
const BOTH_PASSES_HANDLER_SOURCE: &str = r#"
import json


def handler(event, context):
    state = event["sessionState"]
    intent = state["intent"]
    slots = intent.get("slots") or {}
    source = event["invocationSource"]
    attributes = dict(state.get("sessionAttributes") or {})
    attributes[source] = json.dumps(slots.get("deliveryTime"), sort_keys=True)
    if source == "FulfillmentCodeHook":
        action = {"type": "Close"}
        returned = {"name": intent["name"], "state": "Fulfilled"}
    else:
        action = {"type": "Delegate"}
        returned = {"name": intent["name"]}
    return {
        "sessionState": {
            "dialogAction": action,
            "intent": returned,
            "sessionAttributes": attributes,
        },
    }
"#;

/// One row: what was said for the slot, and the reading the type makes of it — the
/// interpreted value (`None` where the words are ambiguous) and the resolutions — or
/// `None` for words that are no value of the type.
///
/// A reading the type determined SEVERAL candidates for carries NO interpreted value:
/// `Value$resolvedValues` is "a list of values that Amazon Lex V2 determines are possible
/// resolutions for the user input. The first value matches the `interpretedValue`", and
/// `Value$interpretedValue` is "the value that Amazon Lex V2 determines for the slot" —
/// which it determined for none of several candidates. That is the reading the runtime
/// crate makes (`state::built_in_slot_types`, whose `built_in_time_words` and
/// `built_in_slot_values` suites are the table for it), which this suite defers to for what
/// a reading IS; what it adds is that such a value fills the slot and so reaches the
/// fulfilment hook.
struct Row {
    case: &'static str,
    said: &'static str,
    due: Option<(Option<&'static str>, &'static [&'static str])>,
}

/// The whole emulator over ONE engine, as `core/router/src/lib.rs` assembles it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The suite signs nothing: the `Authorization` header carries only the
    // credential scope, which is where a service reads the Region from.
    router.set_request_authentication(false);
    router
}

/// A bot whose `en_US` locale declares [`INTENT`] with one required [`SLOT_TYPE`]
/// slot and its fulfilment handed to a function, built and published, with an alias
/// naming `lambda_arn` for the locale.
struct Fixture {
    bot_id: String,
    bot_alias_id: String,
}

impl Fixture {
    /// `dialog_hook` enables the intent's `dialogCodeHook` beside its fulfilment one:
    /// "invokes the Lambda function for every turn of the conversation"
    /// (`DialogCodeHookSettings$enabled`), the setting that decides whether a turn takes
    /// a dialog pass at all.
    async fn create(router: &MultiServiceRouter, lambda_arn: &str, dialog_hook: bool) -> Self {
        let created = lex_ok(
            router,
            "CreateBot",
            "PUT",
            "/bots",
            &json!({
                "botName": "TimeSlotFulfilmentBot",
                "roleArn": ROLE_ARN,
                "dataPrivacy": {"childDirected": false},
                "idleSessionTTLInSeconds": 300,
            })
            .to_string(),
            202,
        )
        .await;
        let bot_id = created["botId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateBot must mint a botId, got {created}"))
            .to_string();

        let locales = format!("/bots/{bot_id}/botversions/{DRAFT}/botlocales");
        lex_ok(
            router,
            "CreateBotLocale",
            "PUT",
            &locales,
            &json!({"localeId": LOCALE, "nluIntentConfidenceThreshold": 0.4}).to_string(),
            202,
        )
        .await;

        // The intent hands its FULFILMENT to a function: "indicates whether a
        // Lambda function should be invoked to fulfill a specific intent"
        // (`FulfillmentCodeHookSettings$enabled`). Unless `dialog_hook` asks for the
        // dialog pass too, its dialog is the engine's own and the only pass a turn
        // takes is the fulfilment one.
        let intents = format!("{locales}/{LOCALE}/intents");
        let authored = json!({
            "intentName": INTENT,
            "sampleUtterances": [{"utterance": UTTERANCE}],
            "fulfillmentCodeHook": {"enabled": true},
            "dialogCodeHook": {"enabled": dialog_hook},
        });
        let intent = lex_ok(
            router,
            "CreateIntent",
            "PUT",
            &intents,
            &authored.to_string(),
            200,
        )
        .await;
        let intent_id = intent["intentId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateIntent must mint an intentId, got {intent}"))
            .to_string();

        let slot = lex_ok(
            router,
            "CreateSlot",
            "PUT",
            &format!("{intents}/{intent_id}/slots"),
            &json!({
                "slotName": SLOT,
                "slotTypeId": SLOT_TYPE,
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": {
                        "messageGroups": [
                            {"message": {"plainTextMessage": {"value": PROMPT}}},
                        ],
                        "maxRetries": 2,
                    },
                },
            })
            .to_string(),
            200,
        )
        .await;
        let slot_id = slot["slotId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateSlot must mint a slotId, got {slot}"))
            .to_string();

        let mut updated = authored.clone();
        updated["slotPriorities"] = json!([{"priority": 1, "slotId": slot_id}]);
        lex_ok(
            router,
            "UpdateIntent",
            "PUT",
            &format!("{intents}/{intent_id}"),
            &updated.to_string(),
            200,
        )
        .await;

        crate::lexv2_runtime_wire::built_locale(router, &locales, LOCALE).await;

        let published = lex_ok(
            router,
            "CreateBotVersion",
            "PUT",
            &format!("/bots/{bot_id}/botversions"),
            &json!({
                "botVersionLocaleSpecification": {LOCALE: {"sourceBotVersion": DRAFT}},
            })
            .to_string(),
            202,
        )
        .await;
        let bot_version = published["botVersion"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("setup CreateBotVersion must assign a version, got {published}")
            })
            .to_string();

        let alias = lex_ok(
            router,
            "CreateBotAlias",
            "PUT",
            &format!("/bots/{bot_id}/botaliases"),
            &json!({
                "botAliasName": "live",
                "botVersion": bot_version,
                "botAliasLocaleSettings": {
                    LOCALE: {
                        "enabled": true,
                        "codeHookSpecification": {
                            "lambdaCodeHook": {
                                "lambdaARN": lambda_arn,
                                "codeHookInterfaceVersion": CODE_HOOK_INTERFACE_VERSION,
                            },
                        },
                    },
                },
            })
            .to_string(),
            202,
        )
        .await;
        let bot_alias_id = alias["botAliasId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateBotAlias must mint a botAliasId, got {alias}"))
            .to_string();

        Self {
            bot_id,
            bot_alias_id,
        }
    }

    /// The session URI one turn is addressed by.
    fn session_path(&self, session_id: &str) -> String {
        format!(
            "/bots/{}/botAliases/{}/botLocales/{LOCALE}/sessions/{session_id}",
            self.bot_id, self.bot_alias_id
        )
    }
}

/// One turn of the conversation `session_id`, which must be served.
async fn turn(
    router: &MultiServiceRouter,
    fixture: &Fixture,
    session_id: &str,
    case: &str,
    text: &str,
) -> Value {
    let answer = dispatch(
        router,
        "POST",
        &format!("{}/text", fixture.session_path(session_id)),
        &json!({"text": text}).to_string(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the turn must be served, got {} {:?}: {}",
        answer.status, answer.error_code, answer.raw_body
    );
    answer.body
}

/// RULE: an answer the slot's built-in type can read fills the slot with the
/// reading that type makes of it, so the dialog reaches its fulfilment pass and the
/// function is handed that slot value object; an answer the type cannot read fills
/// nothing and reaches no fulfilment pass.
#[tokio::test]
async fn a_time_answer_the_type_can_read_reaches_the_fulfilment_hook_with_its_reading() {
    // The range codes are the ones the `AMAZON.Time` built-in slot type reference
    // publishes: MO (morning), AF (afternoon), EV (evening), NI (night).
    let rows: [Row; 8] = [
        Row {
            case: "the morning range as the one word for it",
            said: "morning",
            due: Some((Some("MO"), &["MO"])),
        },
        Row {
            case: "the morning range as a user says it",
            said: "in the morning",
            due: Some((Some("MO"), &["MO"])),
        },
        Row {
            case: "the afternoon range",
            said: "this afternoon",
            due: Some((Some("AF"), &["AF"])),
        },
        Row {
            case: "the evening range",
            said: "in the evening",
            due: Some((Some("EV"), &["EV"])),
        },
        Row {
            case: "the night range, written in another case",
            said: "At Night",
            due: Some((Some("NI"), &["NI"])),
        },
        Row {
            // A reading that names ONE time rather than a span: the slot holds the
            // clock reading, and the same fulfilment follows.
            case: "a clock reading with its meridiem",
            said: "3:30 pm",
            due: Some((Some("15:30"), &["15:30"])),
        },
        Row {
            // Two readings of one clock face: both are candidates and the type
            // determined neither, so the slot is filled with the candidates alone and
            // the fulfilment pass follows all the same.
            case: "an hour the clock face reads two ways",
            said: "7",
            due: Some((None, &["07:00", "19:00"])),
        },
        Row {
            // No range the type publishes, and nothing on the clock either.
            case: "words that name no time",
            said: "gravel",
            due: None,
        },
    ];

    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-time-slot-fulfilment",
        HANDLER_SOURCE,
    )
    .await;
    let fixture = Fixture::create(&router, &function, false).await;

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let session = format!("time-slot-{index}");

        // The opening turn matches the intent and has a slot left to elicit, so no
        // fulfilment pass is reached yet.
        let opened = turn(&router, &fixture, &session, case, UTTERANCE).await;
        assert_eq!(
            (
                opened["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
                opened["sessionState"]["intent"]["state"].as_str(),
            ),
            (Some(SLOT), Some("InProgress")),
            "case {case:?}: the opening turn must elicit the slot with the intent still \
             in progress, got {opened}"
        );

        let answered = turn(&router, &fixture, &session, case, row.said).await;
        let attributes = &answered["sessionState"]["sessionAttributes"];

        let Some((interpreted, resolved)) = row.due else {
            assert_eq!(
                (
                    answered["sessionState"]["intent"]["state"].as_str(),
                    answered["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
                    answered["sessionState"]["intent"]["slots"][SLOT].clone(),
                ),
                (Some("InProgress"), Some(SLOT), Value::Null),
                "case {case:?}: {:?} is no value of {SLOT_TYPE}, so the slot stays unfilled \
                 and the dialog goes on asking, got {answered}",
                row.said
            );
            assert!(
                attributes
                    .as_object()
                    .is_none_or(serde_json::Map::is_empty),
                "case {case:?}: a dialog still eliciting a slot reaches no fulfilment pass, \
                 so the function must not have run and left nothing on the session, got \
                 {answered}"
            );
            continue;
        };

        // The slot was filled, so the dialog had nothing left to elicit and took its
        // fulfilment pass: the function ran, and what it returned is the turn's.
        assert_eq!(
            (
                attributes[SOURCE_ATTRIBUTE].as_str(),
                answered["sessionState"]["intent"]["state"].as_str(),
                answered["sessionState"]["dialogAction"]["type"].as_str(),
            ),
            (Some(FULFILMENT_SOURCE), Some("Fulfilled"), Some("Close")),
            "case {case:?}: {:?} fills the slot, so the fulfilment hook must run and the \
             intent must reach the state it returned, got {answered}",
            row.said
        );

        // What the FUNCTION was handed: the slot value object the turn determined.
        let echoed = attributes[SLOT_ATTRIBUTE].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: the function must echo the slot it was handed, got {answered}")
        });
        let echoed: Value = serde_json::from_str(echoed).unwrap_or_else(|error| {
            panic!("case {case:?}: the echoed slot must be the JSON the hook wrote ({error}): {echoed}")
        });
        let handed = &echoed["value"];
        // The value the type DETERMINED, where the words settle on one, beside the
        // candidates it determined it from.
        assert_eq!(
            (
                handed["interpretedValue"].as_str(),
                handed["originalValue"].as_str(),
                handed["resolvedValues"].clone(),
            ),
            (interpreted, Some(row.said), json!(resolved)),
            "case {case:?}: the hook must be handed the reading {interpreted:?} beside \
             the words the user said, with the resolutions {resolved:?} interpreted value \
             first, got {echoed}"
        );

        // ROUND TRIP: the value is the conversation's, so the turn and a read of
        // the session report the same one. The event NAMES the member it is in
        // (`"shape": "Scalar"`, which is the form a function reads) while the API
        // reports that `value` alone, so the value is what the two forms share.
        assert_eq!(
            answered["sessionState"]["intent"]["slots"][SLOT],
            json!({ "value": handed.clone() }),
            "case {case:?}: the turn must report the value the hook was handed, got {answered}"
        );
        let read = dispatch(&router, "GET", &fixture.session_path(&session), "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the session must read back, got {} {:?}: {}",
            read.status, read.error_code, read.raw_body
        );
        assert_eq!(
            read.body["sessionState"]["intent"]["slots"][SLOT],
            json!({ "value": handed.clone() }),
            "case {case:?}: GetSession must report the value the turn stored, got {}",
            read.body
        );
    }
}

/// The slot object one pass of `attributes` recorded, as the JSON the function wrote.
fn recorded(case: &str, attributes: &Value, source: &str, turn: &Value) -> Value {
    let written = attributes[source].as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: the {source} pass must have recorded the slot it was handed, \
             got {turn}"
        )
    });
    serde_json::from_str(written).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the recorded slot must be the JSON the hook wrote ({error}): \
             {written}"
        )
    })
}

/// RULE: the reading the slot's built-in type made is what the DIALOG pass is handed, so
/// a value is reported to it exactly where the words settled on ONE of the candidate
/// readings — an answer the type reads several ways reaches the hook with the candidates
/// in `resolvedValues` and NO determined value, which is how a hook tells an answer it
/// must still disambiguate from one it may act on.
#[tokio::test]
async fn the_dialog_pass_is_handed_a_determined_value_only_where_the_words_name_one() {
    // The rows span what the rule generalises over: how many readings the words name
    // (several, one), how the hour was written (digits, the English word for it, with and
    // without the words for the clock face), what settles the reading (a meridiem, a
    // 24-hour reading, a word naming one time, a range word), and the case it was written
    // in. (case, what was said, the value due, the resolutions due)
    let rows: [(&str, &str, Option<&str>, &[&str]); 7] = [
        // Two readings of one clock face: the type determined neither.
        (
            "an hour in digits with the words for the clock face",
            "10 o'clock",
            None,
            &["10:00", "22:00"],
        ),
        (
            "an hour named by its own word, in another case",
            "Ten O'Clock",
            None,
            &["10:00", "22:00"],
        ),
        (
            "the clock face written without the apostrophe",
            "8 oclock",
            None,
            &["08:00", "20:00"],
        ),
        (
            "an hour named by its word alone",
            "eleven",
            None,
            &["11:00", "23:00"],
        ),
        // One reading: the words settled on it, so it is the value determined.
        (
            "an hour whose meridiem names its half of the day",
            "10 am",
            Some("10:00"),
            &["10:00"],
        ),
        ("a reading only the evening has", "22:00", Some("22:00"), &["22:00"]),
        // A span of the day, which resolves to the code the type publishes for it.
        ("a range of the day", "in the evening", Some("EV"), &["EV"]),
    ];

    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-time-slot-dialog",
        BOTH_PASSES_HANDLER_SOURCE,
    )
    .await;
    let fixture = Fixture::create(&router, &function, true).await;

    for (index, (case, said, interpreted, resolved)) in rows.iter().enumerate() {
        let case = *case;
        let session = format!("time-dialog-{index}");

        // The opening turn takes a dialog pass of its own, at which nothing has been
        // said for the slot yet: the hook is handed no value for it at all.
        let opened = turn(&router, &fixture, &session, case, UTTERANCE).await;
        let opening = opened["sessionState"]["sessionAttributes"].clone();
        assert_eq!(
            recorded(case, &opening, DIALOG_SOURCE, &opened),
            Value::Null,
            "case {case:?}: the opening pass must be handed the slot unfilled, got {opened}"
        );

        let answered = turn(&router, &fixture, &session, case, said).await;
        let attributes = answered["sessionState"]["sessionAttributes"].clone();
        let handed = recorded(case, &attributes, DIALOG_SOURCE, &answered);
        let value = &handed["value"];
        assert_eq!(
            (
                value["interpretedValue"].as_str(),
                value["originalValue"].as_str(),
                value["resolvedValues"].clone(),
            ),
            (*interpreted, Some(*said), json!(resolved)),
            "case {case:?}: the dialog pass must be handed {interpreted:?} as the value \
             determined for the slot, beside the words the user said and the resolutions \
             {resolved:?}, got {handed}"
        );
        // The INVARIANT the rule is: a value is reported to the hook exactly where the
        // words name one resolution, so a hook branching on its absence takes the
        // disambiguation branch for every ambiguous answer and for no settled one.
        assert_eq!(
            value.get("interpretedValue").is_some(),
            resolved.len() == 1,
            "case {case:?}: a value is determined exactly where the words name one \
             resolution, got {handed}"
        );

        // The passes of one turn are handed ONE value, and it is the conversation's: the
        // fulfilment pass that follows the delegated dialog pass saw the same slot, and
        // so does the turn's own session state.
        assert_eq!(
            recorded(case, &attributes, FULFILMENT_SOURCE, &answered),
            handed,
            "case {case:?}: both passes of the turn must be handed the one value the \
             slot holds, got {answered}"
        );
        assert_eq!(
            answered["sessionState"]["intent"]["slots"][SLOT],
            json!({ "value": value.clone() }),
            "case {case:?}: the turn must report the value the hook was handed, which it \
             carries in `value` alone where the event names that member beside it, got \
             {answered}"
        );
    }
}
