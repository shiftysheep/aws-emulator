// SPDX-License-Identifier: CC0-1.0

//! `CreateMemory` and `GetMemory`: the memory a caller writes directly to a strategy of a
//! space, and what a later read of it answers.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. Nothing here waits on the clock: the moves the
//! store owes (`CREATING` -> `ACTIVE`, and the indexing that makes a memory readable) are
//! brought due — or pushed out of reach — through the store itself, which is exactly what
//! the clock reaching or not reaching the stored due instant does.
//!
//! The rule under test: a memory written directly is persisted under the space's strategy
//! named in the request, takes its type from that strategy and its session from the
//! request or from the service, becomes readable only once indexing is due, and is then
//! rendered from the stored record for a read that stays inside the memory's own actor and
//! strategy. Each table row below is one input that rule covers; the recorded case is one
//! row of the first table.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor the memories below belong to.
const ACTOR: &str = "agent-a";

/// The message this service answers a client token reused with different request content
/// with: fixed text for the error class, the same for every create of this service that
/// takes an `@idempotencyToken`, carrying nothing from the request.
const TOKEN_REUSED_MESSAGE: &str = "clientToken reused with different request content";

/// Another actor of the same space, whose memories no read scoped to [`ACTOR`] may
/// answer.
const OTHER_ACTOR: &str = "agent-b";

/// The WHOLE sentence a read of a memory the space does not serve is refused with: fixed
/// text that names no space, memory, actor or strategy, so the answer cannot tell a caller
/// probing ids that a memory exists but is someone else's.
const NOT_FOUND_READ: &str = "No memory with the requested id exists in the space.";

/// The sentence a memory-plane write (a delete) that resolves no record is refused with:
/// the fixed text `No memory record ` and ` in `, with the request's own `memoryId` and
/// `spaceId` as its only variable parts — nothing else of the request goes in, so the
/// wording still cannot tell a caller probing ids whose memory it asked about.
fn not_found_write(memory_id: &str, space_id: &str) -> String {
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
    /// clock reaching it does.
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

    /// Push the indexing of every memory of every space out of reach, so a read of a
    /// memory that is still being indexed is observed without depending on how fast the
    /// host runs.
    fn defer_indexing(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            for memory in space.memories.values_mut() {
                memory.pending_index = Some(SystemTime::now() + Duration::from_secs(3600));
            }
        }
    }

    /// Put the space into `status` without waiting, so an operation on a space that is not
    /// ready can be observed.
    fn force_status(&self, space_id: &str, status: osm_state::SpaceStatus) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(space) = store.spaces.get_mut(space_id) {
            space.status = status;
            space.pending = None;
        }
    }

    /// The stored memory record, so a test can see what `CreateMemory` persisted beyond
    /// what it answered.
    fn stored_memory(
        &self,
        space_id: &str,
        memory_id: &str,
    ) -> Option<osm_state::memories::StoredMemory> {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(space_id)
            .and_then(|space| space.memories.get(memory_id))
            .cloned()
    }

    /// Bring the expiry of one stored memory into the past, the way the passage of time
    /// would.
    fn expire_memory(&self, space_id: &str, memory_id: &str) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(memory) = store
            .spaces
            .get_mut(space_id)
            .and_then(|space| space.memories.get_mut(memory_id))
        {
            memory.expires_at_millis = Some(0);
        }
    }

    /// A fresh `ACTIVE` space declaring `strategies`.
    async fn active_space(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateSpace", request).await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    async fn get_memory(&self, request: Value) -> Call {
        self.call("GetMemory", request).await
    }

    async fn delete_memory(&self, request: Value) -> Call {
        self.call("DeleteMemory", request).await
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

    fn assert_error(&self, case: &str, status: u16, code: &str) {
        assert_eq!(
            (self.status, self.code().as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got HTTP {} {:?} with body {}",
            self.status,
            self.code(),
            self.body
        );
    }

    /// The names a `ValidationException` blames, from its `fieldList`.
    fn blamed_fields(&self) -> Vec<String> {
        self.body
            .get("fieldList")
            .and_then(Value::as_array)
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(|field| field.get("name").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Whether `candidate` is a memory id this service minted: the `mem-` form `MemoryId`'s own
/// doc gives, inside the shape's modelled `length {min: 1, max: 128}`.
fn is_memory_id(candidate: &str) -> bool {
    let Some(suffix) = candidate.strip_prefix("mem-") else {
        return false;
    };
    !suffix.is_empty()
        && suffix.len() <= 124
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// Whether `candidate` satisfies `SessionId`'s modelled `^[a-zA-Z0-9][a-zA-Z0-9-_]*$` and
/// `length {min: 1, max: 255}`.
fn is_session_id(candidate: &str) -> bool {
    (1..=255).contains(&candidate.len())
        && candidate
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && candidate
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
}

/// One row of the round-trip table: a space's declared strategies, the strategy a memory
/// is written to, and what the request carries beside it.
struct RoundTrip {
    case: &'static str,
    strategies: Value,
    /// The strategy the memory names, and the type that strategy declares.
    name: &'static str,
    memory_type: &'static str,
    /// The session the request names, or `None` for one the service generates.
    session_id: Option<&'static str>,
    content: &'static str,
    metadata: Value,
}

/// A memory written directly is stored under the named strategy and read back from the
/// store — with its type taken from the strategy, its session from the request or the
/// service, and nothing readable until indexing is due.
#[tokio::test]
async fn create_memory_round_trips_through_get_memory() {
    // The rows differ along everything the rule generalises over: the strategy's type and
    // how its name was declared, whether the request names a session, the metadata, and
    // the length of the content (one character, and a long passage).
    let rows = [
        RoundTrip {
            case: "semantic-generated-strategy-name-and-session",
            strategies: json!([{"type": "SEMANTIC"}]),
            name: "semantic_1",
            memory_type: "SEMANTIC",
            session_id: None,
            content: "Prefers a window seat on long flights.",
            metadata: json!({}),
        },
        RoundTrip {
            case: "summary-named-strategy-and-session",
            strategies: json!([{"type": "SEMANTIC"}, {"type": "SUMMARY", "name": "weekly"}]),
            name: "weekly",
            memory_type: "SUMMARY",
            session_id: Some("session-from-the-caller"),
            content: "x",
            metadata: json!({"team": "agents"}),
        },
        RoundTrip {
            case: "custom-strategy-with-punctuated-name",
            strategies: json!([{
                "type": "CUSTOM",
                "name": "user.facts-v2_1",
                "configuration": {"extractionPrompt": "Extract the user's stated facts."},
            }]),
            name: "user.facts-v2_1",
            memory_type: "CUSTOM",
            session_id: Some("s1"),
            content: concat!(
                "The customer runs a fleet of delivery vans across three depots, ",
                "renews the lease every March, and asks for invoices as PDF.",
            ),
            metadata: json!({"team": "agents", "tier": "gold"}),
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let space_id = emulator
            .active_space(
                case,
                json!({"name": format!("space for {case}"), "memoryStrategies": row.strategies}),
            )
            .await;

        let mut request = json!({
            "spaceId": space_id,
            "name": row.name,
            "actorId": ACTOR,
            "content": row.content,
            "metadata": row.metadata,
        });
        if let Some(session_id) = row.session_id {
            request["sessionId"] = json!(session_id);
        }

        let created = emulator.call("CreateMemory", request).await;
        let detail = created.ok(case)["memory"].clone();

        let memory_id = detail["memoryId"].as_str().unwrap_or_default().to_string();
        assert!(
            is_memory_id(&memory_id),
            "case {case:?}: CreateMemory must mint a memoryId, got {detail}"
        );
        assert_eq!(
            detail["spaceId"],
            json!(space_id),
            "case {case:?}: the detail must name the space that owns the memory, got {detail}"
        );
        assert_eq!(
            detail["name"],
            json!(row.name),
            "case {case:?}: the detail must name the strategy the memory was written to, \
             got {detail}"
        );
        assert_eq!(
            detail["actorId"],
            json!(ACTOR),
            "case {case:?}: the detail must name the owning actor, got {detail}"
        );
        let session_id = detail["sessionId"].as_str().unwrap_or_default().to_string();
        match row.session_id {
            Some(named) => assert_eq!(
                session_id, named,
                "case {case:?}: a named session must be the session the memory belongs to, \
                 got {detail}"
            ),
            None => assert!(
                is_session_id(&session_id),
                "case {case:?}: the service must generate a session id, got {detail}"
            ),
        }

        // "The operation returns before the memory is searchable. The returned memoryId is
        // final, but until the memory is indexed, GetMemory ... returns
        // ResourceNotFoundException for it."
        let stored = emulator
            .stored_memory(&space_id, &memory_id)
            .unwrap_or_else(|| panic!("case {case:?}: CreateMemory must persist the memory"));
        assert!(
            stored.pending_index.is_some(),
            "case {case:?}: a freshly written memory must still owe its indexing, got {stored:?}"
        );
        emulator.defer_indexing();
        let unindexed = emulator
            .get_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
            .await;
        unindexed.assert_error(case, wire_http_status(404), "ResourceNotFoundException");

        // Once the clock owes the indexing, the memory reads back out of the store.
        emulator.bring_indexing_due();
        let read = emulator
            .get_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
            .await;
        let memory = read.ok(case)["memory"].clone();
        assert_eq!(
            memory["memoryId"],
            json!(memory_id),
            "case {case:?}: GetMemory must answer the memory CreateMemory minted, got {memory}"
        );
        assert_eq!(
            memory["memoryType"],
            json!(row.memory_type),
            "case {case:?}: the memory's type must come from its strategy, got {memory}"
        );
        assert_eq!(
            memory["strategyName"],
            json!(row.name),
            "case {case:?}: the memory must report the strategy it belongs to, got {memory}"
        );
        assert_eq!(
            memory["content"],
            json!(row.content),
            "case {case:?}: the memory text is stored as provided, got {memory}"
        );
        assert_eq!(
            memory["metadata"],
            row.metadata,
            "case {case:?}: the memory must carry the metadata it was written with, got {memory}"
        );
        assert_eq!(
            memory["systemMetadata"]["actorId"],
            json!(ACTOR),
            "case {case:?}: provenance must name the owning actor, got {memory}"
        );
        assert_eq!(
            memory["systemMetadata"]["sessionId"],
            json!(session_id),
            "case {case:?}: provenance must name the owning session, got {memory}"
        );
        assert_eq!(
            memory["systemMetadata"]["updatedAt"], memory["systemMetadata"]["createdAt"],
            "case {case:?}: updatedAt equals createdAt for a memory that was never updated, \
             got {memory}"
        );
    }
}

/// The strategies every client-token case below declares on its space.
fn token_case_strategies() -> Value {
    json!([
        {"type": "SEMANTIC", "name": "facts"},
        {"type": "SUMMARY", "name": "weekly"},
    ])
}

/// The request a client-token replay starts from.
fn token_case_request(space_id: &str) -> Value {
    json!({
        "spaceId": space_id,
        "name": "facts",
        "actorId": ACTOR,
        "content": "Books the aisle seat.",
        "metadata": {"team": "agents"},
        "clientToken": "replayed-token",
    })
}

/// A retried client token answers the first memory, and a token reused with any other
/// parameters conflicts.
#[tokio::test]
async fn create_memory_client_token_replay_returns_the_same_memory() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            "replay",
            json!({"name": "token space", "memoryStrategies": token_case_strategies()}),
        )
        .await;

    let first = emulator
        .call("CreateMemory", token_case_request(&space_id))
        .await;
    let first_detail = first.ok("replay")["memory"].clone();

    // "Within 2 hours of the first request, a retry with the same token returns the same
    // memoryId instead of creating a second memory ... If you omit sessionId, a retry with
    // the same token gets the same session."
    let replay = emulator
        .call("CreateMemory", token_case_request(&space_id))
        .await;
    assert_eq!(
        replay.ok("replay")["memory"],
        first_detail,
        "case \"replay\": a retried token must answer the first memory, got {}",
        replay.body
    );
    let stored = {
        let state = osm_state::service_state(&*emulator.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(&space_id)
            .map(|space| space.memories.len())
            .unwrap_or_default()
    };
    assert_eq!(
        stored, 1,
        "case \"replay\": a retried token must not write a second memory, the space holds \
         {stored}"
    );

    // "Reusing the token with a different name, content, metadata, actorId, or sessionId
    // fails with ConflictException." One row per member the doc names.
    let changed = [
        ("name", json!("weekly")),
        ("content", json!("Books the window seat.")),
        ("metadata", json!({"team": "ops"})),
        ("metadata-key-added", json!({"team": "agents", "tier": "gold"})),
        ("actorId", json!(OTHER_ACTOR)),
        ("sessionId", json!("session-from-the-caller")),
    ];
    for (member, value) in changed {
        let mut request = token_case_request(&space_id);
        let field = member.strip_suffix("-key-added").unwrap_or(member);
        request[field] = value;
        let conflicted = emulator.call("CreateMemory", request).await;
        conflicted.assert_error(member, wire_http_status(409), "ConflictException");
        assert_eq!(
            conflicted.message(),
            TOKEN_REUSED_MESSAGE,
            "case {member:?}: the token-reuse refusal carries this service's fixed wording \
             and echoes no request value, got {}",
            conflicted.body
        );
    }

    // "If you omit the token, each call creates a new memory."
    let untokened = json!({
        "spaceId": space_id,
        "name": "facts",
        "actorId": ACTOR,
        "content": "Books the aisle seat.",
    });
    let one = emulator.call("CreateMemory", untokened.clone()).await;
    let two = emulator.call("CreateMemory", untokened).await;
    assert_ne!(
        one.ok("no-token")["memory"]["memoryId"],
        two.ok("no-token")["memory"]["memoryId"],
        "case \"no-token\": every untokened call creates a new memory, got {} and {}",
        one.body,
        two.body
    );
}

/// A strategy name outside the form its doc states, or one the space does not declare, is
/// refused — and the name at the published bound is accepted.
#[tokio::test]
async fn create_memory_refuses_a_name_the_space_cannot_serve() {
    let emulator = Emulator::new();
    // 64 characters, the longest name `CreateMemory`'s `name` doc allows, declared on the
    // space so the bound itself is exercised rather than the declaration.
    let at_bound: String = "n".repeat(64);
    let past_bound: String = "n".repeat(65);
    let space_id = emulator
        .active_space(
            "names",
            json!({
                "name": "name space",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "facts"},
                    {"type": "SUMMARY", "name": at_bound},
                ],
            }),
        )
        .await;

    let write = |name: String| {
        let space_id = space_id.clone();
        let emulator = &emulator;
        async move {
            emulator
                .call(
                    "CreateMemory",
                    json!({
                        "spaceId": space_id,
                        "name": name,
                        "actorId": ACTOR,
                        "content": "Books the aisle seat.",
                    }),
                )
                .await
        }
    };

    // Each row is one way a name can be wrong: a well-formed name the space never
    // declared, a name past the documented length, and names outside the documented
    // character set (which starts with a letter or digit and allows only letters, digits,
    // periods, hyphens and underscores).
    let refused = [
        ("undeclared", "not-declared".to_string()),
        ("past-the-length-bound", past_bound),
        ("leading-hyphen", "-facts".to_string()),
        ("inner-space", "user facts".to_string()),
        ("colon", "user:facts".to_string()),
    ];
    for (case, name) in refused {
        let answered = write(name).await;
        answered.assert_error(case, 400, "ValidationException");
        assert_eq!(
            answered.blamed_fields(),
            vec!["name".to_string()],
            "case {case:?}: the refusal must blame the name member, got {}",
            answered.body
        );
    }

    let accepted = write(at_bound.clone()).await;
    let detail = accepted.ok("at-the-length-bound")["memory"].clone();
    assert_eq!(
        detail["name"],
        json!(at_bound),
        "case \"at-the-length-bound\": a 64-character declared name is accepted, got {detail}"
    );
}

/// Blank content is refused, however it is spelled.
#[tokio::test]
async fn create_memory_refuses_blank_content() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            "blank",
            json!({"name": "blank space", "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}]}),
        )
        .await;

    for (case, content) in [("space", " "), ("tabs-and-newlines", "\t\n "), ("wide", "   ")] {
        let answered = emulator
            .call(
                "CreateMemory",
                json!({
                    "spaceId": space_id,
                    "name": "facts",
                    "actorId": ACTOR,
                    "content": content,
                }),
            )
            .await;
        answered.assert_error(case, 400, "ValidationException");
        assert_eq!(
            answered.blamed_fields(),
            vec!["content".to_string()],
            "case {case:?}: the refusal must blame the content member, got {}",
            answered.body
        );
    }
}

/// A space that cannot take a memory answers for itself: one that does not exist is not
/// found, and one that has not finished what it is doing conflicts.
#[tokio::test]
async fn create_memory_refuses_a_space_that_cannot_take_it() {
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "CreateSpace",
            json!({
                "name": "status space",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
        )
        .await;
    let space_id = created.ok("status")["spaceId"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let write = |space_id: String| {
        let emulator = &emulator;
        async move {
            emulator
                .call(
                    "CreateMemory",
                    json!({
                        "spaceId": space_id,
                        "name": "facts",
                        "actorId": ACTOR,
                        "content": "Books the aisle seat.",
                    }),
                )
                .await
        }
    };

    // The space is still CREATING: `CreateSpace` returns before provisioning finishes.
    write(space_id.clone())
        .await
        .assert_error("creating", wire_http_status(409), "ConflictException");

    // A space no request ever created.
    write("sp-0123456789ab".to_string())
        .await
        .assert_error("unknown-space", wire_http_status(404), "ResourceNotFoundException");

    emulator.bring_pending_due();
    for (case, status) in [
        ("deleting", osm_state::SpaceStatus::Deleting),
        ("failed", osm_state::SpaceStatus::Failed),
    ] {
        emulator.force_status(&space_id, status);
        write(space_id.clone())
            .await
            .assert_error(case, wire_http_status(409), "ConflictException");
    }
}

/// One row of the scoped-read table: the `actorId` and `strategyName` a read names, and
/// whether the memory is the one the read is allowed to see.
struct ScopedRead {
    case: &'static str,
    actor_id: Option<&'static str>,
    strategy_name: Option<&'static str>,
    found: bool,
}

/// A read scoped to an actor or a strategy answers only a memory inside that scope; every
/// other read is answered as if the memory did not exist.
#[tokio::test]
async fn get_memory_is_scoped_to_its_actor_and_strategy() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            "scope",
            json!({
                "name": "scope space",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "facts"},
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
                "name": "facts",
                "actorId": ACTOR,
                "content": "Books the aisle seat.",
            }),
        )
        .await;
    let memory_id = created.ok("scope")["memory"]["memoryId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emulator.bring_indexing_due();

    let rows = [
        ScopedRead {
            case: "no-scope",
            actor_id: None,
            strategy_name: None,
            found: true,
        },
        ScopedRead {
            case: "its-own-actor",
            actor_id: Some(ACTOR),
            strategy_name: None,
            found: true,
        },
        ScopedRead {
            case: "its-own-strategy",
            actor_id: None,
            strategy_name: Some("facts"),
            found: true,
        },
        ScopedRead {
            case: "its-own-actor-and-strategy",
            actor_id: Some(ACTOR),
            strategy_name: Some("facts"),
            found: true,
        },
        ScopedRead {
            case: "another-actor",
            actor_id: Some(OTHER_ACTOR),
            strategy_name: None,
            found: false,
        },
        ScopedRead {
            case: "another-declared-strategy",
            actor_id: None,
            strategy_name: Some("weekly"),
            found: false,
        },
        ScopedRead {
            case: "its-actor-but-another-strategy",
            actor_id: Some(ACTOR),
            strategy_name: Some("weekly"),
            found: false,
        },
        ScopedRead {
            case: "a-strategy-the-space-never-declared",
            actor_id: None,
            strategy_name: Some("nowhere"),
            found: false,
        },
    ];

    for row in rows {
        let mut request = json!({"spaceId": space_id, "memoryId": memory_id});
        if let Some(actor_id) = row.actor_id {
            request["actorId"] = json!(actor_id);
        }
        if let Some(strategy_name) = row.strategy_name {
            request["strategyName"] = json!(strategy_name);
        }
        let answered = emulator.get_memory(request).await;
        if row.found {
            assert_eq!(
                answered.ok(row.case)["memory"]["memoryId"],
                json!(memory_id),
                "case {:?}: a read inside the memory's scope must answer it, got {}",
                row.case,
                answered.body
            );
        } else {
            answered.assert_error(row.case, wire_http_status(404), "ResourceNotFoundException");
            assert_eq!(
                answered.message(),
                NOT_FOUND_READ,
                "case {:?}: a read outside the memory's scope is answered as if the memory \
                 did not exist, got {}",
                row.case,
                answered.body
            );
        }
    }

    // A memory id the space never minted is answered the same way.
    let unknown = emulator
        .get_memory(json!({"spaceId": space_id, "memoryId": "mem-000000000000"}))
        .await;
    unknown.assert_error("unknown-memory", wire_http_status(404), "ResourceNotFoundException");
    assert_eq!(
        unknown.message(),
        NOT_FOUND_READ,
        "case \"unknown-memory\": a read of an id the space never minted is answered with \
         the same sentence, got {}",
        unknown.body
    );
}

/// A memory's expiry is set from the space's `memoryExpiryDays` when the memory is
/// written, and a memory past it reads as not found.
#[tokio::test]
async fn memory_expiry_comes_from_the_space_and_purges_the_memory() {
    // "How many days the space keeps each memory, from 0 to 3650, counted from when the
    // service writes the memory ... 0 means memories never expire. If you omit it,
    // memories never expire." The rows are the published bounds and one value between
    // them.
    let rows: [(&str, Option<i32>, Option<i64>); 4] = [
        ("omitted", None, None),
        ("zero-keeps-forever", Some(0), None),
        ("one-day", Some(1), Some(1)),
        ("the-maximum", Some(3650), Some(3650)),
    ];

    for (case, expiry_days, expected_days) in rows {
        let emulator = Emulator::new();
        let mut request = json!({
            "name": format!("expiry space {case}"),
            "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
        });
        if let Some(days) = expiry_days {
            request["memoryExpiryDays"] = json!(days);
        }
        let space_id = emulator.active_space(case, request).await;

        let created = emulator
            .call(
                "CreateMemory",
                json!({
                    "spaceId": space_id,
                    "name": "facts",
                    "actorId": ACTOR,
                    "content": "Books the aisle seat.",
                }),
            )
            .await;
        let memory_id = created.ok(case)["memory"]["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let stored = emulator
            .stored_memory(&space_id, &memory_id)
            .unwrap_or_else(|| panic!("case {case:?}: CreateMemory must persist the memory"));

        let expected = expected_days.map(|days| {
            stored.created_at_millis + days * osm_state::memories::MILLIS_PER_DAY
        });
        assert_eq!(
            stored.expires_at_millis, expected,
            "case {case:?}: the memory's expiry must be {expected:?}, got {:?}",
            stored.expires_at_millis
        );

        emulator.bring_indexing_due();
        emulator
            .get_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
            .await
            .ok(case);

        // A memory the clock has carried past its expiry reads as not found, and the
        // record is gone.
        emulator.expire_memory(&space_id, &memory_id);
        emulator
            .get_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
            .await
            .assert_error(case, wire_http_status(404), "ResourceNotFoundException");
        assert!(
            emulator.stored_memory(&space_id, &memory_id).is_none(),
            "case {case:?}: an expired memory must be purged from the store"
        );
    }
}

/// The metadata a space has used is shared by its events and its memories, so a memory's
/// keys count against the same ceiling and the reserved keys are refused the same way.
#[tokio::test]
async fn create_memory_metadata_shares_the_space_ceiling_and_reserved_keys() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            "metadata",
            json!({"name": "metadata space", "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}]}),
        )
        .await;

    for (case, key) in [
        ("amz-prefix", "x-amz-internal"),
        ("documentS3Source", "documentS3Source"),
        ("documentS3Url", "documentS3Url"),
    ] {
        let answered = emulator
            .call(
                "CreateMemory",
                json!({
                    "spaceId": space_id,
                    "name": "facts",
                    "actorId": ACTOR,
                    "content": "Books the aisle seat.",
                    "metadata": {key: "v"},
                }),
            )
            .await;
        answered.assert_error(case, 400, "ValidationException");
    }

    // A memory's keys join the space's own set, which is what the ceiling counts.
    let accepted = emulator
        .call(
            "CreateMemory",
            json!({
                "spaceId": space_id,
                "name": "facts",
                "actorId": ACTOR,
                "content": "Books the aisle seat.",
                "metadata": {"team": "agents"},
            }),
        )
        .await;
    accepted.ok("metadata");
    let keys: BTreeMap<String, ()> = {
        let state = osm_state::service_state(&*emulator.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(&space_id)
            .map(|space| {
                space
                    .metadata_keys
                    .iter()
                    .map(|key| (key.clone(), ()))
                    .collect()
            })
            .unwrap_or_default()
    };
    assert!(
        keys.contains_key("team"),
        "case \"metadata\": a memory's metadata keys must join the space's set, got {:?}",
        keys.keys().collect::<Vec<_>>()
    );
}

/// One row of the scoped-delete table: the scope a `DeleteMemory` narrows to, outside the
/// stored memory's own actor and strategy.
struct ScopedDelete {
    case: &'static str,
    actor_id: Option<&'static str>,
    strategy_name: Option<&'static str>,
}

/// A delete scoped outside the memory's own actor or strategy removes nothing and is
/// refused as if the memory did not exist; the owner's scope removes the record and
/// answers its id, after which the memory reads as not found and a retried delete is
/// refused too.
#[tokio::test]
async fn delete_memory_is_scoped_to_its_actor_and_strategy_and_removes_the_record() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            "scoped-delete",
            json!({
                "name": "scoped delete space",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "facts"},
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
                "name": "facts",
                "actorId": ACTOR,
                "content": "Books the aisle seat.",
            }),
        )
        .await;
    let memory_id = created.ok("scoped-delete")["memory"]["memoryId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emulator.bring_indexing_due();

    // The rows differ along what the scope rule generalises over: which member narrows the
    // read, whether the named strategy is one the space declares, and whether the actor is
    // the memory's own.
    let refused = [
        ScopedDelete {
            case: "another-actor",
            actor_id: Some(OTHER_ACTOR),
            strategy_name: None,
        },
        ScopedDelete {
            case: "another-declared-strategy",
            actor_id: None,
            strategy_name: Some("weekly"),
        },
        ScopedDelete {
            case: "its-actor-but-another-strategy",
            actor_id: Some(ACTOR),
            strategy_name: Some("weekly"),
        },
        ScopedDelete {
            case: "a-strategy-the-space-never-declared",
            actor_id: None,
            strategy_name: Some("nowhere"),
        },
    ];

    for row in refused {
        let mut request = json!({"spaceId": space_id, "memoryId": memory_id});
        if let Some(actor_id) = row.actor_id {
            request["actorId"] = json!(actor_id);
        }
        if let Some(strategy_name) = row.strategy_name {
            request["strategyName"] = json!(strategy_name);
        }
        let answered = emulator.delete_memory(request).await;
        answered.assert_error(row.case, wire_http_status(404), "ResourceNotFoundException");
        assert_eq!(
            answered.message(),
            not_found_write(&memory_id, &space_id),
            "case {:?}: a delete outside the memory's scope is refused as if the memory did \
             not exist, got {}",
            row.case,
            answered.body
        );

        // "and must leave the memory readable": the refusal removed nothing.
        let still_there = emulator
            .get_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
            .await;
        assert_eq!(
            still_there.ok(row.case)["memory"]["memoryId"],
            json!(memory_id),
            "case {:?}: a refused delete must leave the memory readable, got {}",
            row.case,
            still_there.body
        );
        assert!(
            emulator.stored_memory(&space_id, &memory_id).is_some(),
            "case {:?}: a refused delete must leave the stored record in place",
            row.case
        );
    }

    // A space this store holds no record for is reported as the space that is missing,
    // whatever memory the request names.
    let unknown_space = emulator
        .delete_memory(json!({"spaceId": "sp-0000000000ff", "memoryId": memory_id}))
        .await;
    unknown_space.assert_error("unknown-space", wire_http_status(404), "ResourceNotFoundException");
    assert_eq!(
        unknown_space.body.get("resourceType"),
        Some(&json!(osm_state::SPACE_RESOURCE_TYPE)),
        "case \"unknown-space\": the refusal must name the space as the resource that was \
         not found, got {}",
        unknown_space.body
    );

    // The owner's scope removes the record and answers the id of the record it removed.
    let deleted = emulator
        .delete_memory(json!({
            "spaceId": space_id,
            "memoryId": memory_id,
            "actorId": ACTOR,
            "strategyName": "facts",
        }))
        .await;
    assert_eq!(
        deleted.ok("owner")["memoryId"],
        json!(memory_id),
        "case \"owner\": the delete must answer the id of the memory it removed, got {}",
        deleted.body
    );
    assert!(
        emulator.stored_memory(&space_id, &memory_id).is_none(),
        "case \"owner\": the deleted memory must be gone from the store"
    );

    let after_delete = emulator
        .get_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
        .await;
    after_delete.assert_error("read-after-delete", wire_http_status(404), "ResourceNotFoundException");
    assert_eq!(
        after_delete.message(),
        NOT_FOUND_READ,
        "case \"read-after-delete\": the owner's read of a deleted memory is answered with \
         the same sentence as any other read of a memory the space does not serve, got {}",
        after_delete.body
    );

    // "Deleting a memory that no longer exists returns ResourceNotFoundException, so the
    // operation is not idempotent."
    let retried = emulator
        .delete_memory(json!({
            "spaceId": space_id,
            "memoryId": memory_id,
            "actorId": ACTOR,
            "strategyName": "facts",
        }))
        .await;
    retried.assert_error("retried-delete", wire_http_status(404), "ResourceNotFoundException");
    assert_eq!(
        retried.message(),
        not_found_write(&memory_id, &space_id),
        "case \"retried-delete\": a retried delete is refused, got {}",
        retried.body
    );

    // A space that has not finished provisioning serves none of its memories, so the
    // request is answered for the space.
    emulator.force_status(&space_id, osm_state::SpaceStatus::Creating);
    emulator
        .delete_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
        .await
        .assert_error("space-creating", wire_http_status(404), "ResourceNotFoundException");
}

/// Every reason the memory plane resolves no record for a well-formed request. The one
/// refusal class covers them all, so each must answer the same sentence.
#[derive(Clone, Copy, Debug)]
enum Unreachable {
    /// An id the space never minted.
    NeverMinted,
    /// A scope outside the memory's own actor.
    AnotherActor,
    /// A scope outside the memory's own strategy.
    AnotherStrategy,
    /// A memory whose indexing is not due yet.
    StillIndexing,
    /// A memory the clock has carried past its expiry.
    Expired,
    /// A memory an earlier delete removed.
    AlreadyDeleted,
}

/// However a memory fails to resolve, the refusal's message is the one sentence of its
/// operation's class: the read's names nothing of the request at all, and the write's
/// names the two ids the request itself supplied and nothing else.
#[tokio::test]
async fn memory_not_found_refusals_carry_nothing_from_the_request() {
    let rows = [
        Unreachable::NeverMinted,
        Unreachable::AnotherActor,
        Unreachable::AnotherStrategy,
        Unreachable::StillIndexing,
        Unreachable::Expired,
        Unreachable::AlreadyDeleted,
    ];

    for row in rows {
        let case = format!("{row:?}");
        let emulator = Emulator::new();
        let space_id = emulator
            .active_space(
                &case,
                json!({
                    "name": format!("not-found space {case}"),
                    "memoryStrategies": [
                        {"type": "SEMANTIC", "name": "facts"},
                        {"type": "SUMMARY", "name": "weekly"},
                    ],
                    "memoryExpiryDays": 1,
                }),
            )
            .await;

        let created = emulator
            .call(
                "CreateMemory",
                json!({
                    "spaceId": space_id,
                    "name": "facts",
                    "actorId": ACTOR,
                    "sessionId": "trip-planning",
                    "content": "Books the aisle seat.",
                }),
            )
            .await;
        let memory_id = created.ok(&case)["memory"]["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        emulator.bring_indexing_due();

        let mut request = json!({"spaceId": space_id, "memoryId": memory_id});
        match row {
            Unreachable::NeverMinted => request["memoryId"] = json!("mem-0000000000ff"),
            Unreachable::AnotherActor => request["actorId"] = json!(OTHER_ACTOR),
            Unreachable::AnotherStrategy => request["strategyName"] = json!("weekly"),
            Unreachable::StillIndexing => emulator.defer_indexing(),
            Unreachable::Expired => emulator.expire_memory(&space_id, &memory_id),
            Unreachable::AlreadyDeleted => {
                let removed = emulator
                    .delete_memory(json!({"spaceId": space_id, "memoryId": memory_id}))
                    .await;
                assert_eq!(
                    removed.ok(&case)["memoryId"],
                    json!(memory_id),
                    "case {case:?}: the delete that sets this case up must succeed, got {}",
                    removed.body
                );
            }
        }

        let read = emulator.get_memory(request.clone()).await;
        read.assert_error(&case, wire_http_status(404), "ResourceNotFoundException");
        assert_eq!(
            read.message(),
            NOT_FOUND_READ,
            "case {case:?}: every read of a memory the space does not serve answers one \
             fixed sentence, got {}",
            read.body
        );

        // The id the request named, which is the one the write refusal quotes.
        let requested_memory_id = request["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let deleted = emulator.delete_memory(request).await;
        deleted.assert_error(&case, wire_http_status(404), "ResourceNotFoundException");
        assert_eq!(
            deleted.message(),
            not_found_write(&requested_memory_id, &space_id),
            "case {case:?}: every delete of a memory the space does not serve answers one \
             sentence, naming the record and the space the request asked about, got {}",
            deleted.body
        );

        // Nothing of the request beyond the two ids it named itself may appear: the READ
        // discloses neither, and the WRITE discloses only those two.
        let scope = [ACTOR, OTHER_ACTOR, "facts", "weekly", "trip-planning"];
        for supplied in scope
            .into_iter()
            .chain([space_id.as_str(), requested_memory_id.as_str()])
        {
            assert!(
                !read.message().contains(supplied),
                "case {case:?}: the read refusal must not disclose {supplied:?}, got {:?}",
                read.message()
            );
        }
        for supplied in scope {
            assert!(
                !deleted.message().contains(supplied),
                "case {case:?}: the write refusal must not disclose {supplied:?}, got {:?}",
                deleted.message()
            );
        }
    }
}
