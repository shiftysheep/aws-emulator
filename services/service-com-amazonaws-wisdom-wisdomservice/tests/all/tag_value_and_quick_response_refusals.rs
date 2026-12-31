// SPDX-License-Identifier: CC0-1.0

//! WHICH VOICE this view of the endpoint states a refused body in, for the two classes whose
//! recorded answer is NOT the body validator's fixed sentence — driven over HTTP through the
//! same router the emulator serves with, signed for this view's own registration key (see
//! `src/service.rs`).
//!
//! Two rules, one per test, and the same two the Amazon Q in Connect view of this one
//! endpoint is held to (`services/service-com-amazonaws-qconnect-wisdomservice/tests/all/tag_value_and_quick_response_refusals.rs`):
//!
//! 1. The QUICK-RESPONSE write is served in front of the body validator: a
//!    `CreateQuickResponse` whose body breaks a modelled `@length` bound is refused by the
//!    operation's own modelled `ValidationException`, carrying AWS's constraint-violation
//!    sentence — the violation count, the value the request sent, the member path it sat at
//!    and the requirement it broke — rather than the fixed sentence that names none of them.
//!    The bound each clause states is THIS model's own, which for `name` is not the one the
//!    other view publishes.
//!
//! 2. A tag whose VALUE is past the bound the resource-tagging layer holds one to is stated
//!    by THAT layer, whichever operation carried the map: the body validator's own error code
//!    with that layer's REPORT as its sentence — one clause at the member it names the tags a
//!    request adds (`addedTags`, which no model of this endpoint declares), quoting the whole
//!    map the request carried in key order and nesting both bounds it holds a tag value to.
//!
//! The counter-direction is a row of its own: a tag value exactly AT that maximum is admitted
//! and stored, so the rule is read onto no value that layer's own bound accepts.

use serde_json::{json, Value};

use super::resource_tags::Emulator;

/// The published `@length` bounds the quick-response rows sit on, read off THIS model
/// (`smithy_query(query="operation",operation="CreateQuickResponse",model_path="services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json")`):
/// `description` targets `QuickResponseDescription` (`len 1..255`), `name` targets
/// `QuickResponseName` (`len 1..40`) and `shortcutKey` targets `ShortCutKey` (`len 1..10`).
const DESCRIPTION_MAX: usize = 255;
const NAME_MAX: usize = 40;
const SHORTCUT_KEY_MAX: usize = 10;

/// The maximum the resource-tagging layer holds ONE tag value to, and the minimum it states
/// beside it — that layer's own bound, which admits an empty value where the `TagValue` this
/// model publishes declares a minimum of one
/// (`smithy_query(query="shape",shape="TagValue")`: `@length` 1..256).
const TAG_VALUE_MAX: usize = 256;
const TAG_VALUE_STATED_MIN: usize = 0;

/// The member that layer reports the tags a request ADDS under, which is not the `tags`
/// member this model binds the map to on the wire.
const ADDED_TAGS: &str = "addedTags";

/// The error code the layer ahead of the handlers refuses a body with, and the one the
/// service itself refuses input with.
const BAD_REQUEST: &str = "BadRequestException";
const VALIDATION: &str = "ValidationException";

/// An example `UuidOrArn` path label: every row below is refused before any lookup, so it
/// need name no stored knowledge base.
const ID: &str = "11111111-1111-1111-1111-111111111111";

/// A run of `len` characters, which every `@pattern` the rows below sit on admits, so a row's
/// only fault is the bound it was built to break.
fn filler(len: usize) -> String {
    "x".repeat(len)
}

/// AWS's constraint-violation sentence for ONE value refused at `member`: the whole of the
/// fixed text spelled out here, so this suite shares no rendering with the code that writes
/// it.
fn one_clause(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement a value past a `@length` maximum broke.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// RULE: a `CreateQuickResponse` whose body is outside a modelled `@length` bound is refused
/// by the operation's own modelled validation error, with AWS's clause naming the value, the
/// member it sat at and the requirement it broke.
///
/// The rows differ along which member carried the value and the bound each one publishes.
#[tokio::test]
async fn a_quick_response_write_states_its_own_length_refusal() {
    let emulator = Emulator::new();
    let uri = format!("/knowledgeBases/{ID}/quickResponses");

    let over_long_description = filler(DESCRIPTION_MAX + 1);
    let over_long_name = filler(NAME_MAX + 1);
    let over_long_shortcut = filler(SHORTCUT_KEY_MAX + 1);

    // (case, the request body, the clause the refusal must state)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a description one character past its maximum",
            json!({
                "name": "voice-row",
                "content": {"content": "hello"},
                "description": over_long_description.clone()
            }),
            one_clause(
                &over_long_description,
                "description",
                &at_most(DESCRIPTION_MAX),
            ),
        ),
        (
            "a name one character past its maximum",
            json!({"name": over_long_name, "content": {"content": "hello"}}),
            one_clause(&over_long_name, "name", &at_most(NAME_MAX)),
        ),
        (
            "a shortcutKey one character past its maximum",
            json!({
                "name": "voice-row",
                "content": {"content": "hello"},
                "shortcutKey": over_long_shortcut.clone()
            }),
            one_clause(
                &over_long_shortcut,
                "shortcutKey",
                &at_most(SHORTCUT_KEY_MAX),
            ),
        ),
    ];

    for (case, body, clause) in rows {
        let reply = emulator.send("POST", &uri, Some(body)).await;
        assert_eq!(
            (reply.status, reply.error_type.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {} {:?} ({})",
            reply.status,
            reply.error_type,
            reply.body
        );
        assert_eq!(
            reply.string("/message"),
            clause,
            "case {case:?}: expected {clause:?}, got {}",
            reply.body
        );
    }
}

/// RULE: a tag whose value is past the bound the resource-tagging layer holds one to is
/// stated by that layer — the body validator's own error code carrying one clause at
/// `addedTags`, quoting the whole map in key order and nesting both of that layer's bounds —
/// whichever operation carried the map; while a value exactly AT that maximum is admitted.
#[tokio::test]
async fn a_tag_value_past_the_tagging_bound_is_stated_at_the_added_tags_member() {
    let emulator = Emulator::new();
    let over_long = filler(TAG_VALUE_MAX + 1);
    let nested_set = format!(
        "Map value must satisfy constraint: [{}, Member must have length greater than or \
         equal to {TAG_VALUE_STATED_MIN}]",
        at_most(TAG_VALUE_MAX)
    );

    // (case, the URI, the request body, the map the clause quotes in key order)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "CreateAssistant with one tag past the bound",
            "/assistants",
            json!({
                "name": "tag-voice",
                "type": "AGENT",
                "tags": {"boundary": over_long.clone()}
            }),
            format!("{{boundary={over_long}}}"),
        ),
        (
            "CreateAssistant with several tags, one of them past the bound",
            "/assistants",
            json!({
                "name": "tag-voice",
                "type": "AGENT",
                "tags": {"stage": "prod", "boundary": over_long.clone()}
            }),
            format!("{{boundary={over_long}, stage=prod}}"),
        ),
        (
            "CreateKnowledgeBase with one tag past the bound",
            "/knowledgeBases",
            json!({
                "name": "tag-voice",
                "knowledgeBaseType": "CUSTOM",
                "tags": {"boundary": over_long.clone()}
            }),
            format!("{{boundary={over_long}}}"),
        ),
    ];

    for (case, uri, body, quoted) in rows {
        let reply = emulator.send("POST", uri, Some(body)).await;
        assert_eq!(
            (reply.status, reply.error_type.as_str()),
            (400, BAD_REQUEST),
            "case {case:?}: expected HTTP 400 {BAD_REQUEST:?}, got {} {:?} ({})",
            reply.status,
            reply.error_type,
            reply.body
        );
        let expected = one_clause(&quoted, ADDED_TAGS, &nested_set);
        assert_eq!(
            reply.string("/message"),
            expected,
            "case {case:?}: expected {expected:?}, got {}",
            reply.body
        );
    }

    // The counter-direction: a tag value exactly at that maximum satisfies both layers, so
    // the create is admitted and the tag reads back on the assistant it was created with.
    let at_the_bound = filler(TAG_VALUE_MAX);
    let reply = emulator
        .send(
            "POST",
            "/assistants",
            Some(json!({
                "name": "tag-at-the-bound",
                "type": "AGENT",
                "tags": {"boundary": at_the_bound}
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case \"a tag value exactly at the maximum\": expected the create to be admitted, got \
         {} ({})",
        reply.status, reply.body
    );
    assert_eq!(
        reply.string("/assistant/tags/boundary"),
        at_the_bound,
        "case \"a tag value exactly at the maximum\": expected the tag stored as sent, got {}",
        reply.body
    );
}
