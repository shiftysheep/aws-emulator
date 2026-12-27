// SPDX-License-Identifier: CC0-1.0

//! What a refused harness invocation ANSWERS: the body it carries and the sentence it states.
//!
//! THREE RULES, each pinned over a set of inputs rather than over one recorded request:
//!
//! 1. A violation of a modelled constraint on a member the request carries OUTSIDE its
//!    payload — one bound to the URI, the query string or a header — is answered with
//!    `message` ALONE. `reason` classifies which request MEMBER failed its constraints and
//!    `fieldList` names those members (`ValidationExceptionReason` = CannotParse |
//!    FieldValidationFailed | IdempotentParameterMismatchException | EventInOtherSession |
//!    ResourceConflict, source: `smithy_query(query="shape",
//!    shape="ValidationException,ValidationExceptionReason")`), and the request line is
//!    judged in front of the service, which answers every constraint it measures there with
//!    the sentence and nothing beside it. A member of the PAYLOAD at fault is still
//!    classified, which is the other half of the rule.
//! 2. The `harnessArn` a harness invocation is ADDRESSED BY is an identifier whose surface
//!    words a value outside the form its member declares as one fixed sentence of its own,
//!    naming neither the value nor the expression (the member declares `@pattern
//!    ^arn:([^:]+)?:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:harness/[a-zA-Z][a-zA-Z0-9_]{0,39}-\
//!    [a-zA-Z0-9]{10}$`, source: `smithy_query(query="operation",
//!    operation="InvokeHarness")`).
//! 3. An invocation that resolves NO harness is refused with this surface's fixed not-found
//!    sentence — the same one for a harness that was never created, for a qualifier naming no
//!    endpoint on an existing one, and for an ARN of another account — which carries no part
//!    of the request at all.
//! 4. WHICH HALF of a clause a refusal states is a fact about the member whose surface states
//!    it: the `qualifier` naming the endpoint states the value the request sent, while the
//!    `@length` bounds of the same operation name the member and the bound alone.
//!
//! The rows span what each rule generalises over: which member is at fault, which binding
//! carries it (query parameter, header, payload), which constraint it broke (a `@pattern`, a
//! `@length` minimum, a `@length` maximum, a `@required` member, an enumerated value) and how
//! the value misses the form. The far side of every rule is asserted too: a well-formed ARN
//! reaches resolution, and a request everything admits is served a turn.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, over the two components one invocation spans: the AgentCore control plane holds the
//! harness and this plane serves the invocation.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use crate::harness_lambda_hooks::{create_harness, label, router, send, EVENT_STREAM};

/// The modelled error code a refused value is answered with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled error code a call addressing no harness is answered with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The `ValidationExceptionReason` a member of the PAYLOAD at fault is classified by.
const FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// The sentence this surface states for an ARN outside the form `harnessArn` declares.
const INVALID_HARNESS_ARN: &str = "Invalid harness ARN format.";

/// A `runtimeSessionId` every case that is not about that member carries: inside the
/// `@length(33..100)` the member declares and inside the `@pattern` its target shape does.
const SESSION_ID: &str = "harness-refusal-session-00000000001";

/// The bounds `InvokeHarnessRequest` declares on the members that arrive on headers (source:
/// `smithy_query(query="operation", operation="InvokeHarness")`).
const MAX_SESSION_ID: usize = 100;
/// See [`MAX_SESSION_ID`]: the member's own minimum, narrower than its target shape's.
const MIN_SESSION_ID: usize = 33;
/// See [`MAX_SESSION_ID`].
const MAX_TRACE_PARENT: usize = 1024;
/// See [`MAX_SESSION_ID`].
const MAX_TRACE_STATE: usize = 512;
/// See [`MAX_SESSION_ID`].
const MAX_TRACE_ID: usize = 1024;
/// See [`MAX_SESSION_ID`].
const MAX_BAGGAGE: usize = 8192;

/// The characters `HarnessEndpointName` admits AFTER the letter it opens on (`@pattern
/// ^[a-zA-Z][a-zA-Z0-9_]{0,47}$`, source: `smithy_query(query="shape",
/// shape="HarnessEndpointName")`), so a value of one more than this is past the form.
const MAX_QUALIFIER: usize = 48;

/// A conversation every case carries, so nothing in the body is ever what is at fault.
fn conversation() -> Value {
    json!({"messages": [{"role": "user", "content": [{"text": "what is 2 + 2?"}]}]})
}

/// `InvokeHarness` addressed at `query` (the query string after `/harnesses/invoke?`) and
/// carrying `headers`, answering the status, the media type and the body as they arrived.
async fn invoke(
    router: &MultiServiceRouter,
    query: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> (u16, String, Vec<u8>) {
    send(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/harnesses/invoke?{query}"),
        headers,
        Some(body),
    )
    .await
}

/// The refusal body as JSON.
fn refusal(case: &str, body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: expected a JSON refusal body, got {:?} ({error})",
            String::from_utf8_lossy(body)
        )
    })
}

/// The members the body carries beside the JSON error envelope's own `__type`
/// discriminator, in the order they arrived.
fn carried_members(body: &Value) -> Vec<String> {
    body.as_object()
        .map(|members| {
            members
                .keys()
                .filter(|name| name.as_str() != "__type")
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The `message` the body states.
fn message_of(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The modelled error code the refusal names.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A well-formed harness ARN of `account` naming `name`, which the member's expression
/// admits: a letter, then letters, digits and underscores, then a hyphen and ten
/// alphanumerics.
fn harness_arn(account: &str, name: &str) -> String {
    format!("arn:aws:bedrock-agentcore:us-west-2:{account}:harness/{name}-0123456789")
}

/// RULE 2: an ARN outside the form `harnessArn` declares is refused with this surface's own
/// fixed sentence, carrying `message` alone — and a well-formed one reaches resolution
/// instead, so the sentence is about the FORM and not about the operation.
#[tokio::test]
async fn a_harness_arn_outside_the_form_its_member_declares_states_one_fixed_sentence() {
    let router = router();

    // The ways a value misses the whole-value expression: no ARN at all, another service,
    // another resource type, an account that is not twelve digits, a name with no
    // ten-character suffix, a name opening on a digit, a region in the wrong case, and a name
    // one character past the forty the expression admits.
    let malformed: Vec<(&str, String)> = vec![
        ("no ARN at all", "not-an-arn".to_string()),
        (
            "an ARN of another service",
            "arn:aws:bedrock:us-west-2:000000000000:harness/probe_name-0123456789".to_string(),
        ),
        (
            "an ARN naming another resource type",
            "arn:aws:bedrock-agentcore:us-west-2:000000000000:runtime/probe_name-0123456789"
                .to_string(),
        ),
        (
            "an account that is not twelve digits",
            "arn:aws:bedrock-agentcore:us-west-2:12345:harness/probe_name-0123456789".to_string(),
        ),
        (
            "a name with no ten-character suffix",
            "arn:aws:bedrock-agentcore:us-west-2:000000000000:harness/probe_name".to_string(),
        ),
        (
            "a name opening on a digit",
            "arn:aws:bedrock-agentcore:us-west-2:000000000000:harness/0probe-0123456789"
                .to_string(),
        ),
        (
            "a region in the wrong case",
            "arn:aws:bedrock-agentcore:US-WEST-2:000000000000:harness/probe_name-0123456789"
                .to_string(),
        ),
        (
            "a name one character past the forty the expression admits",
            harness_arn("000000000000", &"n".repeat(41)),
        ),
    ];

    for (case, arn) in malformed {
        let (status, media, body) = invoke(
            &router,
            &format!("harnessArn={}", label(&arn)),
            &[("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
            conversation(),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} ({media:?}) with {:?}",
            String::from_utf8_lossy(&body)
        );
        let refused = refusal(case, &body);
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {refused:?}"
        );
        assert_eq!(
            message_of(&refused),
            INVALID_HARNESS_ARN,
            "case {case:?}: expected the surface's fixed sentence, got {refused:?}"
        );
        assert_eq!(
            carried_members(&refused),
            vec!["message".to_string()],
            "case {case:?}: a member of the request line at fault carries the message alone, \
             got {refused:?}"
        );
    }

    // The far side: an ARN the expression DOES admit is read, so the answer is about the
    // harness it names rather than about the value's form.
    let (status, _, body) = invoke(
        &router,
        &format!("harnessArn={}", label(&harness_arn("000000000000", "probe_name"))),
        &[("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
        conversation(),
    )
    .await;
    let refused = refusal("a well-formed ARN naming no harness", &body);
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (404, RESOURCE_NOT_FOUND),
        "a well-formed ARN must reach resolution, got {status} with {refused:?}"
    );
}

/// RULE 3: an invocation that resolves no harness states the surface's FIXED not-found
/// sentence, which carries no part of the request.
#[tokio::test]
async fn a_harness_that_does_not_resolve_is_refused_with_one_fixed_sentence() {
    let router = router();
    let created = create_harness(&router, "refusalprobe", json!([]), None).await;

    // (case, the query the invocation is addressed by, the request values the sentence must
    //  not disclose)
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "a harness that was never created",
            format!("harnessArn={}", label(&harness_arn("000000000000", "ghost_name"))),
            vec![harness_arn("000000000000", "ghost_name"), "ghost_name".to_string()],
        ),
        (
            "a qualifier naming no endpoint on a harness that exists",
            format!("harnessArn={}&qualifier=nosuchendpoint", label(&created)),
            vec![created.clone(), "nosuchendpoint".to_string()],
        ),
        (
            "a well-formed ARN of another account",
            format!("harnessArn={}", label(&harness_arn("210987654321", "other_name"))),
            vec![
                harness_arn("210987654321", "other_name"),
                "210987654321".to_string(),
            ],
        ),
    ];

    for (case, query, withheld) in rows {
        let (status, media, body) = invoke(
            &router,
            &query,
            &[("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
            conversation(),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} ({media:?}) with {:?}",
            String::from_utf8_lossy(&body)
        );
        let refused = refusal(case, &body);
        assert_eq!(
            error_code(&refused),
            RESOURCE_NOT_FOUND,
            "case {case:?}: expected {RESOURCE_NOT_FOUND}, got {refused:?}"
        );
        assert_eq!(
            message_of(&refused),
            agentcore::state::HARNESS_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the surface's fixed sentence, got {refused:?}"
        );
        for value in withheld {
            assert!(
                !message_of(&refused).contains(&value),
                "case {case:?}: the sentence must disclose no part of the request, got {:?} \
                 naming {value:?}",
                message_of(&refused)
            );
        }
    }

    // The far side: the harness that WAS created is served a turn through the same route.
    let (status, media, body) = invoke(
        &router,
        &format!("harnessArn={}", label(&created)),
        &[("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
        conversation(),
    )
    .await;
    assert_eq!(
        (status, media.as_str()),
        (200, EVENT_STREAM),
        "the harness that exists must be served a turn, got {status} ({media:?}) with {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// RULE 1: a violation of a modelled constraint on a member the request carries outside its
/// payload answers with `message` alone, whichever member and whichever constraint.
#[tokio::test]
async fn a_refusal_of_a_request_line_member_carries_the_message_alone() {
    let router = router();
    let created = create_harness(&router, "requestlineprobe", json!([]), None).await;
    let addressed = format!("harnessArn={}", label(&created));

    let long_session = "a".repeat(MAX_SESSION_ID + 1);
    let short_session = "a".repeat(MIN_SESSION_ID - 1);
    let long_trace_parent = "a".repeat(MAX_TRACE_PARENT + 1);
    let long_trace_state = "a".repeat(MAX_TRACE_STATE + 1);
    let long_trace_id = "a".repeat(MAX_TRACE_ID + 1);
    let long_baggage = "a".repeat(MAX_BAGGAGE + 1);
    // One character past the forty-eight `HarnessEndpointName` admits after its first.
    let long_qualifier = format!("q{}", "u".repeat(MAX_QUALIFIER));

    // (case, the query, the headers, the clause the message must state)
    type Row<'a> = (&'a str, String, Vec<(&'a str, &'a str)>, String);
    let rows: Vec<Row<'_>> = vec![
        (
            "a session id one character past its maximum",
            addressed.clone(),
            vec![(
                "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id",
                long_session.as_str(),
            )],
            format!(
                "Value at 'runtimeSessionId' failed to satisfy constraint: Member must have \
                 length less than or equal to {MAX_SESSION_ID}"
            ),
        ),
        (
            "a session id one character below the minimum the member declares",
            addressed.clone(),
            vec![(
                "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id",
                short_session.as_str(),
            )],
            format!(
                "Value at 'runtimeSessionId' failed to satisfy constraint: Member must have \
                 length greater than or equal to {MIN_SESSION_ID}"
            ),
        ),
        (
            "a traceparent one character past its maximum",
            addressed.clone(),
            vec![
                ("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID),
                ("traceparent", long_trace_parent.as_str()),
            ],
            format!(
                "Value at 'traceParent' failed to satisfy constraint: Member must have length \
                 less than or equal to {MAX_TRACE_PARENT}"
            ),
        ),
        (
            "a tracestate one character past its maximum",
            addressed.clone(),
            vec![
                ("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID),
                ("tracestate", long_trace_state.as_str()),
            ],
            format!(
                "Value at 'traceState' failed to satisfy constraint: Member must have length \
                 less than or equal to {MAX_TRACE_STATE}"
            ),
        ),
        (
            "a trace id one character past its maximum",
            addressed.clone(),
            vec![
                ("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID),
                ("X-Amzn-Trace-Id", long_trace_id.as_str()),
            ],
            format!(
                "Value at 'traceId' failed to satisfy constraint: Member must have length less \
                 than or equal to {MAX_TRACE_ID}"
            ),
        ),
        (
            "a baggage header one character past its maximum",
            addressed.clone(),
            vec![
                ("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID),
                ("baggage", long_baggage.as_str()),
            ],
            format!(
                "Value at 'baggage' failed to satisfy constraint: Member must have length less \
                 than or equal to {MAX_BAGGAGE}"
            ),
        ),
        (
            "a qualifier opening on a digit",
            format!("{addressed}&qualifier=9endpoint"),
            vec![("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
            "Value '9endpoint' at 'qualifier' failed to satisfy constraint: Member must \
             satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}"
                .to_string(),
        ),
        (
            "a qualifier one character past the forty-eight its expression admits",
            format!("{addressed}&qualifier={long_qualifier}"),
            vec![("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
            format!(
                "Value '{long_qualifier}' at 'qualifier' failed to satisfy constraint: Member \
                 must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{{0,47}}"
            ),
        ),
        (
            "a qualifier carrying a character its expression does not admit",
            format!("{addressed}&qualifier=1-not-an-endpoint-name"),
            vec![("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
            // This member's surface STATES the value the request sent, while the length
            // bounds above withhold it: which half of the clause a refusal carries is a fact
            // about the member, and the body it travels in is the same either way.
            "Value '1-not-an-endpoint-name' at 'qualifier' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}"
                .to_string(),
        ),
    ];

    for (case, query, headers, clause) in rows {
        let (status, media, body) = invoke(&router, &query, &headers, conversation()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} ({media:?}) with {:?}",
            String::from_utf8_lossy(&body)
        );
        let refused = refusal(case, &body);
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {refused:?}"
        );
        assert!(
            message_of(&refused).contains(&clause),
            "case {case:?}: expected the clause {clause:?}, got {:?}",
            message_of(&refused)
        );
        assert_eq!(
            carried_members(&refused),
            vec!["message".to_string()],
            "case {case:?}: a member of the request line at fault carries the message alone, \
             got {refused:?}"
        );
    }
}

/// The other half of RULE 1: a member of the PAYLOAD at fault is still classified, so the
/// same status and code carry `reason` where what the service itself read is what broke.
#[tokio::test]
async fn a_refusal_of_a_payload_member_still_classifies_it() {
    let router = router();
    let created = create_harness(&router, "payloadprobe", json!([]), None).await;

    // Rows differ along the class of the member-level failure the payload carries: a
    // `@required` member of the request, a `@required` member of one message, and a role
    // outside the two values `HarnessConversationRole` declares (source:
    // `smithy_query(query="shape", shape="HarnessMessage,HarnessConversationRole")`).
    let rows: Vec<(&str, Value)> = vec![
        ("a request carrying no messages at all", json!({})),
        (
            "a message carrying no content",
            json!({"messages": [{"role": "user"}]}),
        ),
        (
            "a message carrying no role",
            json!({"messages": [{"content": [{"text": "hello"}]}]}),
        ),
        (
            "a role outside the values the enum declares",
            json!({"messages": [{"role": "system", "content": [{"text": "hello"}]}]}),
        ),
    ];

    for (case, body) in rows {
        let (status, media, answered) = invoke(
            &router,
            &format!("harnessArn={}", label(&created)),
            &[("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION_ID)],
            body,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} ({media:?}) with {:?}",
            String::from_utf8_lossy(&answered)
        );
        let refused = refusal(case, &answered);
        assert_eq!(
            error_code(&refused),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {refused:?}"
        );
        assert_eq!(
            refused.get("reason").and_then(Value::as_str),
            Some(FIELD_VALIDATION_FAILED),
            "case {case:?}: a member of the payload at fault is classified, got {refused:?}"
        );
    }
}
