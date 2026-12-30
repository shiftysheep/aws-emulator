// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the BOUNDS and PRECONDITIONS of the AgentCore memory WRITE surface —
//! `CreateEvent` and `IngestData`, the two calls that hand a memory container content — driven
//! over HTTP through the same router the emulator serves with.
//!
//! The rules under test, each holding for every request of the surface rather than for one
//! shape of request:
//!
//! 1. a request whose BODY passes what the endpoint reads is answered with the status alone
//!    (HTTP 413) and nothing that names an error shape, and the write never happens;
//! 2. the CONTENT an EVENT carries is counted over its json entries, each as the JSON text of
//!    the document it carries: one AT 100 KiB is served and one PAST it is refused with the
//!    modelled `ValidationException` and nothing is written, while a conversational entry is
//!    bounded by the character length its own member declares instead;
//! 3. the content a SUBMISSION carries is counted over EVERY payload item — a json entry as
//!    the JSON text of its document, a turn as its text's bytes plus a fixed per-item
//!    overhead — and over nothing else of the request: a submission inside that size is served
//!    whichever kind of item carries it, one REACHING it is refused with the size the service
//!    counted, and nothing of a refused submission is ingested;
//! 4. content SUBMITTED for long-term extraction goes to a memory that has a memory strategy:
//!    a container with none is refused until it gains one, and the same call is then served.
//!
//! The rows of each span what that rule generalises over: which of the two calls carries the
//! payload, which KIND of payload entry carries the size, whether one entry or several reach
//! the bound, and whether the container has a strategy when the call is made.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::{create_memory, label, FIXTURE_STRATEGY};

/// The container every case writes into, and the actor and session it writes for.
const MEMORY: &str = "bounds-memory-0123456789";
/// The container that holds NO memory strategy, which rule 3 is about.
const BARE_MEMORY: &str = "bare-memory-0123456789";
/// See [`MEMORY`].
const ACTOR: &str = "actor-1";

/// The emulator with this service on one shared engine, request authentication off so a test
/// signs nothing.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    create_memory(&engine, MEMORY);
    (router, engine)
}

/// Send one request and return its status, its parsed JSON body (`Value::Null` for an empty
/// body) and how many bytes of body the response carried.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value, usize) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.body().len();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed, answered)
}

/// `CreateEvent`: `POST /memories/{memoryId}/events` carrying `payload`.
async fn create_event(
    router: &MultiServiceRouter,
    memory: &str,
    session: &str,
    payload: Value,
) -> (u16, Value, usize) {
    send(
        router,
        "POST",
        &format!("/memories/{}/events", label(memory)),
        Some(json!({
            "actorId": ACTOR,
            "sessionId": session,
            "eventTimestamp": 1_700_000_000,
            "payload": payload,
        })),
    )
    .await
}

/// `IngestData`: `POST /memories/{memoryId}/ingest` carrying `payload`.
async fn ingest_data(
    router: &MultiServiceRouter,
    memory: &str,
    session: &str,
    payload: Value,
) -> (u16, Value, usize) {
    send(
        router,
        "POST",
        &format!("/memories/{}/ingest", label(memory)),
        Some(json!({
            "actorId": ACTOR,
            "sessionId": session,
            "contentTimestamp": 1_700_000_000,
            "source": {"inline": {"payload": payload}},
        })),
    )
    .await
}

/// How many events the container holds for a session, read back through `ListEvents`.
async fn events_in(router: &MultiServiceRouter, memory: &str, session: &str) -> usize {
    let (status, page, _) = send(
        router,
        "POST",
        &format!(
            "/memories/{}/actor/{}/sessions/{}",
            label(memory),
            label(ACTOR),
            label(session)
        ),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListEvents, got {status} with {page:?}"
    );
    page["events"].as_array().map_or(0, Vec::len)
}

/// One `json` payload entry whose content is a string of `characters` characters.
fn json_entry(characters: usize) -> Value {
    json!({"json": {"content": "x".repeat(characters)}})
}

/// What a json entry counts for: the JSON text its document is written in, which for a string
/// of `characters` characters is those characters inside the quotes rendering them.
fn json_entry_size(characters: usize) -> usize {
    characters + 2
}

/// One conversational entry of `characters` characters.
fn turn(characters: usize) -> Value {
    json!({"conversational": {"content": {"text": "a".repeat(characters)}, "role": "USER"}})
}

/// The size a payload's content may reach, in bytes, and what one SUBMITTED conversational
/// item costs beside the bytes of the text it carries (`src/service/memory_write_size.rs`).
const PAYLOAD_BOUND: usize = 102_400;
/// See [`PAYLOAD_BOUND`].
const TURN_OVERHEAD: usize = 4;

/// How many submissions this emulator holds for one session of [`ACTOR`] in `memory`.
fn stored_ingestions(engine: &engine::InMemoryEngine, memory: &str, session: &str) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store
        .session(
            &agentcore::state::normalize_memory_id(memory),
            ACTOR,
            session,
        )
        .map_or(0, |held| held.ingestions.len())
}

/// RULE 1: a request whose body passes what the endpoint reads is answered with the status
/// alone, and nothing is written.
#[tokio::test]
async fn a_request_past_the_endpoint_cap_is_answered_with_the_status_alone() {
    let (router, _engine) = emulator();

    // Ten mebibytes and a little, carried as one json entry: past what the endpoint reads.
    let (status, body, answered) =
        create_event(&router, MEMORY, "past-the-cap", json!([json_entry(10 * 1024 * 1024)])).await;
    assert_eq!(
        status, 413,
        "case a body past the endpoint's cap: expected HTTP 413, got {status} with {body:?}"
    );
    assert_eq!(
        answered, 0,
        "case a body past the endpoint's cap: expected no body at all, got {answered} bytes"
    );
    assert_eq!(
        events_in(&router, MEMORY, "past-the-cap").await,
        0,
        "case a body past the endpoint's cap: expected no event to be stored"
    );
}

/// RULE 2: the content an EVENT carries is counted over its json entries, and a refused write
/// stores nothing.
#[tokio::test]
async fn the_data_one_event_carries_is_bounded_and_a_refused_write_stores_nothing() {
    let (router, _engine) = emulator();

    // The quotes rendering a json document are counted among its characters, so a content of
    // this length puts the payload exactly at the bound — which is inside it.
    let at_the_bound = PAYLOAD_BOUND - 2;

    // (case, the session, the payload, whether the write is served)
    let rows: [(&str, &str, Value, bool); 6] = [
        (
            "a json entry below the bound",
            "below",
            json!([json_entry(at_the_bound - 1)]),
            true,
        ),
        (
            "a json entry AT the bound, which is inside it",
            "at",
            json!([json_entry(at_the_bound)]),
            true,
        ),
        (
            "a json entry one byte past the bound",
            "past",
            json!([json_entry(at_the_bound + 1)]),
            false,
        ),
        (
            "two json entries passing it together",
            "together",
            json!([
                json_entry(at_the_bound / 2),
                json_entry(at_the_bound / 2 + 1)
            ]),
            false,
        ),
        (
            "a conversational entry at its own character maximum, which is not data",
            "text-at",
            json!([turn(100_000)]),
            true,
        ),
        (
            "a conversational entry one character past that maximum",
            "text-past",
            json!([turn(100_001)]),
            false,
        ),
    ];

    for (case, session, payload, served) in rows {
        let (status, body, _) = create_event(&router, MEMORY, session, payload.clone()).await;
        let expected = if served { 201 } else { 400 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected} from CreateEvent, got {status} with \
             {body:?}"
        );
        assert_eq!(
            events_in(&router, MEMORY, session).await,
            usize::from(served),
            "case {case:?}: expected the event to be stored={served}"
        );
        if !served {
            assert_eq!(
                body["__type"].as_str(),
                Some("ValidationException"),
                "case {case:?}: expected the modelled error, got {body:?}"
            );
        }
    }

    // The size the refusal states is the one counted for THIS payload's json entries, which a
    // client resizing its batch reads out of it.
    let past_the_bound = at_the_bound + 1;
    let (_, body, _) = create_event(
        &router,
        MEMORY,
        "states-its-size",
        json!([json_entry(past_the_bound)]),
    )
    .await;
    assert_eq!(
        body["message"].as_str(),
        Some(
            format!(
                "JSON payload size of {} bytes exceeds the maximum allowed size of \
                 {PAYLOAD_BOUND} bytes",
                json_entry_size(past_the_bound)
            )
            .as_str()
        ),
        "case a json payload one byte past the bound: expected the counted size, got {body:?}"
    );

    // A document that is not one string is counted the same way — by the JSON text it is
    // written in — so an object document one byte past the bound is refused stating that size.
    let document = json!({"said": "y".repeat(PAYLOAD_BOUND - 10)});
    let written = serde_json::to_string(&document).expect("the document serializes");
    assert_eq!(
        written.len(),
        PAYLOAD_BOUND + 1,
        "the row below is built so the document sits one byte past the bound"
    );
    let (status, body, _) = create_event(
        &router,
        MEMORY,
        "as-written",
        json!([{"json": {"content": document}}]),
    )
    .await;
    assert_eq!(
        (status, body["message"].as_str()),
        (
            400,
            Some(
                format!(
                    "JSON payload size of {} bytes exceeds the maximum allowed size of \
                     {PAYLOAD_BOUND} bytes",
                    PAYLOAD_BOUND + 1
                )
                .as_str()
            )
        ),
        "case an object document one byte past the bound: expected the size of the text it is \
         written in, got {status} with {body:?}"
    );
}

/// RULE 3: the content a SUBMISSION carries is bounded over every payload item — a json entry
/// as the bytes the request carried its document in, a turn as its text's bytes plus the
/// per-item overhead — and nothing of a refused submission is ingested.
#[tokio::test]
async fn the_content_one_submission_carries_is_bounded_over_its_items() {
    let (router, engine) = emulator();

    // The text bytes one turn may carry, and half of them for a two-turn payload.
    let alone = PAYLOAD_BOUND - TURN_OVERHEAD;
    let shared = PAYLOAD_BOUND / 2 - TURN_OVERHEAD;

    // (case, the session, the payload, the size the service counts for it, whether it is
    // served)
    let rows: [(&str, &str, Value, usize, bool); 7] = [
        (
            "one conversational item one byte under the bound",
            "turn-under",
            json!([turn(alone - 1)]),
            PAYLOAD_BOUND - 1,
            true,
        ),
        (
            "one conversational item at the bound",
            "turn-at",
            json!([turn(alone)]),
            PAYLOAD_BOUND,
            false,
        ),
        (
            "two conversational items one byte under it together",
            "turns-under",
            json!([turn(shared), turn(shared - 1)]),
            PAYLOAD_BOUND - 1,
            true,
        ),
        (
            "two conversational items reaching it together",
            "turns-at",
            json!([turn(shared), turn(shared)]),
            PAYLOAD_BOUND,
            false,
        ),
        (
            "one json item one byte under the bound",
            "json-under",
            json!([json_entry(PAYLOAD_BOUND - 2 - 1)]),
            PAYLOAD_BOUND - 1,
            true,
        ),
        (
            "one json item at the bound",
            "json-at",
            json!([json_entry(PAYLOAD_BOUND - 2)]),
            PAYLOAD_BOUND,
            false,
        ),        (
            // The members beside the payload are not counted against it, and neither is the
            // JSON envelope carrying them: the same items are served under a long `sessionId`.
            "a payload inside the bound under a long session identifier",
            "a-session-identifier-long-enough-to-be-noticed-by-an-accounting-that-counted-it",
            json!([turn(alone - 1)]),
            PAYLOAD_BOUND - 1,
            true,
        ),
    ];

    for (case, session, payload, counted, served) in rows {
        // The row's own arithmetic, so a payload built to sit at the bound really does.
        let sizes: usize = payload
            .as_array()
            .expect("each row's payload is a list")
            .iter()
            .map(|item| {
                item["json"]["content"].as_str().map_or_else(
                    || {
                        item["conversational"]["content"]["text"]
                            .as_str()
                            .expect("each item carries json or conversational content")
                            .len()
                            + TURN_OVERHEAD
                    },
                    |content| json_entry_size(content.len()),
                )
            })
            .sum();
        assert_eq!(
            sizes, counted,
            "case {case:?}: the row is built to be counted at {counted}"
        );

        let (status, body, _) = ingest_data(&router, MEMORY, session, payload).await;
        let expected = if served { 202 } else { 400 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected} from IngestData, got {status} with {body:?}"
        );
        assert_eq!(
            stored_ingestions(&engine, MEMORY, session),
            usize::from(served),
            "case {case:?}: expected the submission to be stored={served}"
        );
        if served {
            assert_eq!(
                body["sessionId"].as_str(),
                Some(session),
                "case {case:?}: expected the request's own session echoed, got {body:?}"
            );
        } else {
            assert_eq!(
                (body["__type"].as_str(), body["message"].as_str()),
                (
                    Some("ValidationException"),
                    Some(
                        format!(
                            "Payload size of {counted} bytes exceeds the maximum allowed size of \
                             {PAYLOAD_BOUND} bytes"
                        )
                        .as_str()
                    )
                ),
                "case {case:?}: expected the modelled error stating the counted size, got \
                 {body:?}"
            );
        }
    }
}

/// RULE 4: content submitted for long-term extraction goes to a container that HAS a memory
/// strategy — one with none is refused until it gains one, and the same call is then served.
#[tokio::test]
async fn a_submission_is_refused_until_the_memory_has_a_strategy() {
    let (router, engine) = emulator();
    // A container the account holds whose own record carries NO strategy: there is nowhere
    // for extracted content to go.
    super::harness::create_memory_with_strategies(&engine, BARE_MEMORY, &[]);

    let payload = json!([turn(16)]);
    let (status, refused, _) = ingest_data(&router, BARE_MEMORY, "s1", payload.clone()).await;
    assert_eq!(
        status, 400,
        "case a container with no strategy: expected HTTP 400 from IngestData, got {status} \
         with {refused:?}"
    );
    assert_eq!(
        refused["__type"].as_str(),
        Some("ValidationException"),
        "case a container with no strategy: expected the modelled error, got {refused:?}"
    );
    assert_eq!(
        refused["message"].as_str(),
        Some("Memory has no eligible strategy to ingest content into"),
        "case a container with no strategy: expected the fixed sentence, naming no container, \
         got {refused:?}"
    );

    // The container gains a strategy the way the control plane's `UpdateMemory` gives it one,
    // and the SAME call is served.
    let state = control::state::service_state(&*engine).expect("the control plane state");
    {
        let mut store = state.lock();
        let memory = store
            .memories
            .get_mut(BARE_MEMORY)
            .expect("the fixture container");
        memory.strategies.push(control::ops::types::MemoryStrategy {
            strategy_id: FIXTURE_STRATEGY.to_string(),
            name: FIXTURE_STRATEGY.to_string(),
            status: Some(control::state::MEMORY_STRATEGY_STATUS_ACTIVE.to_string()),
            ..Default::default()
        });
    }
    let (status, served, _) = ingest_data(&router, BARE_MEMORY, "s1", payload).await;
    assert_eq!(
        status, 202,
        "case the same call once the container has a strategy: expected HTTP 202, got {status} \
         with {served:?}"
    );
}
