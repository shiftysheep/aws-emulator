// SPDX-License-Identifier: CC0-1.0

//! What a client token reused with different request content earns from every create of
//! this service that takes one.
//!
//! The rule under test: a create whose input carries an `@idempotencyToken` and whose token
//! was already recorded for a request with DIFFERENT content is refused with
//! `ConflictException`, whose message is one sentence of fixed text for that error class —
//! the same for every such operation, carrying nothing the request or the store supplied
//! (not the token, not the name, not the id of the resource the token already minted). The
//! resource that conflicts is named in the error's own `resourceId`/`resourceType` members,
//! which is where a structured answer carries it.
//!
//! The operations this covers are every one of this model's whose input holds a
//! `clientToken` member (`smithy_query(query="operation",operation="CreateSpace,CreateEvent,
//! CreateMemory")`: each carries `ClientToken`, `@idempotencyToken`, `@length 1..512`,
//! `pattern ^[!-~]+$`). The rows below differ along the operation, along the form of the
//! token — the shortest and the longest the model admits, a UUID rendering, punctuation, and
//! mixed case, which is what "case-sensitive identifier" makes significant — and along which
//! member of the request changed.
//!
//! Nothing here waits on the clock: the `CREATING` -> `ACTIVE` move the store owes is
//! brought due through the store itself, which is what the clock reaching the stored due
//! instant does.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor the event and memory rows belong to, and another actor of the same space —
/// changing it is one of the ways a reused token's content differs.
const ACTOR: &str = "agent-a";
const OTHER_ACTOR: &str = "agent-b";

/// The WHOLE message this service answers a client token reused with different request
/// content with: fixed text for the error class, the same for every create that takes an
/// `@idempotencyToken`, carrying nothing from the request or the store.
const TOKEN_REUSED_MESSAGE: &str = "clientToken reused with different request content";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4 credential
        // scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, operation: &str, body: Value) -> Call {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("OpenSearchMemory.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTOPENSEARCHMEMORY/20261127/{REGION}/osm/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call {
            status,
            body,
            error_type_header,
        }
    }

    /// Bring the status move the clock owes due, the way the passage of time would.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// A freshly created, `ACTIVE` space carrying the strategies the memory rows write to.
    async fn active_space_id(&self, case: &str, name: &str) -> String {
        let created = self
            .call(
                "CreateSpace",
                json!({
                    "name": name,
                    "memoryStrategies": [
                        {"type": "SEMANTIC", "name": "facts"},
                        {"type": "SUMMARY", "name": "weekly"},
                    ],
                }),
            )
            .await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }
}

impl Call {
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            self.status, self.body
        );
        &self.body
    }

    /// The wire error code, from the body's `__type` or the error-type header.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .or(self.error_type_header.as_deref())
            .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
            .unwrap_or_default()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// A `conversational` payload carrying one turn.
fn conversational_payload(text: &str) -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": [{"role": "USER", "content": {"text": text}}]
    }}}}})
}

/// One token form, and the pair of requests that reuses it for different content.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The request that mints a resource and records the token.
    first: Value,
    /// The same token, one member of the content changed.
    reused: Value,
    /// Where the minted resource's id sits in the first answer, so the refusal can be
    /// checked against the resource the token already names.
    minted_id: fn(&Value) -> String,
}

/// The id members the three creates answer with.
fn space_id_of(body: &Value) -> String {
    body["spaceId"].as_str().unwrap_or_default().to_string()
}
fn event_id_of(body: &Value) -> String {
    body["event"]["eventId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}
fn memory_id_of(body: &Value) -> String {
    body["memory"]["memoryId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The token forms, one row per create and per way the content differs.
///
/// The token forms come from `ClientToken`'s own constraints — `@length 1..512` and
/// `pattern ^[!-~]+$`, which admits every printable ASCII character — so the shortest and
/// the longest admitted token are both rows, beside the UUID rendering an SDK generates for
/// an `@idempotencyToken`, a token of punctuation alone, and a mixed-case one.
fn rows(space_id: &str) -> Vec<Row> {
    let longest = "t".repeat(512);
    let punctuation = "~!#$%&'()*+,-./:;<=>?@[]^_`{|}";
    vec![
        Row {
            case: "CreateSpace, a UUID token, a different eventExpiryDays",
            operation: "CreateSpace",
            first: json!({
                "name": "token space one",
                "eventExpiryDays": 30,
                "tags": [{"key": "team", "value": "agents"}],
                "clientToken": "0d7c1b4e-9f21-4a63-8c55-2f1a6b0d9e74",
            }),
            reused: json!({
                "name": "token space one",
                "eventExpiryDays": 31,
                "tags": [{"key": "team", "value": "agents"}],
                "clientToken": "0d7c1b4e-9f21-4a63-8c55-2f1a6b0d9e74",
            }),
            minted_id: space_id_of,
        },
        Row {
            case: "CreateSpace, the shortest admitted token, a different name",
            operation: "CreateSpace",
            first: json!({"name": "token space two", "clientToken": "!"}),
            reused: json!({"name": "token space three", "clientToken": "!"}),
            minted_id: space_id_of,
        },
        Row {
            case: "CreateSpace, the longest admitted token, a different tag set",
            operation: "CreateSpace",
            first: json!({
                "name": "token space four",
                "tags": [{"key": "team", "value": "agents"}],
                "clientToken": longest,
            }),
            reused: json!({
                "name": "token space four",
                "tags": [{"key": "team", "value": "ops"}],
                "clientToken": longest,
            }),
            minted_id: space_id_of,
        },
        Row {
            case: "CreateSpace, a token of punctuation, different strategies",
            operation: "CreateSpace",
            first: json!({
                "name": "token space five",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
                "clientToken": punctuation,
            }),
            reused: json!({
                "name": "token space five",
                "memoryStrategies": [{"type": "SUMMARY", "name": "facts"}],
                "clientToken": punctuation,
            }),
            minted_id: space_id_of,
        },
        Row {
            case: "CreateEvent, a UUID token, a different payload",
            operation: "CreateEvent",
            first: json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": "session-one",
                "infer": false,
                "payload": conversational_payload("Booked the aisle seat."),
                "clientToken": "8b2e5c07-41d6-4f9a-bb3e-7c0d52a81f6b",
            }),
            reused: json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": "session-one",
                "infer": false,
                "payload": conversational_payload("Booked the window seat."),
                "clientToken": "8b2e5c07-41d6-4f9a-bb3e-7c0d52a81f6b",
            }),
            minted_id: event_id_of,
        },
        Row {
            case: "CreateEvent, a mixed-case token, a different actorId",
            operation: "CreateEvent",
            first: json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": "session-two",
                "infer": false,
                "payload": conversational_payload("Checked in."),
                "clientToken": "Token-For-Event-Two",
            }),
            reused: json!({
                "spaceId": space_id,
                "actorId": OTHER_ACTOR,
                "sessionId": "session-two",
                "infer": false,
                "payload": conversational_payload("Checked in."),
                "clientToken": "Token-For-Event-Two",
            }),
            minted_id: event_id_of,
        },
        Row {
            case: "CreateMemory, a UUID token, different content",
            operation: "CreateMemory",
            first: json!({
                "spaceId": space_id,
                "name": "facts",
                "actorId": ACTOR,
                "content": "Prefers the aisle seat.",
                "clientToken": "c5417ad8-2b60-49e7-9f10-3d8a7b24e6c1",
            }),
            reused: json!({
                "spaceId": space_id,
                "name": "facts",
                "actorId": ACTOR,
                "content": "Prefers the window seat.",
                "clientToken": "c5417ad8-2b60-49e7-9f10-3d8a7b24e6c1",
            }),
            minted_id: memory_id_of,
        },
        Row {
            case: "CreateMemory, a single-character token, different metadata",
            operation: "CreateMemory",
            first: json!({
                "spaceId": space_id,
                "name": "weekly",
                "actorId": ACTOR,
                "content": "Travels on Mondays.",
                "metadata": {"team": "agents"},
                "clientToken": "~",
            }),
            reused: json!({
                "spaceId": space_id,
                "name": "weekly",
                "actorId": ACTOR,
                "content": "Travels on Mondays.",
                "metadata": {"team": "ops"},
                "clientToken": "~",
            }),
            minted_id: memory_id_of,
        },
    ]
}

/// Every create that takes an `@idempotencyToken` refuses a token reused with different
/// content with the same `ConflictException` and the same fixed sentence, and that sentence
/// carries nothing the request or the store supplied.
#[tokio::test]
async fn every_create_words_a_reused_client_token_the_same_way() {
    let emulator = Emulator::new();
    let space_id = emulator.active_space_id("setup", "token wording").await;
    // The `resourceType` each operation's refusals name, collected as the rows are driven.
    let mut by_operation: BTreeMap<&str, String> = BTreeMap::new();

    for row in rows(&space_id) {
        let case = row.case;
        let first = emulator.call(row.operation, row.first.clone()).await;
        let minted = (row.minted_id)(first.ok(case));
        assert!(
            !minted.is_empty(),
            "case {case:?}: the first request must mint a resource, got {}",
            first.body
        );

        let refused = emulator.call(row.operation, row.reused.clone()).await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            (wire_http_status(409), "ConflictException"),
            "case {case:?}: a token reused with different content is a conflict, got HTTP {} \
             {:?} with body {}",
            refused.status,
            refused.code(),
            refused.body
        );
        assert_eq!(
            refused.message(),
            TOKEN_REUSED_MESSAGE,
            "case {case:?}: the refusal must carry this class's fixed sentence, got {:?}",
            refused.message()
        );

        // The message is fixed text: nothing the caller sent and nothing the store minted
        // may appear in it, which is what distinguishes it from a sentence assembled around
        // the request.
        let token = row.reused["clientToken"].as_str().unwrap_or_default();
        for leaked in [token, minted.as_str()] {
            assert!(
                !refused.message().contains(leaked),
                "case {case:?}: the fixed sentence must not carry {leaked:?}, got {:?}",
                refused.message()
            );
        }

        // The resource that conflicts is reported in the error's own members instead.
        assert_eq!(
            refused.body["resourceId"].as_str(),
            Some(minted.as_str()),
            "case {case:?}: the conflict must name the resource the token already minted, got \
             body {}",
            refused.body
        );
        let Some(resource_type) = refused.body["resourceType"].as_str() else {
            panic!("case {case:?}: the conflict must name the resource's type, got body {}", refused.body);
        };
        // Every refusal of ONE operation names the kind of resource that operation mints,
        // and the three creates mint three different kinds — so the type is checked for
        // being that operation's own rather than against a copy of the constant the handler
        // carries, which would hold whatever the handler holds.
        let named = by_operation.entry(row.operation).or_insert(resource_type.to_string());
        assert_eq!(
            named.as_str(),
            resource_type,
            "case {case:?}: every refusal of {} must name one resource type, got {resource_type:?} \
             after {named:?}",
            row.operation
        );
    }

    let mut kinds: Vec<&str> = by_operation.values().map(String::as_str).collect();
    kinds.sort_unstable();
    let distinct = kinds.len();
    kinds.dedup();
    assert_eq!(
        kinds.len(),
        distinct,
        "case \"resource types\": each create must name the kind of resource IT mints, got \
         {by_operation:?}"
    );
}

/// The comparison is of the request's CONTENT: the member the model excludes from it is not
/// content, so a retry that differs only there still replays the first event rather than
/// conflicting.
#[tokio::test]
async fn a_retry_differing_only_in_the_event_timestamp_replays_the_first_event() {
    let emulator = Emulator::new();
    let space_id = emulator.active_space_id("setup", "timestamp not compared").await;

    // "eventTimestamp isn't compared" — `CreateEvent.clientToken`'s own documentation.
    let request = |at: &str| {
        json!({
            "spaceId": space_id,
            "actorId": ACTOR,
            "sessionId": "session-one",
            "infer": false,
            "eventTimestamp": at,
            "payload": conversational_payload("Booked the aisle seat."),
            "clientToken": "4e9b0a73-5d12-4c88-8f31-6b20e7c4af95",
        })
    };

    let case = "a retry at another instant";
    let first = emulator
        .call("CreateEvent", request("2026-01-01T00:00:00Z"))
        .await;
    let detail = first.ok(case)["event"].clone();

    let retried = emulator
        .call("CreateEvent", request("2026-02-03T04:05:06.250Z"))
        .await;
    assert_eq!(
        retried.ok(case)["event"],
        detail,
        "case {case:?}: a retry differing only in eventTimestamp must answer the first event, \
         got {}",
        retried.body
    );

    let stored = {
        let state = osm_state::service_state(&*emulator.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(&space_id)
            .map(|space| space.events.len())
            .unwrap_or_default()
    };
    assert_eq!(
        stored, 1,
        "case {case:?}: the retry must not append a second event, the space holds {stored}"
    );
}
