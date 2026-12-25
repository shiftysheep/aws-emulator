// SPDX-License-Identifier: CC0-1.0

//! What a Lex V2 dialog step's own code-hook configuration decides, across the three services
//! that own the halves of one turn: the Lex Models V2 control plane holds the labelled steps and
//! the responses authored on them, Lambda runs the function, and the Lex Runtime V2 data plane
//! builds the event and plays what the step authored.
//!
//! The rules under test, each one level above the case that reported it:
//!
//! 1. A dialog code hook invoked at a step the bot CONFIGURED is followed by that step's
//!    `postCodeHookSpecification` — "the Lambda function is invoked … the post code hook
//!    specification holds the responses for the outcome of that invocation"
//!    (`DialogCodeHookInvocationSetting$postCodeHookSpecification`, required of every such
//!    setting). A reply that hands the next step back to Amazon Lex V2 (`dialogAction`
//!    `Delegate`, or no dialog action at all) takes the branch for the outcome of THAT RUN: the
//!    `successResponse` for a run that answered and did not leave the intent failed, the
//!    `failureResponse` for one that left it failed. Those messages lead the turn, ahead of
//!    anything the step the engine then decided has to say, and a reply that said something of
//!    its own has already said what the turn says.
//! 2. Every configured step carries its OWN `invocationLabel` — "a label that indicates the
//!    dialog step from which the dialog code hook is happening" — so the pass taken at a slot's
//!    `slotCaptureSetting.codeHook` ("called after Amazon Lex successfully captures a slot
//!    value") carries that hook's label and the pass taken at its `elicitationCodeHook`
//!    carries that one's. That second hook is "the dialog code hook that is called by Amazon
//!    Lex between eliciting slot values", so while the bot is RE-asking the question — its
//!    prompt sent afresh because an earlier answer captured nothing — it is called on every
//!    answer the question is given: the answer that finally captures is taken at it and then at
//!    the capture step, each pass carrying its own label, while the FIRST answer to a prompt is
//!    taken at one of the two alone.
//! 3. The branch is a STEP of the dialog and not only a response: the `<outcome>NextStep` the
//!    bot wired that outcome into is a `DialogState`, whose `sessionAttributes` are the "map of
//!    key/value pairs representing session-specific context information" it puts on the
//!    conversation — so taking the branch writes those keys over whatever the session held for
//!    them, beside everything else the turn left. A step the bot USES with
//!    `enableCodeHookInvocation` turned off invokes nothing, so nothing could have thrown,
//!    timed out or reported a failed intent: it takes its SUCCESS branch — response and next
//!    step — without a function having run.
//!
//! Only these three services together can show any of it: the steps and their responses are
//! records the control plane holds, the run is Lambda's, and the turn is the runtime's.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lex_signing_name_routing::{dispatch, ROLE_ARN};
use crate::lexv2_runtime_wire::lex_ok_json as lex_ok;

/// The working copy the locale is authored in.
const DRAFT: &str = "DRAFT";

/// The locale every bot here is built in.
const LOCALE: &str = "en_US";

/// The version of the request-response an alias asks its function to be invoked with
/// (`LambdaCodeHook$codeHookInterfaceVersion`, len 1..5).
const CODE_HOOK_INTERFACE_VERSION: &str = "1.0";

/// A slot type Amazon Lex supplies that NORMALIZES its values, so an answer it cannot read
/// captures nothing and the bot re-asks — which is the step a slot's `elicitationCodeHook`
/// configures.
const SLOT_TYPE: &str = "AMAZON.Number";

/// The intent every conversation here is about, and the utterance that opens it.
const INTENT: &str = "OrderCake";
/// See [`INTENT`].
const UTTERANCE: &str = "order a cake";

/// The one `Required` slot of [`INTENT`], and the prompt authored on it.
const SLOT: &str = "Size";
/// See [`SLOT`].
const PROMPT: &str = "How many people is it for?";

/// The label on the step a turn that ACTIVATES the intent is taken at
/// (`initialResponseSetting.codeHook.invocationLabel`).
const OPENING_LABEL: &str = "cakeStart";
/// The label on the step a turn whose answer CAPTURED the slot is taken at
/// (`slotCaptureSetting.codeHook.invocationLabel`).
const CAPTURED_LABEL: &str = "sizeCaptured";
/// The label on the step a turn whose answer captured NOTHING is taken at
/// (`slotCaptureSetting.elicitationCodeHook.invocationLabel`).
const RETRY_LABEL: &str = "sizeRetry";

/// The three responses authored on the OPENING step's `postCodeHookSpecification`, each
/// distinguishable so a turn says which branch it took.
const OPENING_SUCCESS: &str = "opening hook succeeded";
/// See [`OPENING_SUCCESS`].
const OPENING_FAILURE: &str = "opening hook failed";
/// See [`OPENING_SUCCESS`].
const OPENING_TIMEOUT: &str = "opening hook timed out";

/// The same three, authored on the SLOT-CAPTURE step's own `postCodeHookSpecification`: the
/// rule is about the step a pass was taken at, so each step plays its own.
const CAPTURE_SUCCESS: &str = "capture hook succeeded";
/// See [`CAPTURE_SUCCESS`].
const CAPTURE_FAILURE: &str = "capture hook failed";
/// See [`CAPTURE_SUCCESS`].
const CAPTURE_TIMEOUT: &str = "capture hook timed out";

/// What the function says for itself on the row that has it speak.
const HOOK_MESSAGE: &str = "the function spoke for itself";

/// The session attribute every authored next step writes, so one key says which branch of
/// which step the dialog last took.
const PATH_ATTRIBUTE: &str = "path";

/// The intent whose opening step the bot USES with its invocation turned off: it declares no
/// slot, so one turn activates it, and nothing is invoked at that step.
const UNINVOKED_INTENT: &str = "TrackParcel";
/// See [`UNINVOKED_INTENT`].
const UNINVOKED_UTTERANCE: &str = "track my parcel";
/// The label on that step, which no function is handed because none runs.
const UNINVOKED_LABEL: &str = "trackStart";
/// The response its `postCodeHookSpecification` authors for a step that succeeded.
const UNINVOKED_SUCCESS: &str = "tracking started";

/// The stand-in the handler logs for a pass that carried NO label at all, which is how a row
/// tells an absent label from a label whose value it did not expect.
const NO_LABEL: &str = "-";

/// The handler every row runs.
///
/// It logs the pass it was invoked for and the label of the step it was taken at into a session
/// attribute, so what a row asserts is the label the FUNCTION was handed, and hands the next
/// step back to Amazon Lex V2. Two request attributes steer it, so one function serves every
/// row: `fail` leaves the intent `Failed`, and `say` has it answer with a message of its own.
const HANDLER_SOURCE: &str = r#"
import json


def handler(event, context):
    state = event["sessionState"]
    intent = dict(state["intent"])
    requested = event.get("requestAttributes") or {}
    stored = state.get("sessionAttributes") or {}
    entry = event["invocationSource"] + ":" + (event.get("invocationLabel") or "-")
    log = stored.get("log", "")
    attributes = dict(stored)
    attributes["log"] = (log + "|" + entry) if log else entry
    if requested.get("fail") == "1":
        intent["state"] = "Failed"
    answer = {
        "sessionState": {
            "dialogAction": {"type": "Delegate"},
            "intent": intent,
            "sessionAttributes": attributes,
        },
    }
    if requested.get("say") == "1":
        answer["messages"] = [{"contentType": "PlainText", "content": "the function spoke for itself"}]
    return answer
"#;

/// The whole emulator over ONE engine, as `core/router/src/lib.rs` assembles it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The suite signs nothing: the `Authorization` header carries only the credential scope,
    // which is where a service reads the Region from.
    router.set_request_authentication(false);
    router
}

/// One authored response or prompt: the message it plays.
fn message(text: &str) -> Value {
    json!({"messageGroups": [{"message": {"plainTextMessage": {"value": text}}}]})
}

/// One authored prompt: the question, and how many times it may be asked again.
fn prompt(text: &str, max_retries: u32) -> Value {
    let mut prompt = message(text);
    prompt["maxRetries"] = json!(max_retries);
    prompt
}

/// The `postCodeHookSpecification` authored on one step: all three branches, each with a
/// distinguishable message and — for the two outcomes a run that answered reaches — a next
/// step whose `sessionAttributes` say which branch the dialog took, so what a turn plays and
/// what it leaves on the session both say it.
fn post_code_hook(success: &str, failure: &str, timeout: &str, path: &str) -> Value {
    json!({
        "successResponse": message(success),
        "successNextStep": {
            "sessionAttributes": {PATH_ATTRIBUTE: format!("{path}-success")},
        },
        "failureResponse": message(failure),
        "failureNextStep": {
            "sessionAttributes": {PATH_ATTRIBUTE: format!("{path}-failure")},
        },
        "timeoutResponse": message(timeout),
    })
}

/// One `DialogCodeHookInvocationSetting`: the invocation is on, the step carries `label`, and
/// `specification` is what the bot authored for the outcome of the run.
fn dialog_code_hook(label: &str, specification: Value) -> Value {
    json!({
        "enableCodeHookInvocation": true,
        "active": true,
        "invocationLabel": label,
        "postCodeHookSpecification": specification,
    })
}

/// The bot every row talks to: one built `en_US` locale declaring [`INTENT`] with a labelled,
/// response-carrying step at its activation and at its slot's capture, a labelled step at that
/// slot's re-ask, published as a version and addressed through an alias naming the function.
struct Fixture {
    bot_id: String,
    bot_alias_id: String,
}

impl Fixture {
    async fn create(router: &MultiServiceRouter, lambda_arn: &str) -> Self {
        let created = lex_ok(
            router,
            "CreateBot",
            "PUT",
            "/bots",
            &json!({
                "botName": "PostCodeHookBot",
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

        let intents = format!("{locales}/{LOCALE}/intents");
        let authored = json!({
            "intentName": INTENT,
            "sampleUtterances": [{"utterance": UTTERANCE}],
            "dialogCodeHook": {"enabled": true},
            "initialResponseSetting": {
                "codeHook": dialog_code_hook(
                    OPENING_LABEL,
                    post_code_hook(OPENING_SUCCESS, OPENING_FAILURE, OPENING_TIMEOUT, "opening"),
                ),
            },
        });
        let intent = lex_ok(router, "CreateIntent", "PUT", &intents, &authored, 200).await;
        let intent_id = intent["intentId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateIntent must mint an intentId, got {intent}"))
            .to_string();

        // The slot, with BOTH branches of its `slotCaptureSetting` configured: the one taken
        // when an answer was captured, and the one taken when it was not.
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
                    "promptSpecification": prompt(PROMPT, 2),
                    "slotCaptureSetting": {
                        "codeHook": dialog_code_hook(
                            CAPTURED_LABEL,
                            post_code_hook(
                                CAPTURE_SUCCESS,
                                CAPTURE_FAILURE,
                                CAPTURE_TIMEOUT,
                                "capture",
                            ),
                        ),
                        "elicitationCodeHook": {
                            "enableCodeHookInvocation": true,
                            "invocationLabel": RETRY_LABEL,
                        },
                    },
                },
            }),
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
            &updated,
            200,
        )
        .await;

        // A second intent whose opening step the bot USES with the invocation turned off:
        // "indicates whether a Lambda function should be invoked for the dialog"
        // (`enableCodeHookInvocation`) is the only member that differs from the step above.
        // It declares no slot, so one turn activates it and takes that step.
        lex_ok(
            router,
            "CreateIntent TrackParcel",
            "PUT",
            &intents,
            &json!({
                "intentName": UNINVOKED_INTENT,
                "sampleUtterances": [{"utterance": UNINVOKED_UTTERANCE}],
                "dialogCodeHook": {"enabled": true},
                "initialResponseSetting": {
                    "codeHook": {
                        "enableCodeHookInvocation": false,
                        "active": true,
                        "invocationLabel": UNINVOKED_LABEL,
                        "postCodeHookSpecification": post_code_hook(
                            UNINVOKED_SUCCESS,
                            "tracking failed",
                            "tracking timed out",
                            "uninvoked",
                        ),
                    },
                },
            }),
            200,
        )
        .await;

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
            }),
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

    /// Take one turn of `text` on the session `session_id`, with the request attributes that
    /// steer the handler.
    async fn say(
        &self,
        router: &MultiServiceRouter,
        case: &str,
        session_id: &str,
        text: &str,
        request_attributes: Value,
    ) -> Value {
        let body = json!({"text": text, "requestAttributes": request_attributes});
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

/// The `PlainText` contents of a turn's messages, in the order it sent them.
fn said(turn: &Value) -> Vec<String> {
    turn["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|message| message["content"].as_str().map(str::to_string))
        .collect()
}

/// The passes the function logged over the whole conversation, each `invocationSource` with the
/// label of the step it was taken at ([`NO_LABEL`] where it carried none).
fn passes(case: &str, turn: &Value) -> Vec<String> {
    turn["sessionState"]["sessionAttributes"]["log"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the hook must log its passes, got {turn}"))
        .split('|')
        .map(str::to_string)
        .collect()
}

/// One row of the first test's table: the case, the turns to take — each the text said and the
/// request attributes steering that run — and what the LAST of them must say.
type Row = (&'static str, Vec<(&'static str, Value)>, Vec<String>);

/// RULE 1: the step a dialog pass was taken at plays the branch of its own
/// `postCodeHookSpecification` that the run reached — the success response for a run that left
/// the dialog standing, the failure response for one that left the intent failed — ahead of
/// what the step the dialog moved to says, and nothing at all where the function spoke for
/// itself or the step authors no response.
#[tokio::test]
async fn the_step_plays_the_branch_its_hook_run_reached() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-post-code-hook",
        HANDLER_SOURCE,
    )
    .await;
    let fixture = Fixture::create(&router, &function).await;

    // The rows differ along the STEP the pass was taken at (the intent's activation, the slot's
    // capture, the slot's re-ask), the OUTCOME of the run (a dialog left standing, an intent
    // left failed), whether the function said anything of its own, and whether the step the
    // dialog moved to has a question to ask.
    //
    // (case, the turns to take — the text and the attributes steering that run — and what the
    //  LAST of them must say)
    let rows: [Row; 5] = [
        (
            "a run at the opening step, followed by the question the dialog moved to",
            vec![(UTTERANCE, json!({}))],
            vec![OPENING_SUCCESS.to_string(), PROMPT.to_string()],
        ),
        (
            "a run at the step a captured answer is taken at",
            vec![(UTTERANCE, json!({})), ("4", json!({}))],
            vec![CAPTURE_SUCCESS.to_string()],
        ),
        (
            "a run that left the intent failed",
            vec![(UTTERANCE, json!({})), ("4", json!({"fail": "1"}))],
            vec![CAPTURE_FAILURE.to_string()],
        ),
        (
            "a run that answered with a message of its own",
            vec![(UTTERANCE, json!({"say": "1"}))],
            vec![HOOK_MESSAGE.to_string()],
        ),
        (
            // The slot's `elicitationCodeHook` carries no `postCodeHookSpecification` at all,
            // so the re-ask it is taken at has only its own question to ask.
            "a run at a step the bot authored no response on",
            vec![(UTTERANCE, json!({})), ("gravel", json!({}))],
            vec![PROMPT.to_string()],
        ),
    ];

    for (index, (case, turns, expected)) in rows.iter().enumerate() {
        let session = format!("branch-{index}");
        let mut last = Value::Null;
        for (text, attributes) in turns {
            last = fixture
                .say(&router, case, &session, text, attributes.clone())
                .await;
        }
        assert_eq!(
            said(&last),
            *expected,
            "case {case:?}: expected the branch the run reached to lead the turn, got {last}"
        );
    }
}

/// RULE 2: each branch of a slot's `slotCaptureSetting` carries its OWN label, so one function
/// can tell the pass that captured the answer from the pass that did not — and while the bot is
/// RE-asking the question, its elicitation hook, "called by Amazon Lex between eliciting slot
/// values", is called on every answer: the answer that finally captures is taken at that step
/// and then at the capture step, each pass under its own label, while a prompt whose FIRST
/// answer captures is taken at the capture step alone.
#[tokio::test]
async fn each_configured_step_carries_its_own_invocation_label() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-step-labels",
        HANDLER_SOURCE,
    )
    .await;
    let fixture = Fixture::create(&router, &function).await;
    let session = "labels";
    let case = "one conversation over every configured step";
    let plain = json!({});

    // The opening turn ACTIVATES the intent, which is the step the intent's own
    // `initialResponseSetting` labelled.
    let opened = fixture
        .say(&router, case, session, UTTERANCE, plain.clone())
        .await;
    assert_eq!(
        passes(case, &opened),
        vec![format!("DialogCodeHook:{OPENING_LABEL}")],
        "case {case:?}: expected the opening step's label, got {opened}"
    );

    // An answer the slot's type cannot read captures nothing, so the bot re-asks: the step the
    // slot's `elicitationCodeHook` labelled.
    let retried = fixture
        .say(&router, case, session, "gravel", plain.clone())
        .await;
    assert_eq!(
        passes(case, &retried),
        vec![
            format!("DialogCodeHook:{OPENING_LABEL}"),
            format!("DialogCodeHook:{RETRY_LABEL}"),
        ],
        "case {case:?}: expected the elicitation branch's own label, got {retried}"
    );

    // EVERY answer that captures nothing is taken at that same step, while the prompt's
    // `maxRetries` allows another ask: the branch is "called when Amazon Lex doesn't capture a
    // slot value", which is a property of the answer and not of how many came before it.
    let again = fixture
        .say(&router, case, session, "pebbles", plain.clone())
        .await;
    assert_eq!(
        passes(case, &again),
        vec![
            format!("DialogCodeHook:{OPENING_LABEL}"),
            format!("DialogCodeHook:{RETRY_LABEL}"),
            format!("DialogCodeHook:{RETRY_LABEL}"),
        ],
        "case {case:?}: expected a second pass at the elicitation step for a second answer \
         that captured nothing, got {again}"
    );

    // And an answer it CAN read is CAPTURED. The question was being RE-asked, so this answer
    // is taken at the slot's elicitation step as well — that hook is "called by Amazon Lex
    // between eliciting slot values", so it is called for every answer the question is given
    // while it is being elicited again — and then at the slot's capture step, "called after
    // Amazon Lex successfully captures a slot value": TWO further passes, each under the label
    // the bot wrote on its own branch.
    let captured = fixture.say(&router, case, session, "4", plain.clone()).await;
    assert_eq!(
        passes(case, &captured),
        vec![
            format!("DialogCodeHook:{OPENING_LABEL}"),
            format!("DialogCodeHook:{RETRY_LABEL}"),
            format!("DialogCodeHook:{RETRY_LABEL}"),
            format!("DialogCodeHook:{RETRY_LABEL}"),
            format!("DialogCodeHook:{CAPTURED_LABEL}"),
        ],
        "case {case:?}: expected the re-asked question's own elicitation pass and then the \
         capture branch's, with no unlabelled pass anywhere ({NO_LABEL} stands for one), got \
         {captured}"
    );

    // The OTHER half of the rule, on a conversation of its own: a prompt whose FIRST answer
    // captures was never re-asked, so nothing was elicited again and the turn is taken at the
    // capture branch alone.
    let case = "a conversation whose first answer captures";
    let opened = fixture
        .say(&router, case, "first-answer", UTTERANCE, plain.clone())
        .await;
    assert_eq!(
        passes(case, &opened),
        vec![format!("DialogCodeHook:{OPENING_LABEL}")],
        "case {case:?}: expected the opening step's label, got {opened}"
    );
    let straight = fixture
        .say(&router, case, "first-answer", "4", plain)
        .await;
    assert_eq!(
        passes(case, &straight),
        vec![
            format!("DialogCodeHook:{OPENING_LABEL}"),
            format!("DialogCodeHook:{CAPTURED_LABEL}"),
        ],
        "case {case:?}: expected the capture branch alone for an answer to a prompt that was \
         never re-asked, got {straight}"
    );
}

/// The `path` attribute a turn left on the session, or `None` where no step has written one.
fn path(turn: &Value) -> Option<&str> {
    turn["sessionState"]["sessionAttributes"][PATH_ATTRIBUTE].as_str()
}

/// RULE 3: the branch is a STEP the dialog takes, so the `sessionAttributes` its authored next
/// step declares are put on the session — the success branch's for a run that left the dialog
/// standing, the failure branch's for one that left the intent failed, each beside what the
/// function's own reply left — and a step the bot uses with its invocation turned off takes
/// its success branch with no function having run at all.
#[tokio::test]
async fn the_branch_the_outcome_reached_writes_its_next_steps_attributes() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-next-step-attributes",
        HANDLER_SOURCE,
    )
    .await;
    let fixture = Fixture::create(&router, &function).await;
    let session = "next-step";
    let plain = json!({});

    // The opening step's run left the dialog standing, so the dialog moved to the step the
    // bot wired SUCCESS into — and what the function itself answered with is still there.
    let case = "the branch a run that left the dialog standing moved to";
    let opened = fixture
        .say(&router, case, session, UTTERANCE, plain.clone())
        .await;
    assert_eq!(
        (path(&opened), passes(case, &opened).as_slice()),
        (
            Some("opening-success"),
            [format!("DialogCodeHook:{OPENING_LABEL}")].as_slice(),
        ),
        "case {case:?}: expected the success branch's next step beside the function's own \
         attributes, got {opened}"
    );

    // ROUND TRIP: the attributes are the session's, so a read reports the same ones.
    let read = dispatch(&router, "GET", &fixture.session_path(session), "").await;
    assert_eq!(
        (read.status, read.body["sessionState"]["sessionAttributes"][PATH_ATTRIBUTE].as_str()),
        (200, Some("opening-success")),
        "case {case:?}: the stored session must hold the step's attributes, got {} {}",
        read.status,
        read.body
    );

    // An answer that captured the slot, whose run left the intent FAILED: the capture step's
    // own failure branch is the step the dialog moved to, and its key replaces the one the
    // opening step wrote.
    let case = "the branch a run that left the intent failed moved to";
    let failed = fixture
        .say(&router, case, session, "4", json!({"fail": "1"}))
        .await;
    assert_eq!(
        path(&failed),
        Some("capture-failure"),
        "case {case:?}: expected the failure branch of the step the pass was taken at, got \
         {failed}"
    );

    // A step the bot USES with its invocation turned off: nothing ran, so nothing could have
    // failed — the step took its success branch, response and next step alike, and the
    // function was never invoked (it logs every pass it serves).
    let case = "a step whose code-hook invocation the bot turned off";
    let uninvoked = fixture
        .say(&router, case, "uninvoked", UNINVOKED_UTTERANCE, plain)
        .await;
    assert_eq!(
        (
            path(&uninvoked),
            uninvoked["sessionState"]["sessionAttributes"]["log"].as_str(),
            said(&uninvoked).first().map(String::as_str),
        ),
        (Some("uninvoked-success"), None, Some(UNINVOKED_SUCCESS)),
        "case {case:?}: expected the success path taken without the function, got \
         {uninvoked}"
    );
}
