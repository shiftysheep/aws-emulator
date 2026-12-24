// SPDX-License-Identifier: CC0-1.0

//! What a space's memory strategies extract from the conversation events it ingests.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator mounts,
//! so each request takes the production walk (deserialize → validate → handle → serialize)
//! over the awsJson1_0 wire. Nothing here waits on the clock: the moves the store owes (a
//! space reaching `ACTIVE`, a strategy's idle extraction trigger, and the indexing that makes
//! a memory readable) are brought due through the store itself, which is exactly what the
//! clock reaching the stored due instant does.
//!
//! The rule under test: a space that declares a memory strategy extracts memories from the
//! conversation events it ingests — once that strategy's trigger fires, the pass writes the
//! memories the batched turns yield under the strategy's own name and type, owned by the
//! event's actor and session, naming the events they were derived from, and readable once
//! indexing is due. Each row below is one input the rule covers.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor the conversations below belong to.
const ACTOR: &str = "agent-a";

/// Another actor of the same space, whose memories the first actor's reads never see.
const OTHER_ACTOR: &str = "agent-b";

/// The session the conversations below belong to.
const SESSION: &str = "session-1";

/// The fact the user states in the conversations below, and the term a search looks for in
/// it.
const STATED_FACT: &str = "My cat is named Biscuit and she is four.";
const FACT_TERM: &str = "biscuit";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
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
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call { status, body }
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
                memory.pending_index = None;
            }
        }
    }

    /// Bring every waiting strategy's IDLE extraction trigger due, the way a conversation
    /// going quiet for its `idleTimeoutSeconds` would.
    fn bring_idle_extraction_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            for batch in space.extraction_batches.values_mut() {
                batch.idle_due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// A fresh `ACTIVE` space declaring `strategies`, named uniquely for the case.
    async fn active_space(&self, case: &str, strategies: Value) -> String {
        let created = self
            .call(
                "CreateSpace",
                json!({"name": format!("memory {case}"), "memoryStrategies": strategies}),
            )
            .await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    /// One stored event, answered with the `eventId` the service minted for it.
    async fn create_event(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateEvent", request).await;
        created.ok(case)["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The memories a space holds for `actor`, once everything due has been brought due.
    async fn list_memories(&self, case: &str, space_id: &str, actor: &str) -> Vec<Value> {
        self.bring_indexing_due();
        let listed = self
            .call(
                "ListMemories",
                json!({"spaceId": space_id, "actorIds": [actor], "maxResults": 100}),
            )
            .await;
        listed.ok(case)["memories"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The memories a search of `space_id` for `actor` matches on `term`.
    async fn search_memories(
        &self,
        case: &str,
        space_id: &str,
        actor: &str,
        term: &str,
    ) -> Vec<Value> {
        self.bring_indexing_due();
        let answered = self
            .call(
                "SearchMemories",
                json!({
                    "spaceId": space_id,
                    "actorId": actor,
                    "query": {"match": {"memory_text": term}},
                    "maxResults": 100,
                }),
            )
            .await;
        answered.ok(case)["memories"]
            .as_array()
            .cloned()
            .unwrap_or_default()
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
}

/// A `conversational` payload carrying the `role`/`text` turns given, in that order.
fn conversation(turns: &[(&str, &str)]) -> Value {
    let messages: Vec<Value> = turns
        .iter()
        .map(|(role, text)| json!({"role": role, "content": {"text": text}}))
        .collect();
    json!({"conversational": {"unified": {"source": {"object": {"messages": messages}}}}})
}

/// A `SEMANTIC` strategy that extracts as soon as two messages have accumulated.
fn semantic_strategy(name: &str) -> Value {
    json!({
        "type": "SEMANTIC",
        "name": name,
        "configuration": {"extractEveryNMessages": 2, "idleTimeoutSeconds": 5},
    })
}

/// The two-turn conversation the cases write: the user states a fact, the assistant replies.
fn stated_fact_turns() -> Vec<(&'static str, &'static str)> {
    vec![
        ("USER", STATED_FACT),
        ("ASSISTANT", "Biscuit sounds lovely, I will remember."),
    ]
}

/// A space declaring a `SEMANTIC` strategy turns a fact a user states in a conversation
/// event into a memory of that actor: listed under the strategy, searchable by its text with
/// a positive score, naming the event it came from, and readable in full with `GetMemory`.
#[tokio::test]
async fn a_semantic_strategy_turns_a_stated_fact_into_a_searchable_memory() {
    let case = "semantic extraction";
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(case, json!([semantic_strategy("user-facts")]))
        .await;
    let event_id = emulator
        .create_event(
            case,
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": SESSION,
                "payload": conversation(&stated_fact_turns()),
            }),
        )
        .await;

    let matched = emulator
        .search_memories(case, &space_id, ACTOR, FACT_TERM)
        .await;
    assert_eq!(
        matched.len(),
        1,
        "case {case:?}: expected the extracted fact to be searchable, got {matched:?}"
    );
    let hit = &matched[0];
    assert!(
        hit["content"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains(FACT_TERM),
        "case {case:?}: expected a memory mentioning the stated fact, got {hit}"
    );
    assert_eq!(
        hit["memoryType"], "SEMANTIC",
        "case {case:?}: expected the declaring strategy's type, got {hit}"
    );
    assert_eq!(
        hit["strategyName"], "user-facts",
        "case {case:?}: expected the declaring strategy's name, got {hit}"
    );
    assert!(
        hit["score"].as_f64().is_some_and(|score| score > 0.0),
        "case {case:?}: expected a positive relevance score, got {hit}"
    );
    assert_eq!(
        hit["sourceEventIds"],
        json!([event_id]),
        "case {case:?}: expected the originating event, got {hit}"
    );
    assert_eq!(
        hit["systemMetadata"]["actorId"], ACTOR,
        "case {case:?}: expected the event's actor, got {hit}"
    );
    assert_eq!(
        hit["systemMetadata"]["sessionId"], SESSION,
        "case {case:?}: expected the event's session, got {hit}"
    );

    // The same memory is listed, without its content, and reads back in full.
    let memory_id = hit["memoryId"].as_str().unwrap_or_default().to_string();
    let listed = emulator.list_memories(case, &space_id, ACTOR).await;
    assert_eq!(
        listed
            .iter()
            .map(|entry| entry["memoryId"].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>(),
        vec![memory_id.clone()],
        "case {case:?}: expected the listing to hold the extracted memory, got {listed:?}"
    );
    let read = emulator
        .call(
            "GetMemory",
            json!({"spaceId": space_id, "memoryId": memory_id}),
        )
        .await;
    assert_eq!(
        read.ok(case)["memory"]["content"], hit["content"],
        "case {case:?}: expected the same content a read answers, got {}",
        read.body
    );

    // "the service ... limits the search ... to the actor in actorId": another actor of the
    // same space has no memories of this conversation.
    let other = emulator
        .search_memories(case, &space_id, OTHER_ACTOR, FACT_TERM)
        .await;
    assert!(
        other.is_empty(),
        "case {case:?}: expected no memories for another actor, got {other:?}"
    );
}

/// Which events a strategy extracts from, and which leave the memory plane empty.
///
/// The rows differ along what the rule generalises over: whether the space declares a
/// strategy at all, whether the request asked for inference, what kind of payload the event
/// carries, and whether the conversation states anything.
#[tokio::test]
async fn only_an_inferred_conversation_of_a_declaring_space_is_extracted_from() {
    // (case, strategies, infer, payload, how many memories the actor ends up with)
    let rows: Vec<(&str, Value, Option<bool>, Value, usize)> = vec![
        (
            "a declaring space and a stated fact",
            json!([semantic_strategy("user-facts")]),
            None,
            conversation(&stated_fact_turns()),
            1,
        ),
        (
            // "Such a space stores the conversation events you send it ... but extracts no
            // memories and has none to search."
            "a space declaring no strategy",
            json!([]),
            None,
            conversation(&stated_fact_turns()),
            0,
        ),
        (
            // "Set it to false to store the event without extraction."
            "inference turned off",
            json!([semantic_strategy("user-facts")]),
            Some(false),
            conversation(&stated_fact_turns()),
            0,
        ),
        (
            "inference asked for explicitly",
            json!([semantic_strategy("user-facts")]),
            Some(true),
            conversation(&stated_fact_turns()),
            1,
        ),
        (
            // The triggers count messages and tokens of CONVERSATION, so a payload that
            // carries no turns accumulates nothing.
            "a structuredData payload",
            json!([semantic_strategy("user-facts")]),
            None,
            json!({"structuredData": {"source": {"json": {"cat": "Biscuit"}}}}),
            0,
        ),
        (
            // A question asks rather than states, so a SEMANTIC strategy extracts no fact
            // from it.
            "a conversation that only asks",
            json!([semantic_strategy("user-facts")]),
            None,
            conversation(&[
                ("USER", "What is my cat named?"),
                ("ASSISTANT", "Who knows?"),
            ]),
            0,
        ),
        (
            "two facts in one turn",
            json!([semantic_strategy("user-facts")]),
            None,
            conversation(&[
                ("USER", "My cat is named Biscuit. She sleeps on the sofa."),
                ("ASSISTANT", "Noted, thank you very much."),
            ]),
            2,
        ),
    ];

    for (case, strategies, infer, payload, expected) in rows {
        let emulator = Emulator::new();
        let space_id = emulator.active_space(case, strategies).await;
        let mut request = json!({
            "spaceId": space_id,
            "actorId": ACTOR,
            "sessionId": SESSION,
            "payload": payload,
        });
        if let Some(infer) = infer {
            request["infer"] = json!(infer);
        }
        emulator.create_event(case, request).await;
        let listed = emulator.list_memories(case, &space_id, ACTOR).await;
        assert_eq!(
            listed.len(),
            expected,
            "case {case:?}: expected {expected} extracted memories, got {listed:?}"
        );
    }
}

/// A conversation that has not reached a size trigger is extracted once it has been idle for
/// the strategy's `idleTimeoutSeconds` — the move the clock owes, materialised from the
/// stored due instant rather than waited for.
#[tokio::test]
async fn the_idle_trigger_extracts_what_accumulated() {
    let case = "idle trigger";
    let emulator = Emulator::new();
    // The documented default of 12 messages is never reached by the one turn below, so the
    // idle trigger is the only thing that can extract it.
    let space_id = emulator
        .active_space(
            case,
            json!([{"type": "SEMANTIC", "name": "user-facts", "configuration": {"idleTimeoutSeconds": 30}}]),
        )
        .await;
    emulator
        .create_event(
            case,
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": SESSION,
                "payload": conversation(&[("USER", STATED_FACT)]),
            }),
        )
        .await;

    let before = emulator.list_memories(case, &space_id, ACTOR).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected nothing extracted before a trigger fires, got {before:?}"
    );

    emulator.bring_idle_extraction_due();
    let after = emulator.list_memories(case, &space_id, ACTOR).await;
    assert_eq!(
        after.len(),
        1,
        "case {case:?}: expected the idle conversation to be extracted, got {after:?}"
    );
    assert_eq!(
        after[0]["strategyName"], "user-facts",
        "case {case:?}: expected the declaring strategy's name, got {}",
        after[0]
    );
}

/// Every strategy a space declares extracts for itself: one pass per strategy, each memory
/// carrying that strategy's name and the type it extracts.
#[tokio::test]
async fn every_declared_strategy_extracts_memories_of_its_own_type() {
    let case = "every declared strategy";
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            case,
            json!([
                semantic_strategy("user-facts"),
                {
                    "type": "SUMMARY",
                    "name": "session-summary",
                    "configuration": {"extractEveryNMessages": 2},
                },
                {
                    "type": "CUSTOM",
                    "name": "custom-notes",
                    "configuration": {
                        "extractEveryNMessages": 2,
                        "extractionPrompt": "Record everything either side says about pets.",
                    },
                },
            ]),
        )
        .await;
    emulator
        .create_event(
            case,
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": SESSION,
                "payload": conversation(&stated_fact_turns()),
            }),
        )
        .await;

    let listed = emulator.list_memories(case, &space_id, ACTOR).await;
    // Each row is one declared strategy and the type its memories must carry.
    for (strategy_name, memory_type, least) in [
        ("user-facts", "SEMANTIC", 1),
        ("session-summary", "SUMMARY", 1),
        ("custom-notes", "CUSTOM", 2),
    ] {
        let of_strategy: Vec<&Value> = listed
            .iter()
            .filter(|entry| entry["strategyName"] == strategy_name)
            .collect();
        assert!(
            of_strategy.len() >= least,
            "case {case:?}/{strategy_name}: expected at least {least} extracted memories, got \
             {of_strategy:?}"
        );
        for entry in of_strategy {
            assert_eq!(
                entry["memoryType"], memory_type,
                "case {case:?}/{strategy_name}: expected memoryType {memory_type}, got {entry}"
            );
        }
    }
}

/// A fact the actor states again is consolidated into the memory already holding it rather
/// than stored a second time, and the memory then names both events it was derived from.
#[tokio::test]
async fn a_restated_fact_is_consolidated_into_the_stored_memory() {
    let case = "consolidation";
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(case, json!([semantic_strategy("user-facts")]))
        .await;
    let first = emulator
        .create_event(
            case,
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": SESSION,
                "payload": conversation(&stated_fact_turns()),
            }),
        )
        .await;
    let second = emulator
        .create_event(
            case,
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": SESSION,
                "payload": conversation(&stated_fact_turns()),
            }),
        )
        .await;

    let matched = emulator
        .search_memories(case, &space_id, ACTOR, FACT_TERM)
        .await;
    assert_eq!(
        matched.len(),
        1,
        "case {case:?}: expected the restated fact to be consolidated into one memory, got \
         {matched:?}"
    );
    assert_eq!(
        matched[0]["sourceEventIds"],
        json!([first, second]),
        "case {case:?}: expected both events named as sources, got {}",
        matched[0]
    );
}
