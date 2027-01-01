// SPDX-License-Identifier: CC0-1.0

//! WHICH layer answers a constraint broken inside an AI agent's CONFIGURATION document, and
//! what this endpoint answers a version listing it cannot page — driven over HTTP through the
//! same router the production emulator mounts.
//!
//! The rules under test:
//!
//! * RULE 1 — an AI agent's `configuration` is a sub-document this service validates in its own
//!   body parser, so a value inside it that breaks ANY constraint its shape declares — a
//!   `@pattern` on an identifier, a `@length` on a locale — is refused by the layer AHEAD of
//!   the handlers: HTTP 400, the error code [`BAD_REQUEST`] and the one fixed sentence
//!   [`INVALID_REQUEST_BODY`], which names neither the member nor the value nor the
//!   requirement. It is the same rule the knowledge-base create's vector-ingestion
//!   configuration and the assistant-association create's association input are under, so the
//!   SUBTREE decides it rather than the class or the depth: the same classes broken ELSEWHERE
//!   in those bodies stay the service's own modelled `ValidationException` naming all three.
//! * RULE 2 — the AI agent VERSION listing refuses a `nextToken` it cannot resume with by
//!   status and error shape alone: HTTP 400, the modelled [`VALIDATION`] shape in
//!   `x-amzn-errortype` and a body that carries nothing at all — no error code, no sentence.
//!   `restJson1` conveys the shape in that header, so a failure with no member value to report
//!   is the empty JSON document. A token the listing DID issue still resumes it.
//! * RULE 3 — a `nextToken` past the `@length` maximum `NextToken` declares is a constraint
//!   refusal of the service's own, and its clause quotes the token as the request carried it,
//!   WHOLE: an AWS constraint clause states the value that broke the constraint, and the
//!   framework's own elision marker reaches no answer.
//!
//! The rows differ along what each rule generalises over: which configuration member carried
//! the value and which union branch it sat in, the constraint class broken, the operation (the
//! agent create and the agent update), the FORM of an unresumable token (text, hexadecimal,
//! base64, a token another sequence issued), and how far a token is past its maximum.
//!
//! Every bound and expression below is read off the model, with the `smithy_query` call that
//! reads it named beside it. The harness — the router, the signed call and the error codes —
//! is `tests/all/body_schema_refusal.rs`'s.

use serde_json::{json, Value};

use super::body_schema_refusal::{call, router, BAD_REQUEST, ID, INVALID_REQUEST_BODY, VALIDATION};

/// The `AIAgentType` whose configuration branch these rows write, and the union member that
/// branch travels in
/// (`smithy_query(query="shape",shape="AIAgentType,AIAgentConfiguration")`).
const AGENT_TYPE_MANUAL_SEARCH: &str = "MANUAL_SEARCH";
const MANUAL_SEARCH_CONFIGURATION: &str = "manualSearchAIAgentConfiguration";
const AGENT_TYPE_ANSWER_RECOMMENDATION: &str = "ANSWER_RECOMMENDATION";
const ANSWER_RECOMMENDATION_CONFIGURATION: &str = "answerRecommendationAIAgentConfiguration";

/// The published bounds of the members these rows sit on
/// (`smithy_query(query="shape",shape="UuidWithQualifier,NonEmptyString,NextToken")`):
/// `UuidWithQualifier` — which every AI prompt and AI guardrail reference of a configuration
/// targets — carries the pattern
/// `^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}(:[A-Z0-9_$]+){0,1}$`, the
/// configuration's `locale` targets `NonEmptyString` (`len 1..4096`), and `nextToken` targets
/// `NextToken` (`len 1..2048`).
const LOCALE_MAX: usize = 4096;
const NEXT_TOKEN_MAX: usize = 2048;

/// A `UuidWithQualifier` of the form that pattern admits, for the rows whose subject is some
/// other member.
const QUALIFIED_ID: &str = "d1d032de-4bae-43b5-8d32-18dce15e423f:1";

/// A run of `len` characters, for the rows built to break a `@length` maximum.
fn filler(character: char, len: usize) -> String {
    std::iter::repeat_n(character, len).collect()
}

/// The route an AI agent create travels on, and the route its update travels on.
fn create_uri() -> String {
    format!("/assistants/{ID}/aiagents")
}

fn update_uri() -> String {
    format!("/assistants/{ID}/aiagents/{ID}")
}

/// RULE 1: whichever constraint class a value inside the configuration document breaks, the
/// layer ahead of the handlers answers it with its own fixed sentence.
#[tokio::test]
async fn a_value_inside_an_ai_agent_configuration_is_refused_by_the_body_layer() {
    let router = router();

    let malformed = "d1d032de-4bae-53b5-6d32-18dce15e423f:latest";
    let over_long_locale = filler('l', LOCALE_MAX + 1);

    // (case, the uri, the body)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "an answer-generation guardrail identifier outside its pattern",
            create_uri(),
            json!({
                "name": "configuration-guardrail",
                "type": AGENT_TYPE_MANUAL_SEARCH,
                "visibilityStatus": "SAVED",
                "configuration": {
                    MANUAL_SEARCH_CONFIGURATION: {
                        "answerGenerationAIGuardrailId": malformed,
                    }
                },
            }),
        ),
        (
            "an answer-generation PROMPT identifier outside the same pattern",
            create_uri(),
            json!({
                "name": "configuration-prompt",
                "type": AGENT_TYPE_MANUAL_SEARCH,
                "visibilityStatus": "SAVED",
                "configuration": {
                    MANUAL_SEARCH_CONFIGURATION: {
                        "answerGenerationAIPromptId": malformed,
                    }
                },
            }),
        ),
        (
            "the same fault in ANOTHER branch of the configuration union",
            create_uri(),
            json!({
                "name": "configuration-other-branch",
                "type": AGENT_TYPE_ANSWER_RECOMMENDATION,
                "visibilityStatus": "SAVED",
                "configuration": {
                    ANSWER_RECOMMENDATION_CONFIGURATION: {
                        "answerGenerationAIGuardrailId": malformed,
                    }
                },
            }),
        ),
        (
            "a locale past its @length maximum, a different class in the same document",
            create_uri(),
            json!({
                "name": "configuration-locale",
                "type": AGENT_TYPE_MANUAL_SEARCH,
                "visibilityStatus": "SAVED",
                "configuration": {
                    MANUAL_SEARCH_CONFIGURATION: {
                        "answerGenerationAIGuardrailId": QUALIFIED_ID,
                        "locale": over_long_locale.as_str(),
                    }
                },
            }),
        ),
        (
            "the same document on the agent UPDATE",
            update_uri(),
            json!({
                "visibilityStatus": "SAVED",
                "configuration": {
                    MANUAL_SEARCH_CONFIGURATION: {
                        "answerGenerationAIGuardrailId": malformed,
                    }
                },
            }),
        ),
    ];

    for (case, uri, body) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, BAD_REQUEST, INVALID_REQUEST_BODY),
            "case {case:?}: expected the body layer's refusal, got {status} {code:?} ({parsed})"
        );
        // Nothing of what was refused reaches the caller anywhere in the answer: not the
        // member, not the value, not the requirement it broke.
        let whole = parsed.to_string();
        for unstated in [
            malformed,
            "answerGenerationAIGuardrailId",
            "locale",
            "validation error",
            "failed to satisfy constraint",
        ] {
            assert!(
                !whole.contains(unstated),
                "case {case:?}: the body refusal discloses nothing of the request, got \
                 {unstated:?} in {whole}"
            );
        }
    }
}

/// RULE 1, the other half: a constraint broken OUTSIDE that document, on the same operation,
/// is the service's own modelled refusal naming the member — so the subtree decides which
/// layer answers, not the class — and so is the document's own ABSENCE, which is a rule about
/// the member rather than about a value inside it.
#[tokio::test]
async fn a_value_outside_that_document_keeps_the_services_own_refusal() {
    let router = router();

    let configuration = json!({MANUAL_SEARCH_CONFIGURATION: {"locale": "en_US"}});

    // (case, the uri, the body, the member path the clause names)
    let rows: Vec<(&str, String, Value, &str)> = vec![
        (
            "the create's own name outside the Name pattern",
            create_uri(),
            json!({
                "name": "@@@",
                "type": AGENT_TYPE_MANUAL_SEARCH,
                "visibilityStatus": "SAVED",
                "configuration": configuration.clone(),
            }),
            "name",
        ),
        (
            // A member of this route's PATH is not one of these rows: the route addresses a
            // resource inside the assistant, so a label that is no identifier of this service
            // is answered by the front-door authorization ahead of the service
            // (`src/service/nested_route.rs`), which the `nested_route_authorization` suite
            // states the whole rule for. What this row would have shown — that the subtree
            // rather than the class decides which layer answers — the rows around it show on
            // the members the service itself still refuses.
            "the configuration document left out altogether",
            create_uri(),
            json!({
                "name": "configuration-absent",
                "type": AGENT_TYPE_MANUAL_SEARCH,
                "visibilityStatus": "SAVED",
            }),
            "configuration",
        ),
    ];

    for (case, uri, body, member) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert!(
            message.starts_with("1 validation error detected: ")
                && message.contains(&format!("at '{member}'")),
            "case {case:?}: expected the service's clause naming {member:?}, got {message:?}"
        );
    }
}

/// RULE 2: the version listing answers a token it cannot resume with by status and shape
/// alone, whatever form that token takes — and resumes the token it issued itself.
#[tokio::test]
async fn the_version_listing_states_no_sentence_for_a_token_it_cannot_resume() {
    let router = router();

    // The assistant and the agent the versions are listed under, both created here so the
    // listing reaches its paging rather than a missing resource.
    let (_, _, _, assistant) = call(
        &router,
        "POST",
        "/assistants",
        Some(&json!({"name": "paging-assistant", "type": "AGENT"})),
    )
    .await;
    let assistant_id = assistant
        .pointer("/assistant/assistantId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (_, _, _, agent) = call(
        &router,
        "POST",
        &format!("/assistants/{assistant_id}/aiagents"),
        Some(&json!({
            "name": "paging-agent",
            "type": AGENT_TYPE_MANUAL_SEARCH,
            "visibilityStatus": "SAVED",
            "configuration": {MANUAL_SEARCH_CONFIGURATION: {"locale": "en_US"}},
        })),
    )
    .await;
    let agent_id = agent
        .pointer("/aiAgent/aiAgentId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let versions = format!("/assistants/{assistant_id}/aiagents/{agent_id}/versions");

    // Two versions, so the listing has a sequence to page and a token to hand back.
    for _ in 0..2 {
        let (status, code, _, parsed) = call(&router, "POST", &versions, Some(&json!({}))).await;
        assert_eq!(
            (status, code.as_str()),
            (200, ""),
            "case \"the publish the paging rows are stated against\": expected HTTP 200, got \
             {status} {code:?} ({parsed})"
        );
    }

    // The token this listing issued itself, which it must resume.
    let (status, _, _, first_page) = call(&router, "GET", &format!("{versions}?maxResults=1"), None).await;
    let issued = first_page
        .pointer("/nextToken")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        status == 200 && !issued.is_empty(),
        "case \"the first page of the version listing\": expected a continuation token, got \
         {status} ({first_page})"
    );

    // The token of ANOTHER sequence: the listing of this assistant's agents issues one of its
    // own, which names no position in the version sequence.
    let (_, _, _, agents_page) = call(
        &router,
        "GET",
        &format!("/assistants/{assistant_id}/aiagents?maxResults=1"),
        None,
    )
    .await;
    let other_sequence = agents_page
        .pointer("/nextToken")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // The rows differ in the FORM of a token no page of this listing ever issued: plain text,
    // text that happens to be hexadecimal (the form an issued token is rendered in), base64 of
    // a sentence, a single character — and a token another sequence of this endpoint issued,
    // where one exists.
    let mut unresumable: Vec<(String, String)> = vec![
        ("a one-character token".to_string(), "x".to_string()),
        (
            "a sentence".to_string(),
            "versions-page-that-was-never-served".to_string(),
        ),
        (
            "hexadecimal a caller wrote".to_string(),
            "6162636465666768".to_string(),
        ),
        (
            "base64 a caller wrote".to_string(),
            "dmVyc2lvbnMtcGFnZS10aGF0LXdhcy1uZXZlci1zZXJ2ZWQ=".to_string(),
        ),
    ];
    if !other_sequence.is_empty() {
        unresumable.push((
            "a token the agent listing of the same assistant issued".to_string(),
            other_sequence,
        ));
    }

    for (case, token) in unresumable {
        let (status, code, message, parsed) =
            call(&router, "GET", &format!("{versions}?nextToken={token}"), None).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?} rather than a page, got {status} \
             {code:?} ({parsed})"
        );
        assert_eq!(
            message, "",
            "case {case:?}: this refusal states no sentence, got {message:?}"
        );
        assert!(
            parsed
                .as_object()
                .is_some_and(serde_json::Map::is_empty),
            "case {case:?}: expected a body carrying nothing at all, got {parsed}"
        );
    }

    // The other half: the token this listing issued resumes it, so the refusals above are
    // about the token and not about the listing.
    let (status, code, _, resumed) = call(
        &router,
        "GET",
        &format!("{versions}?maxResults=1&nextToken={issued}"),
        None,
    )
    .await;
    let resumed_numbers: Vec<i64> = resumed
        .pointer("/aiAgentVersionSummaries")
        .and_then(Value::as_array)
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary.pointer("/versionNumber").and_then(Value::as_i64))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, code.as_str(), resumed_numbers.as_slice()),
        (200, "", [2].as_slice()),
        "case \"the token this listing issued\": expected the second version, got {resumed}"
    );
}

/// RULE 3: a `nextToken` past its `@length` maximum is the service's own constraint refusal,
/// whose clause quotes the token as the request carried it, whole.
#[tokio::test]
async fn an_over_long_next_token_is_quoted_whole_in_the_services_clause() {
    let router = router();

    // The rows differ in how far past the maximum the token is: one character, and many times
    // over.
    for (case, len) in [
        ("one character past the NextToken maximum", NEXT_TOKEN_MAX + 1),
        ("many times past it", NEXT_TOKEN_MAX * 3),
    ] {
        let token = filler('t', len);
        let (status, code, message, parsed) = call(
            &router,
            "GET",
            &format!("/assistants/{ID}/aiagents/{ID}/versions?nextToken={token}"),
            None,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert_eq!(
            message,
            format!(
                "1 validation error detected: Value '{token}' at 'nextToken' failed to satisfy \
                 constraint: Member must have length less than or equal to {NEXT_TOKEN_MAX}"
            ),
            "case {case:?}: expected the clause quoting the whole token, got a message of {} \
             characters",
            message.chars().count()
        );
    }
}
