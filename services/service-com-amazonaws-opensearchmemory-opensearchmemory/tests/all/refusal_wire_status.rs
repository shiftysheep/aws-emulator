// SPDX-License-Identifier: CC0-1.0

//! The HTTP status this service puts on a refusal, and the sentence a duplicate space
//! name is refused with.
//!
//! Two rules are pinned here, each over the whole class it holds for:
//!
//! * This service speaks `awsJson1_0`, a protocol that binds nothing of an operation to
//!   the transport, and it reports a modelled error's FAULT rather than the per-shape code
//!   the `@httpError` trait names: every modelled CLIENT error is answered HTTP 400, with
//!   the body's `__type` as the only thing that tells one from another, and a SERVER error
//!   keeps its 5xx so a client's retry classifier still sees a server fault. The rule is
//!   checked over the space plane, the event plane and the memory plane alike — the event
//!   plane through every way a `DeleteEvent` can reach no stored record, and the memory
//!   plane through every memory-plane operation that can resolve no record, including a
//!   read and a repeated delete of a memory this space has already deleted.
//! * A create whose space name is already in use in the account is refused with
//!   `ConflictException` worded `A Space named '<name>' already exists in this account` —
//!   fixed text with the name taken from the request and quoted, naming no Region and
//!   ending in no period.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. The expected statuses below are written as
//! literals rather than computed, so a fold with a different boundary fails here.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::ops::get_space::{
    GetSpaceError, GetSpaceErrorModeled,
};
use service_com_amazonaws_opensearchmemory_opensearchmemory::ops::types::{
    InternalServerException, ResourceNotFoundException,
};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::{MultiServiceRouter, OperationError};

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The status every modelled CLIENT fault of this service goes on the wire as.
const CLIENT_FAULT_STATUS: u16 = 400;

/// The status `ResourceNotFoundException` carries as its own `@httpError` in this model
/// (`smithy_query(query="operation", operation="DeleteEvent")`), which is the one status a
/// refusal of that class must NOT be answered with on this protocol.
const MODELED_NOT_FOUND_STATUS: u16 = 404;

/// A `spaceId` of the modelled form `^sp-[a-f0-9]{12}$` that no space in the store holds.
const ABSENT_SPACE_ID: &str = "sp-00000000beef";

/// A `memoryId` of the form this service mints that no space in the store serves.
const ABSENT_MEMORY_ID: &str = "mem-0000000000ff";

/// The strategy the space that serves memories below declares, and the one its memories
/// belong to.
const STRATEGY: &str = "facts";

/// Another strategy the same space declares: a memory-plane request scoped to this one
/// reaches no stored memory.
const OTHER_STRATEGY: &str = "weekly";

/// The actor every event stored below belongs to.
const ACTOR: &str = "agent-a";

/// Another actor of the same space: a delete scoped to this one reaches no stored event.
const OTHER_ACTOR: &str = "agent-b";

/// The session every event stored below belongs to.
const SESSION: &str = "session-one";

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

    /// `CreateSpace` that must succeed, answering the `spaceId` it minted.
    async fn create_space(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateSpace", request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateSpace to answer HTTP 200, got {} with body {}",
            created.status, created.body
        );
        created.body["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// Bring the space status move the clock owes due, the way the passage of time would:
    /// the due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does, and the next operation materialises the move. Nothing here
    /// waits on the wall clock.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// Store one event of [`ACTOR`]/[`SESSION`] in `space_id`, answering the id it minted.
    async fn create_event(&self, case: &str, space_id: &str, text: &str) -> String {
        let created = self
            .call(
                "CreateEvent",
                json!({
                    "spaceId": space_id,
                    "actorId": ACTOR,
                    "sessionId": SESSION,
                    "payload": {"conversational": {"unified": {"source": {"object": {
                        "messages": [{"role": "USER", "content": {"text": text}}]
                    }}}}},
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateEvent to answer HTTP 200, got {} with body {}",
            created.status, created.body
        );
        created.body["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// Bring the indexing of every stored memory due, the way the passage of time would:
    /// "until the memory is indexed, GetMemory, UpdateMemory, and DeleteMemory return
    /// ResourceNotFoundException for it", and the due instant lives on the record, so
    /// moving it into the past is exactly what the clock reaching it does. Nothing here
    /// waits on the wall clock.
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

    /// Store one pre-formed memory of [`ACTOR`]/[`SESSION`] under [`STRATEGY`] in
    /// `space_id`, answering the id it minted.
    async fn create_memory(&self, case: &str, space_id: &str, text: &str) -> String {
        let created = self
            .call(
                "CreateMemory",
                json!({
                    "spaceId": space_id,
                    "name": STRATEGY,
                    "actorId": ACTOR,
                    "sessionId": SESSION,
                    "content": text,
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateMemory to answer HTTP 200, got {} with body {}",
            created.status, created.body
        );
        created.body["memory"]["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// `DeleteMemory` that must succeed, answering the id of the record it removed.
    async fn delete_memory(&self, case: &str, space_id: &str, memory_id: &str) -> String {
        let deleted = self
            .call(
                "DeleteMemory",
                json!({"spaceId": space_id, "memoryId": memory_id}),
            )
            .await;
        assert_eq!(
            (deleted.status, deleted.body["memoryId"].as_str()),
            (200, Some(memory_id)),
            "case {case:?}: expected DeleteMemory to answer HTTP 200 and the id it removed, \
             got {} with body {}",
            deleted.status,
            deleted.body
        );
        deleted.body["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// Store one event and delete it again, answering the id of the record that is now
    /// absent — "deletion can't be undone", so every later delete of it reaches no event.
    async fn stored_then_deleted_event(&self, case: &str, space_id: &str, text: &str) -> String {
        let event_id = self.create_event(case, space_id, text).await;
        let deleted = self
            .call(
                "DeleteEvent",
                json!({"spaceId": space_id, "eventId": event_id}),
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected the first DeleteEvent to answer HTTP 200, got {} with \
             body {}",
            deleted.status, deleted.body
        );
        event_id
    }
}

impl Call {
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

/// One refused request: what it asks for, the status the error shape's own `@httpError`
/// declares, and the error class the body must name.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The `@httpError` the shape carries in this service's model, which is what the wire
    /// status must NOT be when the two differ.
    modeled_status: u16,
    code: &'static str,
}

/// The table: one row per modelled client error this service answers, over several ways of
/// reaching each, so the rule is checked per FAULT rather than per operation.
///
/// The modelled statuses are the shapes' own
/// (`smithy_query(query="shape", shape="ConflictException,ResourceNotFoundException,ValidationException")`):
/// `ResourceNotFoundException` is `@httpError(404)`, `ConflictException` `@httpError(409)`
/// and `ValidationException` `@httpError(400)`.
fn rows(stored: &Stored, space_name: &str, token: &str) -> Vec<Row> {
    let space_id = stored.space_id.as_str();
    let provisioning_id = stored.provisioning_id.as_str();
    vec![
        Row {
            case: "DeleteEvent in a space nothing minted",
            operation: "DeleteEvent",
            body: json!({"spaceId": ABSENT_SPACE_ID, "eventId": "ev-000000000001"}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteEvent for an eventId the space never issued",
            operation: "DeleteEvent",
            body: json!({"spaceId": space_id, "eventId": "ev-ffffffffffff"}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteEvent for an event this space has already deleted",
            operation: "DeleteEvent",
            body: json!({"spaceId": space_id, "eventId": stored.deleted_event_id}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteEvent whose actorId does not match the stored event",
            operation: "DeleteEvent",
            body: json!({
                "spaceId": space_id,
                "eventId": stored.event_id,
                "actorId": OTHER_ACTOR,
            }),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteEvent while the space is still provisioning",
            operation: "DeleteEvent",
            body: json!({"spaceId": provisioning_id, "eventId": "ev-000000000001"}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteEvent with an eventId shorter than the modelled length",
            operation: "DeleteEvent",
            body: json!({"spaceId": space_id, "eventId": ""}),
            modeled_status: 400,
            code: "ValidationException",
        },
        Row {
            case: "GetSpace on an id nothing minted",
            operation: "GetSpace",
            body: json!({"spaceId": ABSENT_SPACE_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteSpace on an id nothing minted",
            operation: "DeleteSpace",
            body: json!({"spaceId": ABSENT_SPACE_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetEvent in a space nothing minted",
            operation: "GetEvent",
            body: json!({"spaceId": ABSENT_SPACE_ID, "eventId": "ev-000000000001"}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetEvent for an eventId the space never issued",
            operation: "GetEvent",
            body: json!({"spaceId": space_id, "eventId": "ev-ffffffffffff"}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetMemory in a space nothing minted",
            operation: "GetMemory",
            body: json!({"spaceId": ABSENT_SPACE_ID, "memoryId": ABSENT_MEMORY_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetMemory for a memoryId the space never served",
            operation: "GetMemory",
            body: json!({"spaceId": space_id, "memoryId": ABSENT_MEMORY_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetMemory for a memory this space has already deleted",
            operation: "GetMemory",
            body: json!({"spaceId": space_id, "memoryId": stored.deleted_memory_id}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetMemory whose strategyName does not match the stored memory",
            operation: "GetMemory",
            body: json!({
                "spaceId": space_id,
                "memoryId": stored.memory_id,
                "strategyName": OTHER_STRATEGY,
            }),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetMemory while the space is still provisioning",
            operation: "GetMemory",
            body: json!({"spaceId": provisioning_id, "memoryId": ABSENT_MEMORY_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetMemory with a memoryId shorter than the modelled length",
            operation: "GetMemory",
            body: json!({"spaceId": space_id, "memoryId": ""}),
            modeled_status: 400,
            code: "ValidationException",
        },
        Row {
            case: "DeleteMemory for a memory this space has already deleted",
            operation: "DeleteMemory",
            body: json!({"spaceId": space_id, "memoryId": stored.deleted_memory_id}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteMemory whose actorId does not match the stored memory",
            operation: "DeleteMemory",
            body: json!({
                "spaceId": space_id,
                "memoryId": stored.memory_id,
                "actorId": OTHER_ACTOR,
            }),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "UpdateMemory for a memory this space has already deleted",
            operation: "UpdateMemory",
            body: json!({
                "spaceId": space_id,
                "memoryId": stored.deleted_memory_id,
                "content": "replacement text",
            }),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "ListMemories in a space nothing minted",
            operation: "ListMemories",
            body: json!({"spaceId": ABSENT_SPACE_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "SearchMemories in a space nothing minted",
            operation: "SearchMemories",
            body: json!({
                "spaceId": ABSENT_SPACE_ID,
                "actorId": ACTOR,
                "query": {"match": {"memory_text": "the aisle seat"}},
            }),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "CreateSpace reusing a name the account already holds",
            operation: "CreateSpace",
            body: json!({"name": space_name}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "DeleteSpace while the space is still provisioning",
            operation: "DeleteSpace",
            body: json!({"spaceId": provisioning_id}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "UpdateSpace while the space is still provisioning",
            operation: "UpdateSpace",
            body: json!({"spaceId": provisioning_id, "eventExpiryDays": 30}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "CreateSpace reusing a client token with other parameters",
            operation: "CreateSpace",
            body: json!({"name": "another name", "clientToken": token}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "CreateSpace naming an extraction model the doc does not list",
            operation: "CreateSpace",
            body: json!({"name": "badmodel", "extractionModelId": "gpt-not-bedrock"}),
            modeled_status: 400,
            code: "ValidationException",
        },
        Row {
            case: "GetSpace with a spaceId outside the modelled pattern",
            operation: "GetSpace",
            body: json!({"spaceId": "not-a-space-id"}),
            modeled_status: 400,
            code: "ValidationException",
        },
    ]
}

/// What the table's rows are prepared against: a space that serves events and memories,
/// one record of each plane it holds, one of each it has already deleted, and a space that
/// is still provisioning.
struct Stored {
    space_id: String,
    event_id: String,
    deleted_event_id: String,
    memory_id: String,
    deleted_memory_id: String,
    provisioning_id: String,
}

/// Every modelled client error this service answers goes on the wire as HTTP 400, whatever
/// `@httpError` its own shape declares, with the class carried in the body's `__type`.
#[tokio::test]
async fn every_client_fault_is_answered_with_one_status_and_its_own_error_class() {
    let emulator = Emulator::new();

    let space_name = "settled space";
    let token = "4f1c2d90-token";
    let space_id = emulator
        .create_space(
            "setup",
            json!({
                "name": space_name,
                "clientToken": token,
                "eventExpiryDays": 7,
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": STRATEGY},
                    {"type": "SUMMARY", "name": OTHER_STRATEGY},
                ],
            }),
        )
        .await;
    // That space serves events and memories from the instant its `CREATING` move is due,
    // which the rows reaching the event and memory planes need.
    emulator.bring_pending_due();
    let event_id = emulator
        .create_event("setup", &space_id, "the customer asked about the March invoice")
        .await;
    let deleted_event_id = emulator
        .stored_then_deleted_event("setup", &space_id, "the customer confirmed the address")
        .await;
    // One memory the space still serves, and one it has already deleted. Both are stored
    // before the indexing move is brought due, because a memory is served only once it is
    // indexed.
    let memory_id = emulator
        .create_memory("setup", &space_id, "Books the aisle seat.")
        .await;
    let deleted_memory_id = emulator
        .create_memory("setup", &space_id, "Prefers the early flight.")
        .await;
    emulator.bring_indexing_due();
    emulator
        .delete_memory("setup", &space_id, &deleted_memory_id)
        .await;
    // A space whose `CREATING` move is deliberately never brought due, so the rows that
    // need a busy space observe the transient status the span exists for.
    let provisioning_id = emulator
        .create_space("setup", json!({"name": "provisioning space"}))
        .await;
    let stored = Stored {
        space_id,
        event_id,
        deleted_event_id,
        memory_id,
        deleted_memory_id,
        provisioning_id,
    };

    for row in rows(&stored, space_name, token) {
        let answered = emulator.call(row.operation, row.body.clone()).await;
        assert_eq!(
            (answered.status, answered.code().as_str()),
            (CLIENT_FAULT_STATUS, row.code),
            "case {:?}: expected HTTP {CLIENT_FAULT_STATUS} {}, got {} with body {}",
            row.case,
            row.code,
            answered.status,
            answered.body
        );
        // Where the shape declares a status of its own, that status is what must NOT reach
        // the wire — the assertion above would also hold for a front end that simply
        // forwarded it.
        if row.modeled_status != CLIENT_FAULT_STATUS {
            assert_ne!(
                answered.status, row.modeled_status,
                "case {:?}: the per-shape @httpError({}) must not reach the wire, got {}",
                row.case, row.modeled_status, answered.status
            );
        }
    }
}

/// The WHOLE sentence a READ of a memory the space does not serve is refused with: fixed
/// text naming no space, memory, actor or strategy, because the answer may not tell a
/// caller probing ids that a memory exists but is someone else's.
const MEMORY_NOT_FOUND_READ: &str = "No memory with the requested id exists in the space.";

/// The sentence a memory-plane WRITE that resolves no record is refused with: the fixed
/// text `No memory record ` and ` in `, with the request's own `memoryId` and `spaceId` as
/// its only variable parts, in that order.
fn memory_not_found_write(memory_id: &str, space_id: &str) -> String {
    format!("No memory record {memory_id} in {space_id}")
}

/// The scopes a request can narrow a memory-plane call with, each of which still resolves
/// the memory's OWN record while it exists: `actorId` and `strategyName` are both optional
/// and "Omit it to skip this check"
/// (`smithy_query(query="operation", operation="GetMemory,DeleteMemory")`). Once the record
/// is gone every one of them resolves nothing, so the refusal must not depend on which of
/// them the request carried.
fn deleted_record_scopes() -> Vec<(&'static str, Value)> {
    vec![
        ("no scope at all", json!({})),
        ("scoped to its own actor", json!({"actorId": ACTOR})),
        (
            "scoped to its own strategy",
            json!({"strategyName": STRATEGY}),
        ),
        (
            "scoped to its own actor and strategy",
            json!({"actorId": ACTOR, "strategyName": STRATEGY}),
        ),
    ]
}

/// A memory the space has already deleted is, on every later call that names it, refused at
/// the client-fault status this service answers every modelled client error at — NEVER at
/// the `@httpError(404)` its `ResourceNotFoundException` shape declares — with that class in
/// the body's `__type`, the read's one fixed sentence on `GetMemory` and the write's
/// sentence naming the request's own `memoryId` and `spaceId` on `DeleteMemory`.
///
/// The rows differ along what the rule generalises over: which space of the account the
/// request names (so the write sentence is checked against the id the REQUEST carried, not
/// against whichever space exists), and which of the optional scope members the request
/// narrows the call with. Each space keeps another memory the delete did not touch, so the
/// refusal is about the record and not about an empty space.
#[tokio::test]
async fn a_memory_the_space_deleted_is_refused_at_the_client_fault_status() {
    let emulator = Emulator::new();

    // More than one space of the same account, each declaring the strategy its memories
    // belong to.
    let mut spaces = Vec::new();
    for ordinal in 0..2 {
        let space_id = emulator
            .create_space(
                "setup",
                json!({
                    "name": format!("deleted record space {ordinal}"),
                    "memoryStrategies": [{"type": "SEMANTIC", "name": STRATEGY}],
                }),
            )
            .await;
        spaces.push(space_id);
    }
    emulator.bring_pending_due();

    for space_id in &spaces {
        // One memory per scope row, plus one the deletes never touch.
        let kept_id = emulator
            .create_memory("setup", space_id, "Keeps a window seat on long legs.")
            .await;
        let mut deleted_ids = Vec::new();
        for (case, _) in deleted_record_scopes() {
            deleted_ids.push(
                emulator
                    .create_memory("setup", space_id, &format!("Memory for {case}."))
                    .await,
            );
        }
        emulator.bring_indexing_due();
        for memory_id in &deleted_ids {
            emulator.delete_memory("setup", space_id, memory_id).await;
        }

        for ((scope_case, scope), memory_id) in deleted_record_scopes().into_iter().zip(&deleted_ids)
        {
            let case = format!("{scope_case} / {space_id}");
            let mut request = scope.clone();
            request["spaceId"] = json!(space_id);
            request["memoryId"] = json!(memory_id);

            // "A memory ... reads as not found: the operation returns
            // ResourceNotFoundException, as for a memory that was already deleted."
            let read = emulator.call("GetMemory", request.clone()).await;
            assert_eq!(
                (read.status, read.code().as_str()),
                (CLIENT_FAULT_STATUS, "ResourceNotFoundException"),
                "case {case:?}: expected GetMemory to answer HTTP {CLIENT_FAULT_STATUS} \
                 ResourceNotFoundException, got HTTP {} with body {}",
                read.status,
                read.body
            );
            assert_ne!(
                read.status, MODELED_NOT_FOUND_STATUS,
                "case {case:?}: the shape's own @httpError({MODELED_NOT_FOUND_STATUS}) must \
                 not reach the wire, got {}",
                read.status
            );
            assert_eq!(
                read.message(),
                MEMORY_NOT_FOUND_READ,
                "case {case:?}: the read of a deleted memory answers the one fixed sentence \
                 of its class, got {:?}",
                read.message()
            );

            // "Deleting a memory that no longer exists returns ResourceNotFoundException,
            // so the operation is not idempotent."
            let retried = emulator.call("DeleteMemory", request).await;
            assert_eq!(
                (retried.status, retried.code().as_str()),
                (CLIENT_FAULT_STATUS, "ResourceNotFoundException"),
                "case {case:?}: expected the repeated DeleteMemory to answer HTTP \
                 {CLIENT_FAULT_STATUS} ResourceNotFoundException, got HTTP {} with body {}",
                retried.status,
                retried.body
            );
            assert_ne!(
                retried.status, MODELED_NOT_FOUND_STATUS,
                "case {case:?}: the shape's own @httpError({MODELED_NOT_FOUND_STATUS}) must \
                 not reach the wire, got {}",
                retried.status
            );
            assert_eq!(
                retried.message(),
                memory_not_found_write(memory_id, space_id),
                "case {case:?}: the repeated delete names the two ids the request carried, \
                 got {:?}",
                retried.message()
            );
        }

        // The record the deletes never named is still served, so the refusals above are
        // about the deleted records rather than about a space that answers nothing.
        let kept = emulator
            .call(
                "GetMemory",
                json!({"spaceId": space_id, "memoryId": kept_id}),
            )
            .await;
        assert_eq!(
            (kept.status, kept.body["memory"]["memoryId"].as_str()),
            (200, Some(kept_id.as_str())),
            "case {:?}: the memory no delete named stays readable, got HTTP {} with body {}",
            format!("the kept memory of {space_id}"),
            kept.status,
            kept.body
        );
    }
}

/// The `eventId` values the delete-refusal rule is checked over: one row per form
/// `EventId` admits — `@length 1..128` and no pattern at all
/// (`smithy_query(query="operation", operation="DeleteEvent")`) — so the rule is checked
/// over the ids a caller can send, not only over the form this service mints.
fn absent_event_ids() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest admitted eventId", "a".to_string()),
        (
            "an id of the form this service mints",
            "ev-ffffffffffff".to_string(),
        ),
        ("an id carrying punctuation", "event_id-01.9".to_string()),
        ("the longest admitted eventId", "e".repeat(128)),
    ]
}

/// A delete that reaches no stored event is refused at the client-fault status this
/// service answers every modelled client error at, NEVER at the `@httpError(404)` its
/// `ResourceNotFoundException` shape declares, with that class in the body's `__type` and
/// the ids the request carried in the message.
///
/// The rows differ along what the rule generalises over: the form of the `eventId`, and
/// why the delete reaches nothing — an id the space never issued, an id of a record the
/// space held and has already deleted, and a scope that misses the stored event. Both ids
/// come from the request, so each case is asserted against its OWN pair rather than
/// against one run's values.
#[tokio::test]
async fn a_delete_that_reaches_no_event_is_refused_at_the_client_fault_status() {
    let emulator = Emulator::new();
    let space_id = emulator
        .create_space("setup", json!({"name": "delete refusal space"}))
        .await;
    emulator.bring_pending_due();
    let stored_event_id = emulator
        .create_event("setup", &space_id, "the customer asked for a refund")
        .await;
    let deleted_event_id = emulator
        .stored_then_deleted_event("setup", &space_id, "the customer changed the address")
        .await;

    let mut cases = absent_event_ids();
    cases.push(("an event this space has already deleted", deleted_event_id));

    for (case, event_id) in cases {
        let refused = emulator
            .call(
                "DeleteEvent",
                json!({"spaceId": space_id, "eventId": event_id}),
            )
            .await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            (CLIENT_FAULT_STATUS, "ResourceNotFoundException"),
            "case {case:?}: expected HTTP {CLIENT_FAULT_STATUS} ResourceNotFoundException, \
             got HTTP {} with body {}",
            refused.status,
            refused.body
        );
        assert_ne!(
            refused.status, MODELED_NOT_FOUND_STATUS,
            "case {case:?}: the shape's own @httpError({MODELED_NOT_FOUND_STATUS}) must not \
             reach the wire, got {}",
            refused.status
        );
        assert_eq!(
            refused.message(),
            format!("Event not found: spaceId={space_id}, eventId={event_id}"),
            "case {case:?}: the refusal names the ids the request carried, got {}",
            refused.body
        );
    }

    // A scope that misses the stored event is the same refusal, "as if the event did not
    // exist" — so it folds onto the same status too.
    let mismatched = emulator
        .call(
            "DeleteEvent",
            json!({
                "spaceId": space_id,
                "eventId": stored_event_id,
                "actorId": OTHER_ACTOR,
            }),
        )
        .await;
    assert_eq!(
        (mismatched.status, mismatched.code().as_str()),
        (CLIENT_FAULT_STATUS, "ResourceNotFoundException"),
        "case {:?}: expected HTTP {CLIENT_FAULT_STATUS} ResourceNotFoundException, got HTTP \
         {} with body {}",
        "a scope that misses the stored event",
        mismatched.status,
        mismatched.body
    );

    // The delete that DOES reach the event is unaffected by the fold: a success keeps the
    // operation's own success status.
    let removed = emulator
        .call(
            "DeleteEvent",
            json!({"spaceId": space_id, "eventId": stored_event_id}),
        )
        .await;
    assert_eq!(
        (removed.status, removed.body["eventId"].as_str()),
        (200, Some(stored_event_id.as_str())),
        "case {:?}: expected HTTP 200 answering the deleted id, got HTTP {} with body {}",
        "the delete that reaches the stored event",
        removed.status,
        removed.body
    );
}

/// The store is bounded, and the quota refusal — a `@httpError(402)` shape — folds the
/// same way.
#[tokio::test]
async fn the_quota_refusal_is_answered_with_the_same_status() {
    let emulator = Emulator::new();
    for ordinal in 0..osm_state::MAX_SPACES {
        emulator
            .create_space("quota setup", json!({"name": format!("quota{ordinal}")}))
            .await;
    }

    let refused = emulator
        .call("CreateSpace", json!({"name": "one too many"}))
        .await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (CLIENT_FAULT_STATUS, "ServiceQuotaExceededException"),
        "case {:?}: expected HTTP {CLIENT_FAULT_STATUS} ServiceQuotaExceededException, got {} \
         with body {}",
        "past the space quota",
        refused.status,
        refused.body
    );
}

/// A SERVER fault keeps the 5xx its shape declares: the fold is about the client class
/// only, so a client's retry classifier still sees a server fault as retryable.
#[test]
fn a_server_fault_keeps_its_own_status() {
    let server: GetSpaceError = GetSpaceErrorModeled::InternalServerException(
        osm_state::store_unreachable("GetSpace"),
    )
    .into();
    assert_eq!(
        server.http_status(),
        500,
        "case {:?}: a modelled server fault keeps its 5xx, got {}",
        "InternalServerException",
        server.http_status()
    );

    let client: GetSpaceError =
        GetSpaceErrorModeled::ResourceNotFoundException(osm_state::space_not_found(ABSENT_SPACE_ID))
            .into();
    assert_eq!(
        client.http_status(),
        CLIENT_FAULT_STATUS,
        "case {:?}: a modelled client fault folds onto {CLIENT_FAULT_STATUS}, got {}",
        "ResourceNotFoundException",
        client.http_status()
    );

    // The same channel, built from the shapes directly rather than through the state
    // module's refusal helpers, so the fold is a property of the channel and not of one
    // caller's payload.
    let bare_client: GetSpaceError =
        GetSpaceErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
            message: "Space not found: sp-0000000000aa".to_string(),
            resource_id: None,
            resource_type: None,
        })
        .into();
    let bare_server: GetSpaceError =
        GetSpaceErrorModeled::InternalServerException(InternalServerException {
            message: "the store could not be reached".to_string(),
        })
        .into();
    assert_eq!(
        (bare_client.http_status(), bare_server.http_status()),
        (CLIENT_FAULT_STATUS, 500),
        "case {:?}: expected ({CLIENT_FAULT_STATUS}, 500), got ({}, {})",
        "the channel itself",
        bare_client.http_status(),
        bare_server.http_status()
    );
}

/// The names the duplicate-name rule is checked over: one row per form `SpaceName`'s
/// modelled `^[a-zA-Z][a-zA-Z0-9 _-]*$` with `length 1..128` admits — the shortest name,
/// a name carrying spaces, one carrying both of the other admitted punctuation marks and a
/// digit, a mixed-case name, and a name of the greatest admitted length.
fn duplicate_name_rows() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest admitted name", "A".to_string()),
        ("a name with spaces", "space with spaces".to_string()),
        ("a name with punctuation and a digit", "a_b-c9".to_string()),
        ("a mixed-case name", "MixedCaseSpace".to_string()),
        ("the longest admitted name", format!("n{}", "a".repeat(127))),
    ]
}

/// A second create of a name the account already holds is refused with `ConflictException`
/// and the one sentence this service words that conflict with: the name taken from the
/// request and quoted, and the id of the space that already holds it.
#[tokio::test]
async fn a_name_already_in_use_is_refused_with_the_name_it_was_given() {
    let emulator = Emulator::new();

    for (index, (case, name)) in duplicate_name_rows().into_iter().enumerate() {
        let first_id = emulator.create_space(case, json!({"name": name})).await;

        // A DIFFERENT client token each time, so the retry is a fresh request rather than
        // an idempotent replay of the create that succeeded; half the rows carry none at
        // all, which is the other way a caller sends it.
        let mut retry = json!({"name": name});
        if index % 2 == 0 {
            retry["clientToken"] = json!(format!("retry-token-{index}"));
        }
        let refused = emulator.call("CreateSpace", retry).await;

        assert_eq!(
            (refused.status, refused.code().as_str()),
            (CLIENT_FAULT_STATUS, "ConflictException"),
            "case {case:?}: expected HTTP {CLIENT_FAULT_STATUS} ConflictException, got {} with \
             body {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            format!("A Space named '{name}' already exists in this account"),
            "case {case:?}: the conflict names the submitted name, got {:?}",
            refused.message()
        );
        assert_eq!(
            refused.body["resourceId"].as_str(),
            Some(first_id.as_str()),
            "case {case:?}: the conflict names the space that already holds the name, got \
             body {}",
            refused.body
        );
    }
}
