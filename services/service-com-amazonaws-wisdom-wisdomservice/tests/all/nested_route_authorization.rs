// SPDX-License-Identifier: CC0-1.0

//! How this endpoint answers a request whose URI path addresses a resource INSIDE another
//! resource but carries a segment that is no identifier of this service.
//!
//! RULE: the front door authorizes the call against the resource its path names before any
//! member-level constraint is evaluated. On a route that addresses something inside a
//! resource — a sub-collection of one, a sub-resource, or an action on one — the identifiers
//! the path carries are what that authorization resolves, so a segment outside the form the
//! model declares for it names no resource to authorize: the answer is HTTP 401 with the bare
//! `{"message":"Unauthorized"}` body and a code no operation of this model declares, before
//! the modelled label constraint is reached.
//!
//! The rows differ along what the rule generalises over: the resource FAMILY the route
//! addresses (assistant association, session, quick response, import job, content), the SHAPE
//! of the route (a sub-collection, a sub-resource, an action one segment deeper, an action two
//! deeper), WHICH label the request spoils (the parent's or the child's), the METHOD, and the
//! FORM of the rejected segment (a word, the same word in another case, a uuid one hex digit
//! short, one hex digit long, a uuid in upper case, an ARN of another service).
//!
//! The controls pin the other side of the rule: a route that addresses a TOP-LEVEL resource —
//! the item of a collection this endpoint publishes at its root, and the tagging surface that
//! addresses any resource by its whole ARN — is nested in nothing, so the same forms are
//! judged by the operation's own input validation and answered with the modelled
//! `ValidationException` and AWS's constraint-violation sentence; a nested route carrying
//! well-formed identifiers is authorized and answered by the handler; and a nested route whose
//! BODY is invalid too is still refused for authorization, which is what makes that decision
//! the earlier one.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts,
//! using the harness `content_api_refusals` already drives this endpoint with.

use serde_json::json;

use super::content_api_refusals::{label, Emulator, Reply};

/// The region every request of this suite is signed for, as the harness signs them.
const REGION: &str = "us-west-2";

/// An identifier of the form every id label of this model declares, which no create mints.
const ABSENT_UUID: &str = "00000000-0000-0000-0000-000000000000";

/// What the front door answers a call it has no resource to authorize: the status, the code
/// in the header a restJson1 client resolves an error shape from (a shape no operation of
/// this model declares, which is what tells a client the service did not answer), and the one
/// fixed sentence. Written out rather than imported so the assertions pin the wire text.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_CODE: &str = "UnauthorizedException";
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The modelled error this endpoint refuses input with, and the opening of AWS's
/// constraint-violation sentence.
const VALIDATION: &str = "ValidationException";
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// Every form of segment the identifier grammar turns away, each a case name and a value.
/// `{id}` stands for a well-formed identifier the row fills in, so a form can be built around
/// one.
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
    // The body carries NOTHING else: no member of the request travels back, and no modelled
    // constraint clause either.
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

    // (case, method, the path the row builds from the spoiled segment, a body where the
    // operation takes one). `{spoiled}` is the segment each form fills in.
    type Row = (&'static str, &'static str, fn(&str) -> String, Option<bool>);
    let rows: Vec<Row> = vec![
        (
            "CreateAssistantAssociation with a spoiled assistantId (a sub-collection)",
            "POST",
            |spoiled| format!("/assistants/{}/associations", label(spoiled)),
            Some(true),
        ),
        (
            "ListAssistantAssociations with a spoiled assistantId",
            "GET",
            |spoiled| format!("/assistants/{}/associations", label(spoiled)),
            None,
        ),
        (
            "GetAssistantAssociation with a spoiled assistantAssociationId (the child)",
            "GET",
            |spoiled| {
                format!(
                    "/assistants/{ABSENT_UUID}/associations/{}",
                    label(spoiled)
                )
            },
            None,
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
            None,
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
            None,
        ),
        (
            "GetImportJob with a spoiled importJobId",
            "GET",
            |spoiled| {
                format!(
                    "/knowledgeBases/{ABSENT_UUID}/importJobs/{}",
                    label(spoiled)
                )
            },
            None,
        ),
        (
            "GetContent with a spoiled contentId",
            "GET",
            |spoiled| {
                format!("/knowledgeBases/{ABSENT_UUID}/contents/{}", label(spoiled))
            },
            None,
        ),
        (
            "GetContentSummary with a spoiled contentId, one segment deeper",
            "GET",
            |spoiled| {
                format!(
                    "/knowledgeBases/{ABSENT_UUID}/contents/{}/summary",
                    label(spoiled)
                )
            },
            None,
        ),
        (
            "GetRecommendations with a spoiled sessionId, two segments deeper",
            "GET",
            |spoiled| {
                format!(
                    "/assistants/{ABSENT_UUID}/sessions/{}/recommendations",
                    label(spoiled)
                )
            },
            None,
        ),
        (
            "QueryAssistant with a spoiled assistantId (an action on the resource)",
            "POST",
            |spoiled| format!("/assistants/{}/query", label(spoiled)),
            Some(true),
        ),
        (
            "StartContentUpload with a spoiled knowledgeBaseId",
            "POST",
            |spoiled| format!("/knowledgeBases/{}/upload", label(spoiled)),
            Some(true),
        ),
    ];

    for (operation, method, path_of, takes_a_body) in rows {
        for (form, spoiled) in off_grammar_forms() {
            let case = format!("{operation} \u{2014} {form}");
            let body = takes_a_body.map(|_| json!({}));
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

    // The routes that address a TOP-LEVEL resource: the item of a collection published at the
    // root, and the tagging surface, which addresses any resource by its whole ARN. Each is
    // nested in nothing, so its label is judged by the operation's own input validation.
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
            "DeleteAssistant",
            "DELETE",
            |spoiled| format!("/assistants/{}", label(spoiled)),
            "assistantId",
        ),
        (
            "GetKnowledgeBase",
            "GET",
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
async fn a_nested_route_carrying_identifiers_is_authorized_and_answered_by_the_handler() {
    let emulator = Emulator::new();
    let (knowledge_base, _) = emulator.knowledge_base("authorized-kb", "CUSTOM").await;
    let (quick_responses, _) = emulator
        .knowledge_base("authorized-quick-responses", "QUICK_RESPONSES")
        .await;

    // Well-formed identifiers naming nothing: the route IS authorized, so the handler answers
    // the resource it cannot find. The 401 above is therefore about the FORM of the segment
    // and not about whether the resource exists.
    let rows: Vec<(&str, &str, String, u16, &str)> = vec![
        (
            "DeleteQuickResponse with a well-formed id this knowledge base does not hold",
            "DELETE",
            format!("/knowledgeBases/{quick_responses}/quickResponses/{ABSENT_UUID}"),
            404,
            "ResourceNotFoundException",
        ),
        (
            "GetContent with a well-formed id this knowledge base does not hold",
            "GET",
            format!("/knowledgeBases/{knowledge_base}/contents/{ABSENT_UUID}"),
            404,
            "ResourceNotFoundException",
        ),
        (
            // Still scaffolded, which is the point: the route was authorized, so the request
            // reached the operation rather than the door.
            "GetImportJob with a well-formed id this knowledge base does not hold",
            "GET",
            format!("/knowledgeBases/{knowledge_base}/importJobs/{ABSENT_UUID}"),
            501,
            "NotImplemented",
        ),
        (
            "ListAssistantAssociations under an assistant this account does not hold",
            "GET",
            format!("/assistants/{ABSENT_UUID}/associations"),
            404,
            "ResourceNotFoundException",
        ),
    ];

    for (case, method, path, expected_status, expected_code) in rows {
        let reply = emulator.send(method, &path, None).await;
        assert_eq!(
            (reply.status, reply.code().as_str()),
            (expected_status, expected_code),
            "case {case:?}: expected HTTP {expected_status} {expected_code}, got {} {:?} with {}",
            reply.status,
            reply.code(),
            reply.body
        );
    }

    // And an ARN of this account for a resource it does not hold is an identifier too: it
    // satisfies the form the model declares, so it is authorized and resolved rather than
    // refused by the door.
    let arn = format!(
        "arn:aws:wisdom:{REGION}:{account}:knowledge-base/{ABSENT_UUID}",
        account = engine::EMULATOR_ACCOUNT_ID
    );
    let reply = emulator
        .send(
            "DELETE",
            &format!(
                "/knowledgeBases/{}/quickResponses/{ABSENT_UUID}",
                label(&arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        (reply.status, reply.code().as_str()),
        (404, "ResourceNotFoundException"),
        "case \"an ARN of this account naming no knowledge base\": expected HTTP 404 \
         ResourceNotFoundException, got {} {:?} with {}",
        reply.status,
        reply.code(),
        reply.body
    );
}

#[tokio::test]
async fn the_authorization_decision_precedes_the_requests_own_input_validation() {
    let emulator = Emulator::new();

    // The same request refused for authorization carries a body the model refuses as well —
    // an absent `@required` member and a value outside an enumerated type's set. The answer
    // does not depend on which of the two faults it carries, so a caller refused for
    // permissions is never told its input is malformed instead.
    let reply = emulator
        .send(
            "POST",
            &format!("/assistants/{}/associations", label("not-an-id")),
            Some(json!({ "associationType": "NOT_AN_ASSOCIATION_TYPE" })),
        )
        .await;
    assert_unauthorized("a spoiled assistantId with a body the model refuses too", &reply);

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
