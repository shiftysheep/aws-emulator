// SPDX-License-Identifier: CC0-1.0

//! The sentence a memory-plane WRITE answers when the record it names does not resolve.
//!
//! One rule, over the whole class: an operation that WRITES a memory record — updating it
//! or deleting it — refuses a `memoryId` the named space does not serve with
//! `No memory record <memoryId> in <spaceId>`, where `No memory record ` and ` in ` are
//! fixed text and the two variable parts are the request's own `memoryId` and `spaceId`,
//! interpolated verbatim. Nothing else of the request goes into it: the scope members
//! (`actorId`, `strategyName`) stay out, so the wording still cannot tell "exists but is
//! someone else's" from "does not exist".
//!
//! The rows vary the two parts the sentence interpolates — the `memoryId` over the forms
//! its shape admits and the `spaceId` over more than one space of the account — and the
//! REASON the record does not resolve, so a sentence built for one shape of input would
//! fail here. The READ side's sentence is the one `memory_lifecycle` pins; it is checked
//! here only to the extent that it must NOT be the write sentence.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk over the awsJson1_0 wire.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The error class every refusal in the main table belongs to.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The actor the memory in the scope case belongs to.
const ACTOR: &str = "agent-a";

/// The strategy the space in the scope case declares and the memory belongs to.
const STRATEGY: &str = "facts";

/// The sentence the rule requires, built from the two ids the request carried.
fn expected_message(memory_id: &str, space_id: &str) -> String {
    format!("No memory record {memory_id} in {space_id}")
}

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
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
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

    /// Bring the space status move the clock owes due, the way the passage of time would:
    /// the due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does, and the next operation materialises the move.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// Bring the indexing of every memory of every space due, without waiting for it.
    fn bring_indexing_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            for memory in space.memories.values_mut() {
                if memory.pending_index.is_some() {
                    memory.pending_index = Some(SystemTime::UNIX_EPOCH);
                }
            }
        }
    }

    /// A space of this account, settled so that it serves its memories.
    async fn active_space(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateSpace", request).await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        // The move the clock owes is materialised by the next operation on the store.
        self.call("GetSpace", json!({"spaceId": space_id})).await;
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

/// The `memoryId` values the rule is checked over.
///
/// `MemoryId` is `@length 1..128` with NO pattern
/// (`smithy_query(query="operation", operation="UpdateMemory")`), so the forms below are
/// the shortest admitted id, the form this service mints itself, an id carrying mixed case
/// and punctuation, and the longest admitted id. None of them is an id any space serves.
fn memory_ids() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest admitted id", "m".to_string()),
        ("the minted form", "mem-0000000000ff".to_string()),
        ("mixed case and punctuation", "Mixed_Case.id-42".to_string()),
        ("the longest admitted id", "z".repeat(128)),
    ]
}

/// The memory-plane writes, and the body each needs beside the two ids.
///
/// `UpdateMemory` must supply `content` or `metadata`, so the update rows carry one;
/// `DeleteMemory` takes nothing else.
fn writes() -> Vec<(&'static str, Value)> {
    vec![
        ("UpdateMemory", json!({"content": "replacement text"})),
        ("UpdateMemory", json!({"metadata": {"team": "agents"}})),
        ("DeleteMemory", json!({})),
    ]
}

/// Every memory-plane write refuses a record the space does not serve with the one
/// sentence of its class, naming the `memoryId` and the `spaceId` the request carried.
#[tokio::test]
async fn a_write_that_resolves_no_record_names_both_ids_the_request_carried() {
    let emulator = Emulator::new();

    // More than one space of the same account, so the sentence is checked against the id
    // of the space the REQUEST named rather than against whichever space exists.
    let mut spaces = Vec::new();
    for ordinal in 0..2 {
        spaces.push(
            emulator
                .active_space("setup", json!({"name": format!("write space {ordinal}")}))
                .await,
        );
    }

    for (operation, extra) in writes() {
        for (case, memory_id) in memory_ids() {
            for space_id in &spaces {
                let case = format!("{operation} / {case} / {space_id}");
                let mut request = extra.clone();
                request["spaceId"] = json!(space_id);
                request["memoryId"] = json!(memory_id);

                let refused = emulator.call(operation, request).await;
                assert_eq!(
                    (refused.status, refused.code().as_str()),
                    (wire_http_status(404), NOT_FOUND),
                    "case {case:?}: expected HTTP {} {NOT_FOUND}, got {} with body {}",
                    wire_http_status(404),
                    refused.status,
                    refused.body
                );
                assert_eq!(
                    refused.message(),
                    expected_message(&memory_id, space_id),
                    "case {case:?}: expected the sentence to name both ids the request \
                     carried, got {:?}",
                    refused.message()
                );
            }
        }
    }
}

/// An id one past `MemoryId`'s modelled `@length 1..128` never reaches the record
/// resolution: the boundary refuses it as a constraint failure, so the not-found sentence
/// is not what a too-long id earns.
#[tokio::test]
async fn an_id_past_the_modelled_bound_is_refused_before_the_record_is_resolved() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space("setup", json!({"name": "bound space"}))
        .await;

    let too_long = "z".repeat(129);
    for (operation, extra) in writes() {
        let case = format!("{operation} / one past the id bound");
        let mut request = extra.clone();
        request["spaceId"] = json!(space_id);
        request["memoryId"] = json!(too_long);

        let refused = emulator.call(operation, request).await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            (wire_http_status(400), "ValidationException"),
            "case {case:?}: expected HTTP {} ValidationException, got {} with body {}",
            wire_http_status(400),
            refused.status,
            refused.body
        );
        assert_ne!(
            refused.message(),
            expected_message(&too_long, &space_id),
            "case {case:?}: a constraint failure must not be worded as the not-found \
             refusal, got {:?}",
            refused.message()
        );
    }
}

/// A record the space DOES hold, asked about from outside its scope, earns the same
/// sentence — and still discloses nothing of the request but the two ids it names.
#[tokio::test]
async fn a_record_outside_the_requested_scope_is_refused_with_the_same_sentence() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            "setup",
            json!({
                "name": "scope space",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": STRATEGY},
                    {"type": "SUMMARY", "name": "weekly"},
                ],
            }),
        )
        .await;

    let created = emulator
        .call(
            "CreateMemory",
            json!({
                "spaceId": space_id,
                "name": STRATEGY,
                "actorId": ACTOR,
                "sessionId": "trip-planning",
                "content": "Books the aisle seat.",
            }),
        )
        .await;
    let memory_id = created.ok("setup")["memory"]["memoryId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emulator.bring_indexing_due();

    // Each scope resolves no record for the request that names it, though the space holds
    // the memory itself.
    let scopes = [
        ("another actor", json!({"actorId": "agent-b"})),
        ("another declared strategy", json!({"strategyName": "weekly"})),
        (
            "its actor but another strategy",
            json!({"actorId": ACTOR, "strategyName": "weekly"}),
        ),
    ];

    for (scope_case, scope) in scopes {
        for (operation, extra) in writes() {
            let case = format!("{operation} / {scope_case}");
            let mut request = extra.clone();
            for (member, value) in scope.as_object().expect("the scope is an object") {
                request[member] = value.clone();
            }
            request["spaceId"] = json!(space_id);
            request["memoryId"] = json!(memory_id);

            let refused = emulator.call(operation, request).await;
            assert_eq!(
                (refused.status, refused.code().as_str()),
                (wire_http_status(404), NOT_FOUND),
                "case {case:?}: expected HTTP {} {NOT_FOUND}, got {} with body {}",
                wire_http_status(404),
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.message(),
                expected_message(&memory_id, &space_id),
                "case {case:?}: a scope that resolves no record earns the same sentence, \
                 got {:?}",
                refused.message()
            );
            // The scope the record is outside of is never disclosed.
            for withheld in [ACTOR, "agent-b", STRATEGY, "weekly", "trip-planning"] {
                assert!(
                    !refused.message().contains(withheld),
                    "case {case:?}: the refusal must not disclose {withheld:?}, got {:?}",
                    refused.message()
                );
            }
        }
    }

    // And the memory is still there: a refused write changed nothing.
    let read = emulator
        .call(
            "GetMemory",
            json!({"spaceId": space_id, "memoryId": memory_id}),
        )
        .await;
    assert_eq!(
        read.ok("owner reads it back")["memory"]["memoryId"].as_str(),
        Some(memory_id.as_str()),
        "case {:?}: the refused writes must leave the record readable, got {}",
        "owner reads it back",
        read.body
    );
}
