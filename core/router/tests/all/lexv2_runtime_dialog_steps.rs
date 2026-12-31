// SPDX-License-Identifier: CC0-1.0

//! The STEPS one Lex V2 conversation turn takes, across the three services that own them: the
//! Lex Models V2 control plane holds the bot whose steps they are, Lambda runs the code hook a
//! step invokes, and the Lex Runtime V2 data plane takes the turn.
//!
//! The rules under test, each one level above the case that reported it:
//!
//! 1. A slot authored with `multipleValuesSetting.allowMultipleValues` "may return more than
//!    one value in a response", so the values heard for it are held as a `List` whose `values`
//!    carry them — whatever their number, one included — while a slot of the same intent
//!    authored without it stays the one value it may hold, carried in `value` under the shape
//!    `Scalar` (`smithy_query(query="shape",shape="Shape")` on the runtime's model: Scalar |
//!    List | Composite; every member of `Slot` is optional, and the shape NAMES which member a
//!    reader's value is in — "when the `shape` value is `List`, it indicates that the `values`
//!    field contains a list of slot values. When the value is `Scalar`, it indicates that the
//!    `value` field contains a single value" — so a slot holding a list names `List`, and a slot
//!    holding the single value in `value`, each entry of such a list included, names `Scalar`).
//! 2. How many values a slot holds is the bot author's decision and not a function's: a slot a
//!    code hook returns shaped as a `List` for a slot that can hold only one value is kept as
//!    that one value.
//! 3. An intent that authors an `intentConfirmationSetting` is CONFIRMED before it is
//!    fulfilled: once every required slot has a value the turn ends on `ConfirmIntent` with
//!    that setting's prompt, an answer of yes records `Confirmed` and the dialog goes on to be
//!    fulfilled, an answer of no records `Denied` and plays the declination response, and an
//!    answer that is neither asks the question again while its `maxRetries` allows another ask
//!    (`smithy_query(query="shape",shape="ConfirmationState")`: Confirmed | Denied | None).
//! 4. The intent's `postFulfillmentStatusSpecification` plays for the OUTCOME the fulfilment
//!    reached, while the hook that specification is a setting OF is in use: the success
//!    response for a run that left the intent fulfilled or ready to fulfil, the failure
//!    response for one that left it failed, and the success response again where the intent
//!    enables no function at all, since nothing could have thrown, timed out or reported a
//!    failed intent. A hook marked not active — `active` "determines whether the fulfillment
//!    code hook is used. When active is false, the code hook doesn't run" — is switched off
//!    altogether: it runs nothing and sends none of its post-fulfillment response, so such a
//!    turn says nothing. A function that answered with messages of its own has already said
//!    what the turn says.
//! 5. A dialog code hook that answers `Delegate` — "the next action is determined by Amazon
//!    Lex V2" (`DialogAction$type`) — hands the next step back, so the dialog engine decides it
//!    again over the state the function left and carries the turn on into the fulfilment pass;
//!    and the event's `proposedNextState` carries Lex's own plan only while there IS a step
//!    left to propose.
//! 6. Every turn of a session is taken the same way: a later utterance re-resolves the matched
//!    intent and invokes the code hooks it enables, reading the session's stored attributes
//!    when the request carries no dialog state of its own.
//! 7. A dialog code hook that names a step of its OWN — any dialog action but `Delegate`, the
//!    one that asks Amazon Lex V2 to decide — takes the dialog over: the invocation that
//!    follows it carries no `proposedNextState`, because Amazon Lex V2 handed the turn back
//!    rather than planning a step, and a `Delegate` reply on that invocation does not send the
//!    dialog back to the intent's `slotPriorities` order but on to the stage that follows the
//!    elicitation — its fulfilment, with the slots the hook never elicited left `null` ("if a
//!    slot has not been filled, the value is null", `Intent$slots`). A dialog Amazon Lex V2 is
//!    conducting is proposed each next slot of that order in turn.
//! 8. The intent's `dialogCodeHook` "determines whether Amazon Lex V2 invokes a Lambda function
//!    during each turn of a conversation", so a turn of an intent that configures no step of
//!    its own invokes it ONCE, at the point of the dialog that turn stands at, whatever the
//!    utterance did — and the fulfilment code hook
//!    once more where the turn leaves the intent ready to be fulfilled.
//!
//! Only these three services together can show any of it: the steps are the control plane's
//! records, the function's run is Lambda's, and the turn is the runtime's.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lexruntimev2_awsdeepsenseruntimeserviceapi2_0 as runtime;
use smithy_server_runtime::MultiServiceRouter;

use crate::lex_signing_name_routing::{dispatch, ROLE_ARN};
use crate::lexv2_runtime_wire::lex_ok_json as lex_ok;

/// The working copy every locale is authored in (`CreateIntent`'s `botVersion` label is
/// `@pattern(^DRAFT$)`).
const DRAFT: &str = "DRAFT";

/// The locale every bot here is built in.
const LOCALE: &str = "en_US";

/// The version of the request-response an alias asks its function to be invoked with
/// (`LambdaCodeHook$codeHookInterfaceVersion`, len 1..5).
const CODE_HOOK_INTERFACE_VERSION: &str = "1.0";

/// A slot type Amazon Lex supplies, so a fixture needs none of its own: what the user says for
/// a slot of this type stands as the value it heard.
const BUILT_IN_SLOT_TYPE: &str = "AMAZON.AlphaNumeric";

/// The whole emulator over ONE engine, as `core/router/src/lib.rs` assembles it for the binary:
/// both Lex V2 planes, Lambda, and the IAM and CloudFormation the shared function-deploying
/// helper drives.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The suite signs nothing: the `Authorization` header carries only the credential scope,
    // which is where a service reads the caller's access key id and Region from.
    router.set_request_authentication(false);
    router
}

/// One intent to author in a fixture locale: the `CreateIntent` body, and the `CreateSlot`
/// bodies of the slots it elicits, in the order its `slotPriorities` elicits them.
struct Authored {
    intent: Value,
    slots: Vec<Value>,
}

impl Authored {
    /// An intent with no slots.
    fn plain(intent: Value) -> Self {
        Self {
            intent,
            slots: Vec::new(),
        }
    }
}

/// The bot one test talks to: one built `en_US` locale, published as a version, addressed
/// through an alias whose locale settings name the function the turns invoke.
struct Fixture {
    bot_id: String,
    alias_id: String,
}

impl Fixture {
    /// Author `intents` in a new bot's `en_US` locale, build it, publish it and address it
    /// through an alias naming `lambda_arn` — the whole sequence a client drives.
    async fn create(
        router: &MultiServiceRouter,
        bot_name: &str,
        lambda_arn: Option<&str>,
        intents: Vec<Authored>,
    ) -> Self {
        let created = lex_ok(
            router,
            "CreateBot",
            "PUT",
            "/bots",
            &json!({
                "botName": bot_name,
                "roleArn": ROLE_ARN,
                "dataPrivacy": {"childDirected": false},
                "idleSessionTTLInSeconds": 300,
            }),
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
            &json!({"localeId": LOCALE, "nluIntentConfidenceThreshold": 0.4}),
            202,
        )
        .await;

        let intents_uri = format!("{locales}/{LOCALE}/intents");
        for authored in intents {
            author_intent(router, &intents_uri, authored).await;
        }

        crate::lexv2_runtime_wire::built_locale(router, &locales, LOCALE).await;

        let published = lex_ok(
            router,
            "CreateBotVersion",
            "PUT",
            &format!("/bots/{bot_id}/botversions"),
            &json!({"botVersionLocaleSpecification": {LOCALE: {"sourceBotVersion": DRAFT}}}),
            202,
        )
        .await;
        let bot_version = published["botVersion"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("setup CreateBotVersion must assign a version, got {published}")
            })
            .to_string();

        // "Determines whether the locale is enabled for the bot"
        // (`BotAliasLocaleSettings$enabled`), and the `codeHookSpecification` "specifies the
        // Lambda function that should be used in the locale" — which is where the function a
        // turn invokes comes from.
        let mut settings = json!({"enabled": true});
        if let Some(lambda_arn) = lambda_arn {
            settings["codeHookSpecification"] = json!({
                "lambdaCodeHook": {
                    "lambdaARN": lambda_arn,
                    "codeHookInterfaceVersion": CODE_HOOK_INTERFACE_VERSION,
                },
            });
        }
        let alias = lex_ok(
            router,
            "CreateBotAlias",
            "PUT",
            &format!("/bots/{bot_id}/botaliases"),
            &json!({
                "botAliasName": "live",
                "botVersion": bot_version,
                "botAliasLocaleSettings": {LOCALE: settings},
            }),
            202,
        )
        .await;
        let alias_id = alias["botAliasId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateBotAlias must mint a botAliasId, got {alias}"))
            .to_string();

        Self { bot_id, alias_id }
    }

    /// The session URI one turn is addressed by.
    fn session_path(&self, session_id: &str) -> String {
        format!(
            "/bots/{}/botAliases/{}/botLocales/{LOCALE}/sessions/{session_id}",
            self.bot_id, self.alias_id
        )
    }

    /// Take one turn of `text` on the session `session_id`, with the dialog state `state` where
    /// a case carries one.
    async fn say(
        &self,
        router: &MultiServiceRouter,
        case: &str,
        session_id: &str,
        text: &str,
        state: Option<Value>,
    ) -> Value {
        let mut body = json!({"text": text});
        if let Some(state) = state {
            body["sessionState"] = state;
        }
        let answer = dispatch(
            router,
            "POST",
            &format!("{}/text", self.session_path(session_id)),
            &body.to_string(),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the turn {text:?} must be served, got {} {:?}: {}",
            answer.status, answer.error_code, answer.raw_body
        );
        answer.body
    }
}

/// Author one intent and the slots it elicits, then order those slots with the `UpdateIntent`
/// a build requires: "every slot of the intent appears in `slotPriorities`".
///
/// An intent that already exists in the locale — the fallback intent Amazon Lex adds to every
/// locale as it creates it — is UPDATED rather than created, so a fixture may author settings
/// on it the way a client does.
async fn author_intent(router: &MultiServiceRouter, intents_uri: &str, authored: Authored) {
    let name = authored.intent["intentName"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let existing = lex_ok(
        router,
        &format!("ListIntents for {name}"),
        "POST",
        intents_uri,
        &json!({}),
        200,
    )
    .await;
    let declared = existing["intentSummaries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|summary| summary["intentName"].as_str() == Some(name.as_str()))
        .and_then(|summary| summary["intentId"].as_str().map(str::to_string));

    let intent_id = match declared {
        Some(intent_id) => intent_id,
        None => {
            let created = lex_ok(
                router,
                &format!("CreateIntent {name}"),
                "PUT",
                intents_uri,
                &authored.intent,
                200,
            )
            .await;
            created["intentId"]
                .as_str()
                .unwrap_or_else(|| panic!("setup CreateIntent must mint an intentId, {created}"))
                .to_string()
        }
    };

    let mut priorities: Vec<Value> = Vec::new();
    for (position, slot) in authored.slots.iter().enumerate() {
        let created = lex_ok(
            router,
            &format!("CreateSlot in {name}"),
            "PUT",
            &format!("{intents_uri}/{intent_id}/slots"),
            slot,
            200,
        )
        .await;
        let slot_id = created["slotId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateSlot must mint a slotId, got {created}"))
            .to_string();
        priorities.push(json!({"priority": position + 1, "slotId": slot_id}));
    }

    // `UpdateIntent` REPLACES the intent, so everything authored above is sent again with the
    // priorities beside it.
    let mut update = authored.intent.clone();
    if !priorities.is_empty() {
        update["slotPriorities"] = Value::Array(priorities);
    }
    lex_ok(
        router,
        &format!("UpdateIntent {name}"),
        "PUT",
        &format!("{intents_uri}/{intent_id}"),
        &update,
        200,
    )
    .await;
}

/// One authored message, as a prompt or a response spells it.
fn message(text: &str) -> Value {
    json!({"messageGroups": [{"message": {"plainTextMessage": {"value": text}}}]})
}

/// One authored prompt: the question, and how many times it may be asked again.
fn prompt(text: &str, max_retries: u32) -> Value {
    let mut prompt = message(text);
    prompt["maxRetries"] = json!(max_retries);
    prompt
}

/// The `PlainText` contents of a turn's messages, in the order it sent them — the empty list
/// for a turn that sent none, which this service answers by leaving the member out.
fn said(turn: &Value) -> Vec<String> {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|message| message["content"].as_str().map(str::to_string))
        .collect()
}

/// The slot `name` of the intent a turn reports, or `Value::Null` for one it reports as the
/// documented `null`.
fn slot(turn: &Value, name: &str) -> Value {
    turn["sessionState"]["intent"]["slots"][name].clone()
}

/// The handler of the function the first test's bot invokes: it reports the SHAPE of every slot
/// it was handed, and hands one single-valued slot back as a list of values.
fn shape_reporting_handler(single_valued: &str, reply_value: &str) -> String {
    format!(
        r#"
import json


def handler(event, context):
    intent = event["sessionState"]["intent"]
    slots = intent.get("slots") or {{}}
    seen = {{}}
    for name, slot in slots.items():
        if slot is None:
            seen[name] = None
            continue
        seen[name] = {{
            "shape": slot.get("shape"),
            "value": (slot.get("value") or {{}}).get("interpretedValue"),
            "values": [
                (entry.get("value") or {{}}).get("interpretedValue")
                for entry in (slot.get("values") or [])
            ],
            # The shape of each entry of a list, which a hook branching on it reads the same
            # way it reads the slot's own.
            "valueShapes": [entry.get("shape") for entry in (slot.get("values") or [])],
        }}
    # A LIST-shaped answer for a slot the bot authored as single-valued: how many values a
    # slot holds is the bot's decision, so Amazon Lex V2 keeps the one value of it.
    returned = dict(slots)
    returned["{single_valued}"] = {{
        "shape": "List",
        "value": {{"interpretedValue": "{reply_value}"}},
        "values": [{{"shape": "Scalar", "value": {{"interpretedValue": "{reply_value}"}}}}],
    }}
    return {{
        "sessionState": {{
            "dialogAction": {{"type": "Close"}},
            "intent": {{
                "name": intent["name"],
                "state": "Fulfilled",
                "slots": returned,
            }},
        }},
        "messages": [{{"contentType": "PlainText", "content": json.dumps(seen, sort_keys=True)}}],
    }}
"#
    )
}

/// RULE 1 and 2: the values heard for a multi-valued slot are held as a `List` carrying them,
/// whatever their number, while a single-valued slot of the same intent holds the one value it
/// may hold in `value` — reported as that value alone, and named `Scalar` in the event the code
/// hook is handed; and a `List` a function returns for a single-valued slot is kept as that one
/// value.
#[tokio::test]
async fn a_multi_valued_slot_is_held_as_a_list_of_the_values_heard_for_it() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-shape-hook",
        &shape_reporting_handler("Base", "rowboat"),
    )
    .await;
    let fixture = Fixture::create(
        &router,
        "ShapeBot",
        Some(&function),
        vec![Authored {
            intent: json!({
                "intentName": "OrderFlatbread",
                "sampleUtterances": [
                    {"utterance": "I want a {Base} flatbread with {Toppings}"},
                    {"utterance": "a flatbread please"},
                ],
                "fulfillmentCodeHook": {"enabled": true},
            }),
            slots: vec![
                json!({
                    "slotName": "Base",
                    "slotTypeId": BUILT_IN_SLOT_TYPE,
                    "valueElicitationSetting": {
                        "slotConstraint": "Required",
                        "promptSpecification": prompt("Which base?", 2),
                    },
                }),
                json!({
                    "slotName": "Toppings",
                    "slotTypeId": BUILT_IN_SLOT_TYPE,
                    // "Indicates whether a slot can return multiple values": the one setting
                    // that makes this slot's arity differ from its sibling's.
                    "multipleValuesSetting": {"allowMultipleValues": true},
                    "valueElicitationSetting": {
                        "slotConstraint": "Required",
                        "promptSpecification": prompt("Which toppings?", 2),
                    },
                }),
            ],
        }],
    )
    .await;

    // The rows differ along the NUMBER of values the multi-valued slot is given, the way the
    // utterance lists them (joined by the conjunction, separated by a comma, or alone) and the
    // step they arrive at — the words of one utterance that named the intent, or the answer to
    // the slot's own prompt. None of it may change the SHAPE the slot is held under.
    let rows: [(&str, Vec<&str>, Vec<&str>); 3] = [
        (
            "two values joined by the conjunction, in the utterance that named the intent",
            vec!["I want a thin flatbread with olive and mushroom"],
            vec!["olive", "mushroom"],
        ),
        (
            "three values, two of them separated by a comma, answering the slot's prompt",
            vec!["a flatbread please", "thick", "basil, onion and olive"],
            vec!["basil", "onion", "olive"],
        ),
        (
            "one value alone, which is still a list of values",
            vec!["I want a thin flatbread with basil"],
            vec!["basil"],
        ),
    ];

    for (index, (case, utterances, expected)) in rows.iter().enumerate() {
        let session = format!("shapes-{index}");
        let mut turn = Value::Null;
        for utterance in utterances {
            turn = fixture.say(&router, case, &session, utterance, None).await;
        }

        // What the EVENT handed the function, which is what the function reported back: the
        // multi-valued slot as a list of the values heard for it, each one a scalar value of
        // its own, and its sibling as the one value it may hold, under the shape that names the
        // member each value is in.
        let reported = said(&turn);
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the function's one report, got {reported:?}"
        );
        let seen: Value = serde_json::from_str(&reported[0]).unwrap_or_else(|error| {
            panic!("case {case:?}: the hook's report must be JSON ({error}): {reported:?}")
        });
        assert_eq!(
            seen["Toppings"]["shape"].as_str(),
            Some("List"),
            "case {case:?}: the multi-valued slot reaches the hook as a List, got {seen}"
        );
        let heard: Vec<&str> = seen["Toppings"]["values"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(
            heard, *expected,
            "case {case:?}: expected the values heard for the slot, got {seen}"
        );
        let entry_shapes: Vec<Value> = seen["Toppings"]["valueShapes"]
            .as_array()
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        assert_eq!(
            entry_shapes,
            vec![json!("Scalar"); expected.len()],
            "case {case:?}: each entry of the list holds its one value in `value`, so it reaches \
             the hook naming that member's shape, got {seen}"
        );
        assert_eq!(
            (
                seen["Base"]["shape"].clone(),
                seen["Base"]["values"].clone(),
                seen["Base"]["value"].is_string(),
            ),
            (json!("Scalar"), json!([]), true),
            "case {case:?}: the single-valued slot of the same intent reaches the hook as the one \
             value it holds, carried in `value` under the shape Scalar and with no list of \
             values, got {seen}"
        );

        // And what the TURN reports for the same two slots, read back through the session the
        // turn left behind: the hook answered the single-valued slot with a List, and what the
        // bot authored for it is one value, so one value — carried in `value` alone, with no
        // shape sending a reader elsewhere and no `values` list — is what it holds.
        let read = dispatch(&router, "GET", &fixture.session_path(&session), "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the session must read back, got {} {:?}: {}",
            read.status, read.error_code, read.raw_body
        );
        for (door, state) in [("the turn", &turn), ("GetSession", &read.body)] {
            let base = slot(state, "Base");
            assert_eq!(
                (
                    base["value"]["interpretedValue"].as_str(),
                    base["shape"].clone(),
                    base["values"].clone(),
                ),
                (Some("rowboat"), Value::Null, Value::Null),
                "case {case:?} at {door}: a List reply for a single-valued slot keeps the one \
                 value, reported as that value alone, got {base}"
            );
            let toppings = slot(state, "Toppings");
            let held: Vec<&str> = toppings["values"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|entry| entry["value"]["interpretedValue"].as_str())
                .collect();
            assert_eq!(
                (toppings["shape"].as_str(), held),
                (Some("List"), expected.clone()),
                "case {case:?} at {door}: the multi-valued slot holds its values as a list, \
                 got {toppings}"
            );
        }
    }

    // The values one slot accumulates are BOUNDED: the words of a turn are the
    // caller's, so a conversation cannot grow a slot without limit. An utterance naming
    // more values than the slot may hold leaves it holding the ones heard first.
    let over = runtime::state::nlu::MAX_SLOT_VALUES + 10;
    let listed = (1..=over)
        .map(|value| format!("t{value}"))
        .collect::<Vec<String>>()
        .join(", ");
    let case = "an utterance naming more values than one slot may hold";
    let session = "shapes-bounded";
    fixture
        .say(&router, case, session, "a flatbread please", None)
        .await;
    fixture.say(&router, case, session, "thin", None).await;
    let turn = fixture.say(&router, case, session, &listed, None).await;
    let held = slot(&turn, "Toppings")["values"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        held,
        runtime::state::nlu::MAX_SLOT_VALUES,
        "case {case:?}: expected the slot to hold the {} values it may and no more, got {turn}",
        runtime::state::nlu::MAX_SLOT_VALUES
    );
}

/// The intent whose confirmation the second test drives, and what that setting authors.
const CONFIRMED_INTENT: &str = "BookDesk";
/// See [`CONFIRMED_INTENT`].
const CONFIRMATION_PROMPT: &str = "Shall I book the desk?";
/// See [`CONFIRMED_INTENT`].
const DECLINATION_RESPONSE: &str = "No desk booked.";
/// See [`CONFIRMED_INTENT`].
const CLOSING_RESPONSE: &str = "Your desk is booked.";

/// RULE 3: an intent that authors an `intentConfirmationSetting` is confirmed before it is
/// fulfilled — the turn asks, an answer of yes confirms it and fulfils the dialog, an answer of
/// no declines it and plays the declination response, and an answer that is neither asks again.
#[tokio::test]
async fn an_intent_with_a_confirmation_setting_asks_before_it_is_fulfilled() {
    let router = build_router();
    let fixture = Fixture::create(
        &router,
        "ConfirmBot",
        None,
        vec![Authored::plain(json!({
            "intentName": CONFIRMED_INTENT,
            "sampleUtterances": [{"utterance": "book me a desk"}],
            "intentConfirmationSetting": {
                "promptSpecification": prompt(CONFIRMATION_PROMPT, 1),
                "declinationResponse": message(DECLINATION_RESPONSE),
            },
            "intentClosingSetting": {"closingResponse": message(CLOSING_RESPONSE)},
        }))],
    )
    .await;

    // The rows span the answers the question takes: the words of yes and of no, in more than
    // one form each, and words that are neither — which is what the retry is for.
    let rows: [(&str, &str, &str, &str, Vec<&str>); 6] = [
        (
            "a plain yes",
            "yes",
            "Close",
            "Fulfilled",
            vec![CLOSING_RESPONSE],
        ),
        (
            "another word for yes",
            "sure",
            "Close",
            "Fulfilled",
            vec![CLOSING_RESPONSE],
        ),
        (
            "a plain no",
            "no",
            "Close",
            "Failed",
            vec![DECLINATION_RESPONSE],
        ),
        (
            "another word for no",
            "nope",
            "Close",
            "Failed",
            vec![DECLINATION_RESPONSE],
        ),
        (
            "an answer that is neither, which asks the question again",
            "the weather in Reykjavik",
            "ConfirmIntent",
            "InProgress",
            vec![CONFIRMATION_PROMPT],
        ),
        (
            "an answer of yes inside a sentence",
            "yes please",
            "Close",
            "Fulfilled",
            vec![CLOSING_RESPONSE],
        ),
    ];

    for (index, (case, answer, step, intent_state, owed)) in rows.iter().enumerate() {
        let session = format!("confirm-{index}");
        // The intent declares no slot, so the opening turn has nothing left to elicit and the
        // confirmation is the step it reaches.
        let opening = fixture
            .say(&router, case, &session, "book me a desk", None)
            .await;
        assert_eq!(
            (
                opening["sessionState"]["dialogAction"]["type"].as_str(),
                opening["sessionState"]["intent"]["state"].as_str(),
                opening["sessionState"]["intent"]["confirmationState"].as_str(),
                said(&opening),
            ),
            (
                Some("ConfirmIntent"),
                Some("InProgress"),
                Some("None"),
                vec![CONFIRMATION_PROMPT.to_string()],
            ),
            "case {case:?}: the opening turn must ask the intent's own question, got {opening}"
        );

        let answered = fixture.say(&router, case, &session, answer, None).await;
        let expected_confirmation = match *intent_state {
            "Fulfilled" => "Confirmed",
            "Failed" => "Denied",
            _ => "None",
        };
        assert_eq!(
            (
                answered["sessionState"]["dialogAction"]["type"].as_str(),
                answered["sessionState"]["intent"]["state"].as_str(),
                answered["sessionState"]["intent"]["confirmationState"].as_str(),
                said(&answered),
            ),
            (
                Some(*step),
                Some(*intent_state),
                Some(expected_confirmation),
                owed.iter().map(|text| (*text).to_string()).collect(),
            ),
            "case {case:?}: the answer {answer:?} must reach {step}/{intent_state}, got \
             {answered}"
        );

        // ROUND TRIP: what the turn reports is what the session holds.
        let read = dispatch(&router, "GET", &fixture.session_path(&session), "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the session must read back, got {} {:?}: {}",
            read.status, read.error_code, read.raw_body
        );
        assert_eq!(
            (
                read.body["sessionState"]["intent"]["state"].as_str(),
                read.body["sessionState"]["intent"]["confirmationState"].as_str(),
            ),
            (Some(*intent_state), Some(expected_confirmation)),
            "case {case:?}: the stored dialog must be the one the turn reported, got {}",
            read.body
        );
    }

    // The retries the question allows are BOUNDED by its own `maxRetries`, which is one here:
    // a second unreadable answer has used up the asks, so the dialog fails rather than asking
    // a third time.
    let session = "confirm-retries";
    fixture
        .say(&router, "the asks a question may make", session, "book me a desk", None)
        .await;
    let retried = fixture
        .say(&router, "the asks a question may make", session, "mushrooms", None)
        .await;
    assert_eq!(
        retried["sessionState"]["dialogAction"]["type"].as_str(),
        Some("ConfirmIntent"),
        "the first retry is one the prompt's maxRetries allows, got {retried}"
    );
    let spent = fixture
        .say(&router, "the asks a question may make", session, "mushrooms", None)
        .await;
    assert_eq!(
        (
            spent["sessionState"]["dialogAction"]["type"].as_str(),
            spent["sessionState"]["intent"]["state"].as_str(),
        ),
        (Some("Close"), Some("Failed")),
        "a question that has been asked all its maxRetries allow ends the dialog, got {spent}"
    );
}

/// The intents the third test drives, each differing only in what its fulfilment does.
const FUNCTION_INTENT: &str = "WaterPlants";
/// See [`FUNCTION_INTENT`].
const DISABLED_INTENT: &str = "TellJoke";
/// The intent whose hook IS enabled and is marked not active — configured, switched off.
/// See [`FUNCTION_INTENT`].
const STAGED_INTENT: &str = "DustShelves";
/// See [`FUNCTION_INTENT`].
const FAILING_INTENT: &str = "LookUpBalance";
/// The success response each of the three intents authors, and the failure response.
const SUCCESS_RESPONSE: &str = "That went through.";
/// See [`SUCCESS_RESPONSE`].
const FAILURE_RESPONSE: &str = "That did not go through.";

/// The handler the third test's bot invokes: it closes the intent it was handed in the state
/// that intent's name asks for, and says something of its own for only one of them.
fn fulfilment_handler() -> String {
    format!(
        r#"
import json


def handler(event, context):
    name = event["sessionState"]["intent"]["name"]
    state = "Failed" if name == "{FAILING_INTENT}" else "Fulfilled"
    answer = {{
        "sessionState": {{
            "dialogAction": {{"type": "Close"}},
            "intent": {{"name": name, "state": state}},
        }},
    }}
    if name == "{FUNCTION_INTENT}":
        answer["messages"] = [
            {{"contentType": "PlainText", "content": "function fulfilled " + name}}
        ]
    return answer
"#
    )
}

/// RULE 4: the intent's `postFulfillmentStatusSpecification` plays for the outcome the
/// fulfilment the turn reached came to, while the hook it is a setting of is in use — the
/// success response where the run of its fulfilment function succeeded, the failure response
/// where it failed, nothing where the function has already said what the turn says, and the
/// SUCCESS response where the intent enables no function at all, since a fulfilment nothing
/// ran is a successful one. A hook marked not ACTIVE is switched off rather than unenabled:
/// its function stays unreached and none of its post-fulfillment response is sent, so the turn
/// answers no message.
#[tokio::test]
async fn the_fulfilment_response_plays_for_the_outcome_the_turn_reached() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-fulfilment-hook",
        &fulfilment_handler(),
    )
    .await;
    // The same `postFulfillmentStatusSpecification` on every intent, so what differs between
    // the rows is only the outcome the fulfilment reached.
    let post_fulfillment = json!({
        "successResponse": message(SUCCESS_RESPONSE),
        "failureResponse": message(FAILURE_RESPONSE),
    });
    let intents = vec![
        Authored::plain(json!({
            "intentName": FUNCTION_INTENT,
            "sampleUtterances": [{"utterance": "water the plants"}],
            "fulfillmentCodeHook": {
                "enabled": true,
                "postFulfillmentStatusSpecification": post_fulfillment,
            },
        })),
        Authored::plain(json!({
            "intentName": FAILING_INTENT,
            "sampleUtterances": [{"utterance": "look up my balance"}],
            "fulfillmentCodeHook": {
                "enabled": true,
                "postFulfillmentStatusSpecification": post_fulfillment,
            },
        })),
        Authored::plain(json!({
            "intentName": DISABLED_INTENT,
            "sampleUtterances": [{"utterance": "tell me a joke"}],
            // "Indicates whether a Lambda function should be invoked to fulfill a specific
            // intent": an intent that enables none invokes no function, so nothing could have
            // thrown, timed out or failed the intent — the fulfilment came to the successful
            // end the branch below is authored for.
            "fulfillmentCodeHook": {
                "enabled": false,
                "postFulfillmentStatusSpecification": post_fulfillment,
            },
        })),
        Authored::plain(json!({
            "intentName": STAGED_INTENT,
            "sampleUtterances": [{"utterance": "dust the shelves"}],
            // "Determines whether the fulfillment code hook is used. When active is false, the
            // code hook doesn't run": the hook is configured and switched off, so the function
            // stays unreached AND the specification hung off that hook sends nothing.
            "fulfillmentCodeHook": {
                "enabled": true,
                "active": false,
                "postFulfillmentStatusSpecification": post_fulfillment,
            },
        })),
    ];
    let fixture = Fixture::create(&router, "FulfilBot", Some(&function), intents).await;

    // (case, utterance, the intent it matches, the state its fulfilment left it in, what the
    //  turn says)
    let rows: [(&str, &str, &str, &str, Vec<String>); 4] = [
        (
            "a function that said something of its own",
            "water the plants",
            FUNCTION_INTENT,
            "Fulfilled",
            vec![format!("function fulfilled {FUNCTION_INTENT}")],
        ),
        (
            "a function that failed the intent and said nothing",
            "look up my balance",
            FAILING_INTENT,
            "Failed",
            vec![FAILURE_RESPONSE.to_string()],
        ),
        (
            // No function ran, so the fulfilment did not throw, time out or fail: the branch
            // the specification authors for a successful fulfilment is the one that plays,
            // and the intent is left for the caller to fulfil.
            "an intent that enables no fulfilment hook",
            "tell me a joke",
            DISABLED_INTENT,
            "ReadyForFulfillment",
            vec![SUCCESS_RESPONSE.to_string()],
        ),
        (
            // The hook is in the intent and switched off: no function ran (a run would have
            // left the intent `Fulfilled`), and the specification of a hook that is not in use
            // sends nothing — the turn answers no message at all.
            "an intent whose fulfilment hook is enabled and not active",
            "dust the shelves",
            STAGED_INTENT,
            "ReadyForFulfillment",
            Vec::new(),
        ),
    ];

    for (index, (case, utterance, intent, intent_state, owed)) in rows.iter().enumerate() {
        let turn = fixture
            .say(&router, case, &format!("fulfil-{index}"), utterance, None)
            .await;
        assert_eq!(
            (
                turn["sessionState"]["intent"]["name"].as_str(),
                turn["sessionState"]["intent"]["state"].as_str(),
                said(&turn),
            ),
            (Some(*intent), Some(*intent_state), owed.clone()),
            "case {case:?}: expected {intent}/{intent_state} saying {owed:?}, got {turn}"
        );
    }
}

/// The handler the fourth test's bot invokes: it hands every step back to Amazon Lex V2 and
/// logs what it was asked, so the trail of its invocations is the turn's own record.
fn delegating_handler() -> String {
    r#"
import json


def handler(event, context):
    state = event["sessionState"]
    attributes = dict(state.get("sessionAttributes") or {})
    trail = json.loads(attributes.get("trail", "[]"))
    proposal = event.get("proposedNextState")
    step = ""
    if proposal is not None:
        action = proposal.get("dialogAction") or {}
        step = "{}:{}".format(action.get("type", ""), action.get("slotToElicit") or "")
    trail.append("{}|{}".format(event["invocationSource"], step))
    attributes["trail"] = json.dumps(trail)
    return {
        "sessionState": {
            "dialogAction": {"type": "Delegate"},
            "intent": state["intent"],
            "sessionAttributes": attributes,
        },
    }
"#
    .to_string()
}

/// RULE 5: a dialog hook that delegates hands the next step back, so the engine decides it
/// again and carries a filled, delegated dialog into the fulfilment pass — and the proposal the
/// event carries is Lex's own plan, present only while there is a step left to propose.
#[tokio::test]
async fn a_delegating_dialog_hook_is_shown_a_proposal_only_while_there_is_one() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-delegate-hook",
        &delegating_handler(),
    )
    .await;
    let fixture = Fixture::create(
        &router,
        "DelegateBot",
        Some(&function),
        vec![Authored {
            intent: json!({
                "intentName": "SetSpeed",
                "sampleUtterances": [{"utterance": "set the speed"}],
                "dialogCodeHook": {"enabled": true},
                "fulfillmentCodeHook": {"enabled": true},
            }),
            slots: vec![json!({
                "slotName": "Speed",
                "slotTypeId": BUILT_IN_SLOT_TYPE,
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": prompt("How fast?", 2),
                },
            })],
        }],
    )
    .await;

    let session = "delegated";
    let opening = fixture
        .say(&router, "the opening turn", session, "set the speed", None)
        .await;
    assert_eq!(
        (
            opening["sessionState"]["dialogAction"]["type"].as_str(),
            opening["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
        ),
        (Some("ElicitSlot"), Some("Speed")),
        "the delegated opening turn must take the step the engine proposed, got {opening}"
    );
    let trail = |turn: &Value| -> Vec<String> {
        let raw = turn["sessionState"]["sessionAttributes"]["trail"]
            .as_str()
            .unwrap_or_else(|| panic!("the hook must record its trail, got {turn}"))
            .to_string();
        serde_json::from_str(&raw).unwrap_or_else(|error| {
            panic!("the trail must be the JSON list the hook wrote ({error}): {raw}")
        })
    };
    assert_eq!(
        trail(&opening),
        vec!["DialogCodeHook|ElicitSlot:Speed".to_string()],
        "the dialog pass of a turn with a step left is shown that step, got {opening}"
    );

    // The answer fills the slot, so the engine has nothing left to propose — and the dialog
    // the function delegated goes on into its fulfilment pass inside the same turn. The answer
    // is taken at ONE point of the question it was given for — the capture, the answer having
    // been captured — and this bot configures a step for none of them, so that pass is the
    // intent's own unlabelled dialog pass.
    let answered = fixture
        .say(&router, "the turn that fills the slot", session, "fast", None)
        .await;
    assert_eq!(
        trail(&answered),
        vec![
            "DialogCodeHook|ElicitSlot:Speed".to_string(),
            "DialogCodeHook|".to_string(),
            "FulfillmentCodeHook|".to_string(),
        ],
        "a filled, delegated dialog is carried into the fulfilment pass, with no proposal \
         where the engine has none, got {answered}"
    );
    assert_eq!(
        (
            answered["sessionState"]["dialogAction"]["type"].as_str(),
            answered["sessionState"]["intent"]["state"].as_str(),
            slot(&answered, "Speed")["value"]["interpretedValue"].as_str(),
        ),
        (Some("Close"), Some("ReadyForFulfillment"), Some("fast")),
        "the delegated turn ends on the step the engine decided over the filled slot, got \
         {answered}"
    );
}

/// The ticket the fifth test's session carries, and the handler that reads it back.
const TICKET: &str = "T-4711";

/// See [`TICKET`].
fn ticket_handler() -> String {
    r#"
import json


def handler(event, context):
    state = event["sessionState"]
    attributes = state.get("sessionAttributes") or {}
    intent = state["intent"]
    report = "{}|{}|{}".format(
        event["invocationSource"], intent["name"], attributes.get("ticket", "")
    )
    return {
        "sessionState": {
            "dialogAction": {"type": "Close"},
            "intent": {"name": intent["name"], "state": "Fulfilled"},
        },
        "messages": [{"contentType": "PlainText", "content": report}],
    }
"#
    .to_string()
}

/// RULE 6: every turn of a session is taken the same way — a later utterance re-resolves the
/// matched intent and invokes the code hooks it enables, reading the attributes the session
/// holds when the request carries no dialog state of its own.
#[tokio::test]
async fn a_later_turn_of_a_session_invokes_the_matched_intents_hooks_again() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-ticket-hook",
        &ticket_handler(),
    )
    .await;
    // The fallback intent Amazon Lex adds to every locale, with its fulfilment handed to the
    // function: an utterance the locale matches nothing of is the intent Amazon Lex invokes
    // "when it can't determine another intent to invoke", so every turn below reaches it.
    let fixture = Fixture::create(
        &router,
        "TicketBot",
        Some(&function),
        vec![
            Authored::plain(json!({
                "intentName": "FallbackIntent",
                "parentIntentSignature": "AMAZON.FallbackIntent",
                "fulfillmentCodeHook": {"enabled": true},
            })),
            // "A locale must have at least one custom intent with a valid utterance" for the
            // control plane to build it: this is that intent, and nothing the turns below say
            // matches its utterance.
            Authored::plain(json!({
                "intentName": "SayHello",
                "sampleUtterances": [{"utterance": "hello there"}],
            })),
        ],
    )
    .await;

    let session = "ticketed";
    let expected = format!("FulfillmentCodeHook|FallbackIntent|{TICKET}");
    let first = fixture
        .say(
            &router,
            "the first turn of the session, which carries the ticket",
            session,
            "something nothing matches",
            Some(json!({"sessionAttributes": {"ticket": TICKET}})),
        )
        .await;
    assert_eq!(
        said(&first),
        vec![expected.clone()],
        "the first turn must be fulfilled by the hook, got {first}"
    );

    // The second turn carries NO dialog state at all: the attributes the hook reads are the
    // session's own, and the intent it is invoked for is re-resolved for this turn.
    let second = fixture
        .say(
            &router,
            "a later turn of the same session, carrying no dialog state",
            session,
            "something else nothing matches",
            None,
        )
        .await;
    assert_eq!(
        said(&second),
        vec![expected],
        "a later turn of the session must invoke the matched intent's hook again, got {second}"
    );
}

/// The intent whose dialog the hook STEERS: it elicits the lower-priority slot itself, out of
/// the order the intent's `slotPriorities` elicits them.
const STEERED_INTENT: &str = "SteeredShip";
/// See [`STEERED_INTENT`].
const STEERED_UTTERANCE: &str = "ship a parcel";

/// The TWIN intent of the same bot, whose hook never names a step of its own: Amazon Lex V2
/// conducts its dialog throughout, which is the other half of the rule.
const PLAIN_INTENT: &str = "MailCrate";
/// See [`PLAIN_INTENT`].
const PLAIN_UTTERANCE: &str = "mail a crate";

/// The slot both intents elicit FIRST (`slotPriorities` priority 1) — the one the steering hook
/// skips and never elicits.
const FIRST_SLOT: &str = "Speed";
/// The slot both intents elicit SECOND, which the steering hook elicits itself.
const SECOND_SLOT: &str = "Wrap";

/// The handler of the steering test's bot.
///
/// Every pass records what it was handed — which pass it is, the slots the dialog has filled,
/// and the step Amazon Lex V2 proposed to take next (or `-` where it proposed none) — so the
/// trail IS the sequence of invocations the conversation made. On the intent it steers it
/// elicits [`SECOND_SLOT`] itself while that slot has no value, and otherwise it hands the next
/// step back; the fulfilment pass completes the intent.
fn steering_handler() -> String {
    format!(
        r#"
import json


def handler(event, context):
    state = event["sessionState"]
    intent = state["intent"]
    slots = intent.get("slots") or {{}}
    filled = sorted(name for name, value in slots.items() if value)
    proposal = event.get("proposedNextState")
    step = "-"
    if proposal is not None:
        action = proposal.get("dialogAction") or {{}}
        step = "{{}}:{{}}".format(action.get("type", ""), action.get("slotToElicit") or "")
    attributes = dict(state.get("sessionAttributes") or {{}})
    trail = json.loads(attributes.get("trail", "[]"))
    trail.append(
        "{{}}|{{}}|{{}}".format(event["invocationSource"], ",".join(filled), step)
    )
    attributes["trail"] = json.dumps(trail)
    reply = {{"intent": {{"name": intent["name"]}}, "sessionAttributes": attributes}}
    if event["invocationSource"] == "FulfillmentCodeHook":
        reply["dialogAction"] = {{"type": "Close"}}
        reply["intent"] = {{"name": intent["name"], "state": "Fulfilled"}}
    elif intent["name"] == "{STEERED_INTENT}" and "{SECOND_SLOT}" not in filled:
        reply["dialogAction"] = {{"type": "ElicitSlot", "slotToElicit": "{SECOND_SLOT}"}}
    else:
        reply["dialogAction"] = {{"type": "Delegate"}}
    return {{"sessionState": reply}}
"#
    )
}

/// One intent of the steering test's bot: two `Required` slots, elicited in the order the
/// `slotPriorities` an authored intent is built with gives them, with both its dialog and its
/// fulfilment handed to the function.
fn two_slot_intent(name: &str, utterance: &str) -> Authored {
    Authored {
        intent: json!({
            "intentName": name,
            "sampleUtterances": [{"utterance": utterance}],
            "dialogCodeHook": {"enabled": true},
            "fulfillmentCodeHook": {"enabled": true},
        }),
        slots: vec![
            json!({
                "slotName": FIRST_SLOT,
                "slotTypeId": BUILT_IN_SLOT_TYPE,
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": prompt("How fast?", 2),
                },
            }),
            json!({
                "slotName": SECOND_SLOT,
                "slotTypeId": BUILT_IN_SLOT_TYPE,
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": prompt("Wrapped how?", 2),
                },
            }),
        ],
    }
}

/// The trail of invocations the handler recorded for a session, read off the attributes a turn
/// reports.
fn trail(case: &str, turn: &Value) -> Vec<String> {
    let raw = turn["sessionState"]["sessionAttributes"]["trail"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the hook must record its trail, got {turn}"))
        .to_string();
    serde_json::from_str(&raw).unwrap_or_else(|error| {
        panic!("case {case:?}: the trail must be the JSON list the hook wrote ({error}): {raw}")
    })
}

/// RULE 7: a dialog code hook that names a step of its own takes the dialog over, so the
/// invocation that follows it is handed NO proposed next state — Amazon Lex V2 has no step of
/// its own in mind, having handed the turn back — and a `Delegate` reply on that invocation does
/// not send the dialog back to the intent's `slotPriorities` order: it goes on to the
/// fulfilment, invoking the fulfilment code hook with the slots the hook did elicit and leaving
/// the ones it skipped `null`. Its TWIN, the intent of the same bot whose hook never names a
/// step, shows the other half: a dialog Amazon Lex V2 conducts is proposed each next slot of
/// that order in turn.
#[tokio::test]
async fn a_hook_that_elicits_a_slot_itself_is_handed_the_dialog_back() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-steering-hook",
        &steering_handler(),
    )
    .await;
    let fixture = Fixture::create(
        &router,
        "SteeredBot",
        Some(&function),
        vec![
            two_slot_intent(STEERED_INTENT, STEERED_UTTERANCE),
            two_slot_intent(PLAIN_INTENT, PLAIN_UTTERANCE),
        ],
    )
    .await;

    // The STEERED session. Its opening turn is proposed the first slot of the intent's own
    // order, and the hook elicits the second slot instead.
    let session = "steered";
    let case = "the opening turn, whose hook elicits the second slot itself";
    let opened = fixture
        .say(&router, case, session, STEERED_UTTERANCE, None)
        .await;
    assert_eq!(
        (
            opened["sessionState"]["dialogAction"]["type"].as_str(),
            opened["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
            trail(case, &opened),
        ),
        (
            Some("ElicitSlot"),
            Some(SECOND_SLOT),
            vec![format!("DialogCodeHook||ElicitSlot:{FIRST_SLOT}")],
        ),
        "case {case:?}: the hook's own step must be taken, over a proposal of the intent's \
         first slot, got {opened}"
    );

    // The answer fills the slot the HOOK elicited. Amazon Lex V2 proposes nothing — the dialog
    // is the function's — and the `Delegate` that follows carries the intent to its fulfilment
    // rather than back to the slot the hook skipped.
    let case = "the hand-back turn, which fills the hook's slot";
    let handed_back = fixture
        .say(&router, case, session, "envelope", None)
        .await;
    assert_eq!(
        trail(case, &handed_back),
        vec![
            format!("DialogCodeHook||ElicitSlot:{FIRST_SLOT}"),
            format!("DialogCodeHook|{SECOND_SLOT}|-"),
            format!("FulfillmentCodeHook|{SECOND_SLOT}|-"),
        ],
        "case {case:?}: the invocation after a step the hook chose must carry no proposal, and \
         the delegated dialog must reach the fulfilment pass, got {handed_back}"
    );
    assert_eq!(
        (
            handed_back["sessionState"]["dialogAction"]["type"].as_str(),
            handed_back["sessionState"]["intent"]["state"].as_str(),
            slot(&handed_back, SECOND_SLOT)["value"]["interpretedValue"].as_str(),
            slot(&handed_back, FIRST_SLOT),
        ),
        (
            Some("Close"),
            Some("Fulfilled"),
            Some("envelope"),
            Value::Null,
        ),
        "case {case:?}: the intent must be fulfilled with the hook's slot filled and the one \
         it skipped left null, got {handed_back}"
    );

    // ROUND TRIP: what the fulfilled dialog left is the session's, so a read reports it.
    let read = dispatch(&router, "GET", &fixture.session_path(session), "").await;
    assert_eq!(
        (
            read.status,
            read.body["sessionState"]["intent"]["state"].as_str(),
            read.body["sessionState"]["intent"]["slots"][SECOND_SLOT]["value"]
                ["interpretedValue"]
                .as_str(),
            read.body["sessionState"]["intent"]["slots"][FIRST_SLOT].clone(),
        ),
        (200, Some("Fulfilled"), Some("envelope"), Value::Null),
        "case {case:?}: the session must read back as the hook-steered dialog left it, got {} \
         {:?}: {}",
        read.status,
        read.error_code,
        read.raw_body
    );

    // The TWIN session, on the intent whose hook names no step of its own: every invocation is
    // proposed the next slot of the intent's own order, until there is none left to propose.
    let twin = "plain";
    let case = "the twin's opening turn, which Lex conducts";
    let first = fixture
        .say(&router, case, twin, PLAIN_UTTERANCE, None)
        .await;
    assert_eq!(
        (
            first["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
            trail(case, &first),
        ),
        (
            Some(FIRST_SLOT),
            vec![format!("DialogCodeHook||ElicitSlot:{FIRST_SLOT}")],
        ),
        "case {case:?}: a dialog Lex conducts elicits the first slot of its own order, got \
         {first}"
    );

    let case = "the twin's second turn, proposed the next slot of the order";
    let second = fixture.say(&router, case, twin, "express", None).await;
    assert_eq!(
        (
            second["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
            trail(case, &second),
        ),
        (
            Some(SECOND_SLOT),
            vec![
                format!("DialogCodeHook||ElicitSlot:{FIRST_SLOT}"),
                // The answer was CAPTURED, so the turn stands at the capture point of the
                // question it was given for and at that one alone; this intent configures a
                // step for none of them, so the pass is its own unlabelled one, shown the next
                // slot the engine proposes.
                format!("DialogCodeHook|{FIRST_SLOT}|ElicitSlot:{SECOND_SLOT}"),
            ],
        ),
        "case {case:?}: the invocation that follows a slot LEX elicited must carry its next \
         proposal, got {second}"
    );

    let case = "the twin's last turn, which fills the order's last slot";
    let last = fixture.say(&router, case, twin, "bubble", None).await;
    assert_eq!(
        trail(case, &last),
        vec![
            format!("DialogCodeHook||ElicitSlot:{FIRST_SLOT}"),
            format!("DialogCodeHook|{FIRST_SLOT}|ElicitSlot:{SECOND_SLOT}"),
            format!("DialogCodeHook|{FIRST_SLOT},{SECOND_SLOT}|-"),
            format!("FulfillmentCodeHook|{FIRST_SLOT},{SECOND_SLOT}|-"),
        ],
        "case {case:?}: with the order exhausted Lex proposes nothing and the dialog reaches \
         the fulfilment pass, got {last}"
    );
}

/// The intent the once-per-turn test drives, and the utterance that activates it.
const COUNTED_INTENT: &str = "SetCadence";

/// See [`COUNTED_INTENT`].
const COUNTED_UTTERANCE: &str = "set the cadence";

/// The slot the once-per-turn test elicits, and the question it asks for it.
const COUNTED_SLOT: &str = "Speed";

/// A value of [`BUILT_IN_SLOT_TYPE`] the slot above CAN read, and one it cannot: an answer that
/// captures nothing is what sends a turn to the question's elicitation branch instead of its
/// capture branch.
const CAPTURED_ANSWER: &str = "7";

/// See [`CAPTURED_ANSWER`].
const UNREADABLE_ANSWER: &str = "gravel";

/// RULE 8: ONE dialog invocation per turn of a bot that configures no step of its own.
/// `dialogCodeHook` "determines whether Amazon Lex V2
/// invokes a Lambda function during each turn of a conversation", so a turn hands the function
/// the turn once — whatever that utterance did with the dialog: activate the intent, miss the
/// question it answered, capture it, answer the confirmation or leave it unread — and the
/// fulfilment hook is invoked once more on the turn that leaves the intent ready to be
/// fulfilled. The function is ordinary customer code with effects of its own, so a second
/// invocation of the same turn would double them.
#[tokio::test]
async fn each_turn_invokes_the_dialog_code_hook_once() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-once-per-turn",
        &delegating_handler(),
    )
    .await;
    // One intent with a question to answer AND a confirmation to answer, so one conversation
    // reaches every point of a dialog a turn can stand at.
    let fixture = Fixture::create(
        &router,
        "OncePerTurnBot",
        Some(&function),
        vec![Authored {
            intent: json!({
                "intentName": COUNTED_INTENT,
                "sampleUtterances": [{"utterance": COUNTED_UTTERANCE}],
                "dialogCodeHook": {"enabled": true},
                "fulfillmentCodeHook": {"enabled": true},
                "intentConfirmationSetting": {
                    "promptSpecification": prompt("Is that right?", 2),
                    "declinationResponse": message("Dropped."),
                },
            }),
            slots: vec![json!({
                "slotName": COUNTED_SLOT,
                "slotTypeId": BUILT_IN_SLOT_TYPE,
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": prompt("How fast?", 2),
                },
            })],
        }],
    )
    .await;

    // The rows differ along what the LAST turn of the conversation did with the dialog, which
    // is what decides the point the dialog stands at — and none of it changes the one
    // invocation that turn makes.
    //
    // (case, the turns to take in order, the `invocationSource` of every invocation the whole
    //  conversation made)
    let rows: [(&str, Vec<&str>, Vec<&str>); 5] = [
        (
            "the turn that activates the intent",
            vec![COUNTED_UTTERANCE],
            vec!["DialogCodeHook"],
        ),
        (
            "the turn whose answer captured nothing, which asks again",
            vec![COUNTED_UTTERANCE, UNREADABLE_ANSWER],
            vec!["DialogCodeHook", "DialogCodeHook"],
        ),
        (
            "the turn whose answer filled the slot and reached the confirmation",
            vec![COUNTED_UTTERANCE, CAPTURED_ANSWER],
            vec!["DialogCodeHook", "DialogCodeHook"],
        ),
        (
            "the turn that answered the confirmation, which reaches the fulfilment",
            vec![COUNTED_UTTERANCE, CAPTURED_ANSWER, "yes"],
            vec![
                "DialogCodeHook",
                "DialogCodeHook",
                "DialogCodeHook",
                "FulfillmentCodeHook",
            ],
        ),
        (
            "the turn whose answer the confirmation could not read, which asks again",
            vec![COUNTED_UTTERANCE, CAPTURED_ANSWER, "the weather in Reykjavik"],
            vec!["DialogCodeHook", "DialogCodeHook", "DialogCodeHook"],
        ),
    ];

    for (index, (case, turns, expected)) in rows.into_iter().enumerate() {
        let session = format!("once-{index}");
        let mut last = Value::Null;
        for text in turns {
            last = fixture.say(&router, case, &session, text, None).await;
        }
        // The handler logs one entry per invocation, each led by the source it was invoked
        // with ([`delegating_handler`]).
        let logged = trail(case, &last);
        let sources: Vec<&str> = logged
            .iter()
            .map(|entry| entry.split('|').next().unwrap_or_default())
            .collect();
        assert_eq!(
            sources, expected,
            "case {case:?}: expected the invocations {expected:?}, got {sources:?} from {last}"
        );
    }
}
