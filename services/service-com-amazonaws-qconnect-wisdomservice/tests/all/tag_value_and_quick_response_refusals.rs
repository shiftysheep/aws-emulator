// SPDX-License-Identifier: CC0-1.0

//! WHICH VOICE this endpoint states a refused body in, for the two classes whose recorded
//! answer is NOT the body validator's fixed sentence — driven over HTTP through the same
//! router the production emulator mounts.
//!
//! Two rules, one per test:
//!
//! 1. The QUICK-RESPONSE write is served in front of the body validator: a
//!    `CreateQuickResponse` whose body breaks a modelled `@length` bound is refused by the
//!    operation's own modelled `ValidationException`, carrying AWS's constraint-violation
//!    sentence — the violation count, the value the request sent, the member path it sat at
//!    and the requirement it broke — rather than the fixed sentence that names none of them.
//!
//! 2. A tag whose VALUE is past the bound the resource-tagging layer holds one to is stated
//!    by THAT layer, whichever operation carried the map: the body validator's own error
//!    code with the tagging layer's REPORT as its sentence — one clause at the member that
//!    layer names the tags a request adds (`addedTags`, which no model of this endpoint
//!    declares), quoting the whole map the request carried in key order and nesting both
//!    bounds that layer holds a tag value to — so one offending map is ONE validation error
//!    however many of its entries broke a bound.
//!
//! The counter-directions are rows of their own: a value INSIDE both bounds is not refused by
//! either layer (it reaches the handler, which answers for the resource the request names),
//! and a tag value under the MINIMUM this model publishes — which the tagging layer's own
//! bound admits — stays the body validator's fixed sentence, so neither rule is read onto a
//! case its recording does not cover.
//!
//! Every assertion goes over the wire, signed for `wisdom`: this model is the view of that
//! endpoint the router dispatches its traffic to (see `src/service.rs`).

use serde_json::{json, Value};

use super::body_schema_refusal::{call, router, BAD_REQUEST, ID, INVALID_REQUEST_BODY, VALIDATION};

/// The published `@length` bounds the quick-response rows sit on, read off the model
/// (`smithy_query(query="operation",operation="CreateQuickResponse")`): `description` targets
/// `QuickResponseDescription` (`len 1..255`), `name` targets `QuickResponseName`
/// (`len 1..100`), `shortcutKey` targets `ShortCutKey` (`len 1..10`) and `language` targets
/// `LanguageCode` (`len 2..5`).
const DESCRIPTION_MAX: usize = 255;
const NAME_MAX: usize = 100;
const SHORTCUT_KEY_MAX: usize = 10;
const LANGUAGE_MIN: usize = 2;

/// The maximum the resource-tagging layer holds ONE tag value to, and the minimum it states
/// beside it — the layer's own bound, which admits an empty value where the `TagValue` this
/// model publishes declares a minimum of one
/// (`smithy_query(query="shape",shape="TagValue")`: `@length` 1..256).
const TAG_VALUE_MAX: usize = 256;
const TAG_VALUE_STATED_MIN: usize = 0;

/// The member that layer reports the tags a request ADDS under, which is not the `tags`
/// member this model binds the map to on the wire.
const ADDED_TAGS: &str = "addedTags";

/// AWS's constraint-violation sentence for ONE value refused at `member`: the whole of the
/// fixed text spelled out here, with the value, the member and the requirement filled in — so
/// this suite shares no rendering with the code that writes it.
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

/// The requirement a value under a `@length` minimum broke.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The clause the tagging layer states for a map one of whose values is past its maximum:
/// the whole map as the value, in KEY order, under `addedTags`, with both of that layer's
/// bounds nested in the map-value set.
fn added_tags_clause(entries: &[(&str, String)]) -> String {
    let mut ordered: Vec<(&str, &str)> = entries
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    ordered.sort_unstable_by_key(|(key, _)| *key);
    let rendered: Vec<String> = ordered
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    one_clause(
        &format!("{{{}}}", rendered.join(", ")),
        ADDED_TAGS,
        &format!(
            "Map value must satisfy constraint: [{}, {}]",
            at_most(TAG_VALUE_MAX),
            at_least(TAG_VALUE_STATED_MIN)
        ),
    )
}

/// The most characters of one value the shared validating walk quotes in a clause: a value
/// longer than this is echoed as a prefix and a byte count, which is the framework's own
/// bound rather than anything this endpoint states, so the rows below stay inside it.
const ECHOED_WHOLE: usize = 256;

/// A run of `len` characters, which every `@pattern` the rows below sit on admits, so a row's
/// only fault is the bound it was built to break.
fn filler(len: usize) -> String {
    "x".repeat(len)
}

/// One row of the tag table: the case, the request it makes, and the tags it carries.
type TagRow = (&'static str, &'static str, String, Vec<(&'static str, String)>);

/// A `CreateQuickResponse` body carrying `members` beside the two members the model requires.
fn quick_response(members: Value) -> Value {
    let mut body = json!({"name": "voice-row", "content": {"content": "hello"}});
    if let (Some(body), Some(members)) = (body.as_object_mut(), members.as_object()) {
        for (member, value) in members {
            body.insert(member.clone(), value.clone());
        }
    }
    body
}

/// RULE: a `CreateQuickResponse` whose body is outside a modelled `@length` bound is refused
/// by the operation's own modelled validation error, with AWS's clause naming the value, the
/// member it sat at and the requirement it broke.
///
/// The rows differ along what the rule generalises over: which member carried the value
/// (`description`, `name`, `shortcutKey`, `language`), which bound it broke (a maximum and a
/// minimum), and how far past the bound it is (one character, and far past it).
#[tokio::test]
async fn a_quick_response_write_states_its_own_length_refusal() {
    let router = router();
    let uri = format!("/knowledgeBases/{ID}/quickResponses");

    let over_long_description = filler(DESCRIPTION_MAX + 1);
    let over_long_name = filler(NAME_MAX + 1);
    let far_past_name = filler(ECHOED_WHOLE);
    let over_long_shortcut = filler(SHORTCUT_KEY_MAX + 1);

    // (case, the request body, the clause the refusal must state)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a description one character past its maximum",
            quick_response(json!({"description": over_long_description.clone()})),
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
            "a name far past its maximum",
            json!({"name": far_past_name, "content": {"content": "hello"}}),
            one_clause(&far_past_name, "name", &at_most(NAME_MAX)),
        ),
        (
            "an empty name, under its minimum",
            json!({"name": "", "content": {"content": "hello"}}),
            one_clause("", "name", &at_least(1)),
        ),
        (
            "a shortcutKey one character past its maximum",
            quick_response(json!({"shortcutKey": over_long_shortcut.clone()})),
            one_clause(&over_long_shortcut, "shortcutKey", &at_most(SHORTCUT_KEY_MAX)),
        ),
        (
            "a language under its minimum",
            quick_response(json!({"language": "e"})),
            one_clause("e", "language", &at_least(LANGUAGE_MIN)),
        ),
    ];

    for (case, body, clause) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert_eq!(
            message, clause,
            "case {case:?}: expected {clause:?}, got {message:?}"
        );
    }

    // The counter-direction: a body INSIDE every bound is refused by neither layer — it
    // reaches the handler, which answers for the knowledge base the route names and this
    // store does not hold.
    let (status, code, _, parsed) = call(
        &router,
        "POST",
        &uri,
        Some(&quick_response(json!({
            "description": filler(DESCRIPTION_MAX),
            "shortcutKey": filler(SHORTCUT_KEY_MAX),
            "language": "en_US"
        }))),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (404, "ResourceNotFoundException"),
        "case \"a body at every published maximum\": expected the create to reach the \
         handler, got {status} {code:?} ({parsed})"
    );
}

/// RULE: a tag whose value is past the bound the resource-tagging layer holds one to is
/// stated by that layer — the body validator's own error code carrying one clause at
/// `addedTags`, quoting the whole map in key order and nesting both of that layer's bounds —
/// whichever operation carried the map.
///
/// The rows differ along what the rule generalises over: the operation carrying the map
/// (three creates, each on its own route), the map's shape (one entry, several entries, and
/// entries whose key order is not the order they were sent in), how far past the bound the
/// value is, and whether the value is counted in characters or in bytes (a multi-byte run).
#[tokio::test]
async fn a_tag_value_past_the_tagging_bound_is_stated_at_the_added_tags_member() {
    let router = router();

    let over_long = filler(TAG_VALUE_MAX + 1);
    let far_past = filler(TAG_VALUE_MAX * 2);
    // 257 three-byte characters: past the bound in CHARACTERS, and well past it in bytes.
    let multi_byte = "я".repeat(TAG_VALUE_MAX + 1);

    // (case, method, URI, the tags the request carries)
    let rows: Vec<TagRow> = vec![
        (
            "CreateAssistant with one tag past the bound",
            "POST",
            "/assistants".to_string(),
            vec![("boundary", over_long.clone())],
        ),
        (
            "CreateAssistant with several tags, one of them past the bound",
            "POST",
            "/assistants".to_string(),
            vec![
                ("stage", "prod".to_string()),
                ("boundary", over_long.clone()),
            ],
        ),
        (
            "CreateAssistant with a tag far past the bound",
            "POST",
            "/assistants".to_string(),
            vec![("boundary", far_past.clone())],
        ),
        (
            "CreateAssistant with a multi-byte tag past the bound in characters",
            "POST",
            "/assistants".to_string(),
            vec![("boundary", multi_byte.clone())],
        ),
        (
            "CreateKnowledgeBase with one tag past the bound",
            "POST",
            "/knowledgeBases".to_string(),
            vec![("boundary", over_long.clone())],
        ),
        (
            "CreateQuickResponse with one tag past the bound",
            "POST",
            format!("/knowledgeBases/{ID}/quickResponses"),
            vec![("boundary", over_long.clone())],
        ),
    ];

    for (case, method, uri, tags) in rows {
        let mut carried = serde_json::Map::new();
        for (key, value) in &tags {
            carried.insert((*key).to_string(), Value::from(value.as_str()));
        }
        let body = if uri == "/assistants" {
            json!({"name": "tag-voice", "type": "AGENT", "tags": carried})
        } else if uri == "/knowledgeBases" {
            json!({"name": "tag-voice", "knowledgeBaseType": "CUSTOM", "tags": carried})
        } else {
            json!({"name": "tag-voice", "content": {"content": "hello"}, "tags": carried})
        };
        let (status, code, message, parsed) = call(&router, method, &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, BAD_REQUEST),
            "case {case:?}: expected HTTP 400 {BAD_REQUEST:?}, got {status} {code:?} ({parsed})"
        );
        assert_eq!(
            message,
            added_tags_clause(&tags),
            "case {case:?}: expected the tagging layer's clause, got {message:?}"
        );
    }
}

/// RULE: the bound that layer holds a tag value to is its OWN — a value exactly at the
/// maximum, and an empty one, are admitted by it, so neither earns its clause; an empty value
/// is under the minimum this model PUBLISHES, which keeps the body validator's fixed
/// sentence.
#[tokio::test]
async fn the_tagging_layer_states_only_what_its_own_bound_refuses() {
    let router = router();

    // A tag value exactly at the maximum satisfies both layers, so the create is admitted and
    // the tag reads back on the assistant it was created with.
    let at_the_bound = filler(TAG_VALUE_MAX);
    let (status, code, _, created) = call(
        &router,
        "POST",
        "/assistants",
        Some(&json!({
            "name": "tag-at-the-bound",
            "type": "AGENT",
            "tags": {"boundary": at_the_bound}
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case \"a tag value exactly at the maximum\": expected the create to be admitted, got \
         {status} {code:?} ({created})"
    );
    assert_eq!(
        created
            .pointer("/assistant/tags/boundary")
            .and_then(Value::as_str),
        Some(at_the_bound.as_str()),
        "case \"a tag value exactly at the maximum\": expected the tag stored as sent, got \
         {created}"
    );

    // An EMPTY tag value is inside that layer's bound and under the published `TagValue`
    // minimum, so the refusal is the body validator's, which states nothing of the request.
    let (status, code, message, parsed) = call(
        &router,
        "POST",
        "/assistants",
        Some(&json!({
            "name": "tag-under-the-published-minimum",
            "type": "AGENT",
            "tags": {"boundary": ""}
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, BAD_REQUEST, INVALID_REQUEST_BODY),
        "case \"an empty tag value\": expected the body validator's refusal, got {status} \
         {code:?} ({parsed})"
    );
    assert!(
        !message.contains(ADDED_TAGS),
        "case \"an empty tag value\": that layer states nothing about a value its own bound \
         admits, got {message:?}"
    );
}
