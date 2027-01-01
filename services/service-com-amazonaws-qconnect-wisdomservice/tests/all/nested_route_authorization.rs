// SPDX-License-Identifier: CC0-1.0

//! How this endpoint answers a request whose URI path addresses a resource INSIDE another
//! resource but carries a segment that is no identifier of this service.
//!
//! RULE: the front door authorizes the call against the resource its path names before any
//! member-level constraint is evaluated. On a route that addresses something inside a
//! resource — a sub-collection of one, a sub-resource, or an action on one — the identifiers
//! the path carries are what that authorization resolves, so a segment outside the form the
//! model declares for it names no resource to authorize: the answer is HTTP 401 with the bare
//! `{"message":"Unauthorized"}` body, before the modelled label constraint is reached.
//!
//! The rows differ along what the rule generalises over: the resource FAMILY the route
//! addresses (assistant association, quick response, content, AI agent, message template), the
//! SHAPE of the route (a sub-collection, a sub-resource, an action one segment deeper), WHICH
//! label the request spoils (the parent's or the child's), the METHOD, and the FORM of the
//! rejected segment.
//!
//! The controls pin the other side of the rule: a route that addresses a TOP-LEVEL resource —
//! the item of a collection published at the root, and the tagging surface that addresses any
//! resource by its whole ARN — is nested in nothing, so the same forms are judged by the
//! operation's own input validation and answered with the modelled `ValidationException`; a
//! nested route carrying well-formed identifiers is authorized and reaches the operation; and
//! a nested route whose BODY is invalid too is still refused for authorization.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts,
//! using the harness `content_constraint_refusals` already drives this endpoint with.

use serde_json::json;

use super::content_constraint_refusals::{Emulator, Reply, REGION, VALIDATION};
use super::resource_tags::label;

/// An identifier of the form every id label of this model declares, which no create mints.
const ABSENT_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// What the front door answers a call it has no resource to authorize: the status, the code
/// in the header a restJson1 client resolves an error shape from, and the one fixed sentence.
/// Written out rather than imported so the assertions pin the wire text.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_CODE: &str = "UnauthorizedException";
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The opening of AWS's constraint-violation sentence, which the modelled refusal states.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// Every form of segment the identifier grammar turns away, each a case name and a value.
fn off_grammar_forms() -> Vec<(&'static str, String)> {
    vec![
        ("a word that is no identifier", "NOT-AN-ID".to_string()),
        ("the same word in lower case", "not-an-id".to_string()),
        (
            "a uuid one hex digit short",
            "0000000-0000-0000-0000-000000000000".to_string(),
        ),
        (
            // The form the recorded requests carried.
            "a uuid one hex digit long",
            "00000000-0000-0000-0000-0000000000000".to_string(),
        ),
        (
            "a uuid in upper case",
            "AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA".to_string(),
        ),
        (
            "an ARN of another service",
            format!("arn:aws:connect:{REGION}:000000000000:assistant/{ABSENT_UUID}"),
        ),
    ]
}

/// Assert that `reply` is the front door's refusal and nothing else.
fn assert_unauthorized(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, UNAUTHORIZED_STATUS,
        "case {case:?}: expected HTTP {UNAUTHORIZED_STATUS}, got {} with {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.code(),
        UNAUTHORIZED_CODE,
        "case {case:?}: expected the code that layer names, got {}",
        reply.body
    );
    assert_eq!(
        reply.message(),
        UNAUTHORIZED_MESSAGE,
        "case {case:?}: expected the one fixed sentence, got {}",
        reply.body
    );
    assert_eq!(
        reply.body.as_object().map(serde_json::Map::len),
        Some(1),
        "case {case:?}: the refusal states the sentence and nothing else, got {}",
        reply.body
    );
}

#[tokio::test]
async fn a_nested_route_whose_path_names_no_identifier_is_unauthorized() {
    let emulator = Emulator::new();

    // (case, method, the path the row builds from the spoiled segment, whether the operation
    // takes a body)
    type Row = (&'static str, &'static str, fn(&str) -> String, bool);
    let rows: Vec<Row> = vec![
        (
            "CreateAssistantAssociation with a spoiled assistantId (a sub-collection)",
            "POST",
            |spoiled| format!("/assistants/{}/associations", label(spoiled)),
            true,
        ),
        (
            "DeleteQuickResponse with a spoiled quickResponseId (a sub-resource)",
            "DELETE",
            |spoiled| {
                format!(
                    "/knowledgeBases/{ABSENT_UUID}/quickResponses/{}",
                    label(spoiled)
                )
            },
            false,
        ),
        (
            "DeleteQuickResponse with a spoiled knowledgeBaseId (its parent)",
            "DELETE",
            |spoiled| {
                format!(
                    "/knowledgeBases/{}/quickResponses/{ABSENT_UUID}",
                    label(spoiled)
                )
            },
            false,
        ),
        (
            "GetContent with a spoiled contentId",
            "GET",
            |spoiled| format!("/knowledgeBases/{ABSENT_UUID}/contents/{}", label(spoiled)),
            false,
        ),
        (
            "GetMessageTemplate with a spoiled messageTemplateId",
            "GET",
            |spoiled| {
                format!(
                    "/knowledgeBases/{ABSENT_UUID}/messageTemplates/{}",
                    label(spoiled)
                )
            },
            false,
        ),
        (
            "GetAIAgent with a spoiled aiAgentId",
            "GET",
            |spoiled| format!("/assistants/{ABSENT_UUID}/aiagents/{}", label(spoiled)),
            false,
        ),
        (
            "ListAIAgentVersions with a spoiled assistantId, two segments deeper",
            "GET",
            |spoiled| {
                format!(
                    "/assistants/{}/aiagents/{ABSENT_UUID}/versions",
                    label(spoiled)
                )
            },
            false,
        ),
        (
            "QueryAssistant with a spoiled assistantId (an action on the resource)",
            "POST",
            |spoiled| format!("/assistants/{}/query", label(spoiled)),
            true,
        ),
    ];

    for (operation, method, path_of, takes_a_body) in rows {
        for (form, spoiled) in off_grammar_forms() {
            let case = format!("{operation} \u{2014} {form}");
            let body = takes_a_body.then(|| json!({}));
            let reply = emulator.send(method, &path_of(&spoiled), body).await;
            assert_unauthorized(&case, &reply);
            assert_ne!(
                reply.code(),
                VALIDATION,
                "case {case:?}: the refusal is the front door's, not a modelled constraint \
                 violation, got {}",
                reply.body
            );
        }
    }
}

#[tokio::test]
async fn a_top_level_route_keeps_the_modelled_constraint_refusal() {
    let emulator = Emulator::new();

    // (case, method, path builder, the member the clause names)
    type Row = (&'static str, &'static str, fn(&str) -> String, &'static str);
    let rows: Vec<Row> = vec![
        (
            "GetAssistant",
            "GET",
            |spoiled| format!("/assistants/{}", label(spoiled)),
            "assistantId",
        ),
        (
            "DeleteKnowledgeBase",
            "DELETE",
            |spoiled| format!("/knowledgeBases/{}", label(spoiled)),
            "knowledgeBaseId",
        ),
        (
            "ListTagsForResource",
            "GET",
            |spoiled| format!("/tags/{}", label(spoiled)),
            "resourceArn",
        ),
    ];

    for (operation, method, path_of, member) in rows {
        for (form, spoiled) in off_grammar_forms() {
            let case = format!("{operation} \u{2014} {form}");
            let reply = emulator.send(method, &path_of(&spoiled), None).await;
            assert_eq!(
                (reply.status, reply.code().as_str()),
                (400, VALIDATION),
                "case {case:?}: expected HTTP 400 {VALIDATION}, got {} {:?} with {}",
                reply.status,
                reply.code(),
                reply.body
            );
            let message = reply.message();
            assert!(
                message.starts_with(ONE_VIOLATION) && message.contains(&format!("at '{member}'")),
                "case {case:?}: expected the constraint clause naming {member:?}, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_nested_route_carrying_identifiers_is_authorized_and_reaches_the_operation() {
    let emulator = Emulator::new();
    let quick_responses = emulator
        .knowledge_base("authorized-quick-responses", "QUICK_RESPONSES")
        .await;
    let custom = emulator.knowledge_base("authorized-custom", "CUSTOM").await;

    // Well-formed identifiers naming nothing: the route IS authorized, so the operation
    // answers the resource it cannot find. The 401 above is therefore about the FORM of the
    // segment and not about whether the resource exists.
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "DeleteQuickResponse with a well-formed id this knowledge base does not hold",
            "DELETE",
            format!("/knowledgeBases/{quick_responses}/quickResponses/{ABSENT_UUID}"),
        ),
        (
            "GetContent with a well-formed id this knowledge base does not hold",
            "GET",
            format!("/knowledgeBases/{custom}/contents/{ABSENT_UUID}"),
        ),
        (
            "ListAssistantAssociations under an assistant this account does not hold",
            "GET",
            format!("/assistants/{ABSENT_UUID}/associations"),
        ),
    ];

    for (case, method, path) in rows {
        let reply = emulator.send(method, &path, None).await;
        assert_eq!(
            (reply.status, reply.code().as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected HTTP 404 ResourceNotFoundException, got {} {:?} with {}",
            reply.status,
            reply.code(),
            reply.body
        );
    }
}

#[tokio::test]
async fn the_authorization_decision_precedes_the_requests_own_input_validation() {
    let emulator = Emulator::new();

    // The same request refused for authorization carries a body the model refuses as well —
    // a value outside an enumerated type's set. The answer does not depend on which of the two
    // faults it carries, so a caller refused for permissions is never told its input is
    // malformed instead.
    let reply = emulator
        .send(
            "POST",
            &format!("/assistants/{}/associations", label("not-an-id")),
            Some(json!({ "associationType": "NOT_AN_ASSOCIATION_TYPE" })),
        )
        .await;
    assert_unauthorized(
        "a spoiled assistantId with a body the model refuses too",
        &reply,
    );

    // And the control: the same body under an identifier the model admits is refused for the
    // body, by whichever layer this endpoint words that class with.
    let refused = emulator
        .send(
            "POST",
            &format!("/assistants/{ABSENT_UUID}/associations"),
            Some(json!({ "associationType": "NOT_AN_ASSOCIATION_TYPE" })),
        )
        .await;
    assert_eq!(
        refused.status, 400,
        "case \"an identifier the model admits with a body it refuses\": expected HTTP 400, \
         got {} with {}",
        refused.status, refused.body
    );
}
