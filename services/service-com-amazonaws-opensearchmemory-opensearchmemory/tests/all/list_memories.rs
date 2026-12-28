// SPDX-License-Identifier: CC0-1.0

//! `ListMemories`: which of a space's memories a query-less listing answers, in which
//! order, how it pages, and what it refuses.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. Nothing here waits on the clock: the moves the
//! store owes (`CREATING` -> `ACTIVE`, the indexing that makes a memory readable, and a
//! memory's expiry) are brought due — or pushed out of reach — through the store itself,
//! which is exactly what the clock reaching or not reaching the stored due instant does.
//!
//! The rule under test: a listing answers the space's stored memories that every filter
//! the request names admits (its selected strategies, and any of the actors and any of the
//! sessions it lists, combined by AND), sorted by the stored instant `sortBy` names in the
//! `sortOrder` direction, in pages of at most `maxResults` followed by a cursor that
//! resumes that one listing — and nothing of it is echoed from the request. Each table row
//! below is one input the rule covers.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor most seeded memories belong to.
const ACTOR: &str = "agent-a";

/// Another actor of the same space.
const OTHER_ACTOR: &str = "agent-b";

/// The instant the seeded memories' own instants are counted from.
const BASE_EPOCH_SECONDS: i64 = 1_767_225_600;

/// The status every modelled CLIENT fault of this service goes on the wire as: this
/// service speaks `awsJson1_0` and reports a modelled error's fault rather than the
/// per-shape `@httpError` code.
const CLIENT_FAULT_STATUS: u16 = 400;

/// `2026-01-01T00:00:00Z`-style text for an epoch second, the form this service renders a
/// modelled timestamp as on the wire.
fn iso(epoch_seconds: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(epoch_seconds)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("render the instant")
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
                memory.pending_index = None;
            }
        }
    }

    /// Push one memory's indexing out of reach, so a listing that must not see a memory
    /// still being indexed is observed without depending on how fast the host runs.
    fn defer_indexing(&self, space_id: &str, memory_id: &str) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.pending_index = Some(SystemTime::now() + Duration::from_secs(3600));
        });
    }

    /// Bring one memory's expiry into the past, the way the passage of time would.
    fn expire_memory(&self, space_id: &str, memory_id: &str) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.expires_at_millis = Some(0);
        });
    }

    /// Stamp one memory's instants, so a case about order reads instants it chose.
    fn stamp(&self, space_id: &str, memory_id: &str, created_seconds: i64, updated_seconds: i64) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.created_at_millis = created_seconds * 1000;
            memory.updated_at_millis = updated_seconds * 1000;
        });
    }

    fn with_memory(
        &self,
        space_id: &str,
        memory_id: &str,
        change: impl FnOnce(&mut osm_state::memories::StoredMemory),
    ) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(memory) = store
            .spaces
            .get_mut(space_id)
            .and_then(|space| space.memories.get_mut(memory_id))
        {
            change(memory);
        }
    }

    /// Put the space into `status` without waiting, so a listing of a space that no longer
    /// serves its memories can be observed.
    fn force_status(&self, space_id: &str, status: osm_state::SpaceStatus) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(space) = store.spaces.get_mut(space_id) {
            space.status = status;
            space.pending = None;
        }
    }

    /// A fresh `ACTIVE` space declaring `strategies`.
    async fn active_space(&self, case: &str, strategies: Value) -> String {
        let created = self
            .call(
                "CreateSpace",
                json!({"name": "agent memory", "memoryStrategies": strategies}),
            )
            .await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    /// One stored memory, answered with the `memoryId` the service minted for it.
    async fn create_memory(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateMemory", request).await;
        created.ok(case)["memory"]["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    async fn list(&self, request: Value) -> Call {
        self.call("ListMemories", request).await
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

    fn reason(&self) -> String {
        self.body
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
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

    fn entries(&self, case: &str) -> &Vec<Value> {
        self.ok(case)["memories"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: memories must be a list, got {}", self.body))
    }

    /// The `memoryId` of every entry, in the order the response lists them.
    fn listed_ids(&self, case: &str) -> Vec<String> {
        self.entries(case)
            .iter()
            .map(|entry| entry["memoryId"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The same ids, sorted, for a case that is about WHICH memories a listing answers
    /// rather than about their order.
    fn listed_set(&self, case: &str) -> Vec<String> {
        let mut ids = self.listed_ids(case);
        ids.sort();
        ids
    }

    fn next_token(&self) -> Option<String> {
        self.body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string)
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
}

/// The strategies every seeded space declares: two of one type, so a selector that names
/// the type alone and one that names a strategy of it answer differently.
fn strategies() -> Value {
    json!([
        {"type": "SEMANTIC", "name": "user-facts"},
        {"type": "SEMANTIC", "name": "trip-facts"},
        {"type": "SUMMARY", "name": "session-summary"},
    ])
}

/// One seeded memory: the strategy it is written to, who owns it, and the instants the
/// store carries for it.
struct Seed {
    name: &'static str,
    strategy: &'static str,
    actor: &'static str,
    session: &'static str,
    /// Seconds after [`BASE_EPOCH_SECONDS`] the record was created and last updated. The
    /// two orders are deliberately different, so a case about `sortBy` cannot pass by
    /// reading the wrong instant.
    created: i64,
    updated: i64,
}

/// The five memories every table below reads.
const SEEDS: [Seed; 5] = [
    Seed { name: "alpha", strategy: "user-facts", actor: ACTOR, session: "session-one", created: 0, updated: 120 },
    Seed { name: "beta", strategy: "user-facts", actor: ACTOR, session: "session-two", created: 60, updated: 240 },
    Seed { name: "gamma", strategy: "trip-facts", actor: ACTOR, session: "session-one", created: 120, updated: 60 },
    Seed { name: "delta", strategy: "session-summary", actor: OTHER_ACTOR, session: "session-two", created: 180, updated: 300 },
    Seed { name: "epsilon", strategy: "user-facts", actor: OTHER_ACTOR, session: "session-three", created: 240, updated: 180 },
];

/// The store every table below reads: one space holding [`SEEDS`], all indexed.
struct Seeded {
    emulator: Emulator,
    space_id: String,
    /// `memoryId` by the short name the cases use.
    memories: BTreeMap<&'static str, String>,
}

impl Seeded {
    async fn new(case: &str) -> Self {
        let emulator = Emulator::new();
        let space_id = emulator.active_space(case, strategies()).await;
        let mut memories = BTreeMap::new();
        for seed in &SEEDS {
            let memory_id = emulator
                .create_memory(
                    case,
                    json!({
                        "spaceId": space_id,
                        "name": seed.strategy,
                        "actorId": seed.actor,
                        "sessionId": seed.session,
                        "content": format!("the memory named {}", seed.name),
                        "metadata": {"topic": seed.name},
                    }),
                )
                .await;
            emulator.stamp(
                &space_id,
                &memory_id,
                BASE_EPOCH_SECONDS + seed.created,
                BASE_EPOCH_SECONDS + seed.updated,
            );
            memories.insert(seed.name, memory_id);
        }
        // "The operation returns before the memory is searchable": every seeded memory is
        // readable before the cases list it, except where a case defers one again.
        emulator.bring_indexing_due();
        Self {
            emulator,
            space_id,
            memories,
        }
    }

    fn id(&self, name: &str) -> String {
        self.memories
            .get(name)
            .unwrap_or_else(|| panic!("the seeded memory {name}"))
            .clone()
    }

    /// The ids the cases expect, in the order they name them.
    fn ids(&self, names: &[&str]) -> Vec<String> {
        names.iter().map(|name| self.id(name)).collect()
    }

    /// The same ids sorted, the way [`Call::listed_set`] sorts them.
    fn id_set(&self, names: &[&str]) -> Vec<String> {
        let mut ids = self.ids(names);
        ids.sort();
        ids
    }

    /// A listing of this space, with `request` merged over its `spaceId`.
    async fn list(&self, request: Value) -> Call {
        let mut body = json!({"spaceId": self.space_id, "maxResults": 100});
        for (member, value) in request.as_object().expect("an object request") {
            body[member] = value.clone();
        }
        self.emulator.list(body).await
    }
}

/// Every filter admits the memories it names, and two filters are combined by AND.
///
/// The rows differ along everything the filters generalise over: which member filters
/// (strategy selectors, actors, sessions), how many ids one filter names, a selector that
/// names a type alone against one that names strategies of that type, and two filters
/// together.
#[tokio::test]
async fn a_listing_answers_the_memories_its_filters_admit() {
    let case = "filters";
    let seeded = Seeded::new(case).await;
    let rows: [(&str, Value, &[&str]); 9] = [
        (
            "no filter lists every memory of the space",
            json!({}),
            &["alpha", "beta", "gamma", "delta", "epsilon"],
        ),
        (
            "one actor",
            json!({"actorIds": [ACTOR]}),
            &["alpha", "beta", "gamma"],
        ),
        (
            "two actors match either of them",
            json!({"actorIds": [ACTOR, OTHER_ACTOR]}),
            &["alpha", "beta", "gamma", "delta", "epsilon"],
        ),
        (
            "an actor the space holds no memory of",
            json!({"actorIds": ["agent-z"]}),
            &[],
        ),
        (
            "one session",
            json!({"sessionIds": ["session-one"]}),
            &["alpha", "gamma"],
        ),
        (
            "actor and session are combined by AND",
            json!({"actorIds": [ACTOR], "sessionIds": ["session-two"]}),
            &["beta"],
        ),
        (
            "a selector naming a type alone takes every strategy of that type",
            json!({"memoryStrategies": [{"memoryType": "SEMANTIC"}]}),
            &["alpha", "beta", "gamma", "epsilon"],
        ),
        (
            "a selector naming strategies of that type takes only those",
            json!({"memoryStrategies": [{"memoryType": "SEMANTIC", "memoryStrategyNames": ["trip-facts"]}]}),
            &["gamma"],
        ),
        (
            "a selector and an actor filter are combined by AND",
            json!({
                "memoryStrategies": [{"memoryType": "SEMANTIC", "memoryStrategyNames": ["user-facts"]}],
                "actorIds": [OTHER_ACTOR],
            }),
            &["epsilon"],
        ),
    ];
    for (row, request, expected) in rows {
        let listed = seeded.list(request).await;
        assert_eq!(
            listed.listed_set(row),
            seeded.id_set(expected),
            "case {row:?}: expected the memories {expected:?}, got {}",
            listed.body
        );
    }
}

/// A listing is ordered by the instant `sortBy` names in the `sortOrder` direction, and the
/// defaults are `CREATED_AT` and `DESC`.
#[tokio::test]
async fn a_listing_orders_the_memories_as_it_asks() {
    let case = "order";
    let seeded = Seeded::new(case).await;
    // The seeded records' creation order and update order are different, so each of the
    // four combinations is a different sequence.
    let rows: [(&str, Value, &[&str]); 6] = [
        (
            "the default is CREATED_AT DESC, most recent first",
            json!({}),
            &["epsilon", "delta", "gamma", "beta", "alpha"],
        ),
        (
            "CREATED_AT ASC",
            json!({"sortBy": "CREATED_AT", "sortOrder": "ASC"}),
            &["alpha", "beta", "gamma", "delta", "epsilon"],
        ),
        (
            "CREATED_AT DESC",
            json!({"sortBy": "CREATED_AT", "sortOrder": "DESC"}),
            &["epsilon", "delta", "gamma", "beta", "alpha"],
        ),
        (
            "UPDATED_AT ASC",
            json!({"sortBy": "UPDATED_AT", "sortOrder": "ASC"}),
            &["gamma", "alpha", "epsilon", "beta", "delta"],
        ),
        (
            "UPDATED_AT DESC",
            json!({"sortBy": "UPDATED_AT", "sortOrder": "DESC"}),
            &["delta", "beta", "epsilon", "alpha", "gamma"],
        ),
        (
            "sortOrder alone keeps the default sort field",
            json!({"sortOrder": "ASC"}),
            &["alpha", "beta", "gamma", "delta", "epsilon"],
        ),
    ];
    for (row, request, expected) in rows {
        let listed = seeded.list(request).await;
        assert_eq!(
            listed.listed_ids(row),
            seeded.ids(expected),
            "case {row:?}: expected the order {expected:?}, got {}",
            listed.body
        );
    }
}

/// A page holds at most `maxResults` memories and is followed by a cursor that resumes the
/// listing where it stopped; the last page carries none.
#[tokio::test]
async fn a_listing_pages_through_its_memories_in_order() {
    let case = "paging";
    let seeded = Seeded::new(case).await;
    // One row per page size the listing is walked with: a size that divides the five
    // memories unevenly, one that leaves a single last entry, and one larger than the
    // listing itself.
    for page_size in [1, 2, 3, 5, 100] {
        let row = format!("maxResults {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let request = match token.as_deref() {
                None => json!({"maxResults": page_size, "sortOrder": "ASC"}),
                Some(token) => {
                    json!({"maxResults": page_size, "sortOrder": "ASC", "nextToken": token})
                }
            };
            let listed = seeded.list(request).await;
            let page = listed.listed_ids(&row);
            assert!(
                page.len() <= page_size,
                "case {row:?}: expected at most {page_size} entries, got {}",
                page.len()
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= 10,
                "case {row:?}: expected the listing to be exhausted, got {pages} pages"
            );
            match listed.next_token() {
                Some(next) => token = Some(next),
                None => break,
            }
        }
        assert_eq!(
            walked,
            seeded.ids(&["alpha", "beta", "gamma", "delta", "epsilon"]),
            "case {row:?}: expected every memory once in creation order, got {walked:?}"
        );
    }
}

/// A page is resumed only by a cursor THIS listing issued: a token this service never
/// minted, one minted for another listing of the same space, and a re-cased copy of a real
/// one are all refused.
#[tokio::test]
async fn a_page_is_resumed_only_by_the_cursor_this_listing_issued() {
    let case = "cursors";
    let seeded = Seeded::new(case).await;

    let first = seeded.list(json!({"maxResults": 2})).await;
    let cursor = first
        .next_token()
        .unwrap_or_else(|| panic!("case {case:?}: expected a cursor, got {}", first.body));
    // The cursor of the unfiltered listing, presented to a listing narrowed to one actor,
    // names no position in THAT listing.
    let rows: [(&str, Value); 4] = [
        (
            "a token this service never minted",
            json!({"maxResults": 2, "nextToken": "not-a-token"}),
        ),
        (
            "a re-cased copy of a real cursor",
            json!({"maxResults": 2, "nextToken": cursor.to_uppercase()}),
        ),
        (
            "a cursor of another listing of the same space",
            json!({"maxResults": 2, "nextToken": cursor.clone(), "actorIds": [ACTOR]}),
        ),
        (
            "a cursor of another sort of the same listing",
            json!({"maxResults": 2, "nextToken": cursor.clone(), "sortOrder": "ASC"}),
        ),
    ];
    for (row, request) in rows {
        let refused = seeded.list(request).await;
        refused.assert_error(row, CLIENT_FAULT_STATUS, "ValidationException");
        assert_eq!(
            refused.reason(),
            "invalidNextToken",
            "case {row:?}: expected reason invalidNextToken, got {}",
            refused.body
        );
        assert_eq!(
            refused.blamed_fields(),
            vec!["nextToken".to_string()],
            "case {row:?}: expected nextToken blamed, got {}",
            refused.body
        );
    }

    // The same cursor DOES resume the listing it was issued for.
    let resumed = seeded
        .list(json!({"maxResults": 2, "nextToken": cursor}))
        .await;
    assert_eq!(
        resumed.listed_ids("resumed"),
        seeded.ids(&["gamma", "beta"]),
        "case resumed: expected the next page of the default order, got {}",
        resumed.body
    );
}

/// A memory the space no longer serves is left out, and a space that serves no memories is
/// refused.
#[tokio::test]
async fn a_memory_the_space_does_not_serve_is_left_out() {
    let case = "not served";
    let seeded = Seeded::new(case).await;

    // Still being indexed: "The operation returns before the memory is searchable."
    seeded
        .emulator
        .defer_indexing(&seeded.space_id, &seeded.id("alpha"));
    // Past its expiry: "Memories past their expiry ... are left out."
    seeded
        .emulator
        .expire_memory(&seeded.space_id, &seeded.id("beta"));
    // Deleted through the API.
    let deleted = seeded
        .emulator
        .call(
            "DeleteMemory",
            json!({"spaceId": seeded.space_id, "memoryId": seeded.id("gamma")}),
        )
        .await;
    deleted.ok(case);

    let listed = seeded.list(json!({})).await;
    assert_eq!(
        listed.listed_set(case),
        seeded.id_set(&["delta", "epsilon"]),
        "case {case:?}: expected only the memories the space still serves, got {}",
        listed.body
    );

    // A space the store holds no record for, and one whose collection cannot serve its
    // memories, answer the same refusal.
    let unknown = seeded
        .emulator
        .list(json!({"spaceId": "sp-0123456789ab"}))
        .await;
    unknown.assert_error("an unknown space", CLIENT_FAULT_STATUS, "ResourceNotFoundException");
    for status in [
        osm_state::SpaceStatus::Creating,
        osm_state::SpaceStatus::Deleting,
    ] {
        let row = format!("a space that is {}", status.as_str());
        seeded.emulator.force_status(&seeded.space_id, status);
        let refused = seeded.list(json!({})).await;
        refused.assert_error(&row, CLIENT_FAULT_STATUS, "ResourceNotFoundException");
    }
}

/// A selector naming a strategy the space does not declare of that type is refused, however
/// the name misses.
#[tokio::test]
async fn a_strategy_the_space_does_not_declare_is_refused() {
    let case = "undeclared strategies";
    let seeded = Seeded::new(case).await;
    // One character past `StrategyName`'s modelled `length {min: 1, max: 255}`.
    let over_long = "a".repeat(256);
    // The rows differ along how the name misses the space's declarations: no strategy of
    // that name at all, a declared name of ANOTHER type, a name longer than the modelled
    // `StrategyName` length (1..255), and one of several names in the same selector. Each
    // row carries the name the refusal must blame and the type the selector asked for it
    // under, or `None` where the name never reaches the handler because the modelled
    // constraint refuses it first.
    /// One row: the case, the request, and the name plus the memory type the refusal must
    /// blame — `None` where the name never reaches the handler because the modelled
    /// constraint refuses it first.
    type Row = (&'static str, Value, Option<(&'static str, &'static str)>);
    let rows: [Row; 4] = [
        (
            "a name the space declares nowhere",
            json!({"memoryStrategies": [{"memoryType": "SEMANTIC", "memoryStrategyNames": ["no-such-strategy"]}]}),
            Some(("no-such-strategy", "SEMANTIC")),
        ),
        (
            "a declared name of another type",
            json!({"memoryStrategies": [{"memoryType": "SUMMARY", "memoryStrategyNames": ["user-facts"]}]}),
            Some(("user-facts", "SUMMARY")),
        ),
        (
            "a name longer than the modelled 255 characters",
            json!({"memoryStrategies": [{"memoryType": "SEMANTIC", "memoryStrategyNames": [over_long]}]}),
            None,
        ),
        (
            "one bad name beside a declared one",
            json!({"memoryStrategies": [{
                "memoryType": "SEMANTIC",
                "memoryStrategyNames": ["user-facts", "no-such-strategy"],
            }]}),
            Some(("no-such-strategy", "SEMANTIC")),
        ),
    ];
    for (row, request, blamed) in rows {
        let refused = seeded.list(request).await;
        refused.assert_error(row, CLIENT_FAULT_STATUS, "ValidationException");
        let Some((name, memory_type)) = blamed else {
            continue;
        };
        // The one sentence this refusal class carries: the submitted name, quoted, and the
        // memory type the selector asked for it under — and nothing else of the request.
        assert_eq!(
            refused.message(),
            format!("No strategy named '{name}' of type {memory_type} exists in this space."),
            "case {row:?}: expected the undeclared-strategy sentence, got {}",
            refused.body
        );
        assert_eq!(
            refused.blamed_fields(),
            vec!["memoryStrategies".to_string()],
            "case {row:?}: expected memoryStrategies blamed, got {}",
            refused.body
        );
    }

    // A selector naming a strategy the space DOES declare is answered, so the refusals
    // above are about the name and not about selectors.
    let listed = seeded
        .list(json!({"memoryStrategies": [{
            "memoryType": "SEMANTIC",
            "memoryStrategyNames": ["user-facts", "trip-facts"],
        }]}))
        .await;
    assert_eq!(
        listed.listed_set("declared names"),
        seeded.id_set(&["alpha", "beta", "gamma", "epsilon"]),
        "case declared names: expected the memories of both strategies, got {}",
        listed.body
    );

    // The WRITE side, where the name is read from the `name` member and the request carries
    // no memory type — "the memory's type comes from that strategy" — is refused in the
    // words of ITS class instead: it names the member, the name, the space the request
    // looked in, and the one remedy a pre-formed memory has. The whole class is
    // `undeclared_strategy_refusals`'.
    let refused_write = seeded
        .emulator
        .call(
            "CreateMemory",
            json!({
                "spaceId": seeded.space_id,
                "name": "no-such-strategy",
                "actorId": ACTOR,
                "content": "Prefers the aisle seat.",
            }),
        )
        .await;
    refused_write.assert_error("the write side", CLIENT_FAULT_STATUS, "ValidationException");
    assert_eq!(
        refused_write.message(),
        format!(
            "name 'no-such-strategy' does not match any strategy declared on space {}; \
             declare the strategy before submitting a pre-formed memory to it",
            seeded.space_id
        ),
        "case {:?}: expected the write's undeclared-strategy sentence, got {}",
        "the write side",
        refused_write.body
    );
}

/// Each entry is rendered from the stored record: its id, the type of the strategy it was
/// written to, that strategy's name, its provenance and its tags — and never its content,
/// which "It doesn't include".
#[tokio::test]
async fn an_entry_renders_the_stored_memory() {
    let case = "entry";
    let seeded = Seeded::new(case).await;
    let listed = seeded.list(json!({"sortOrder": "ASC"})).await;
    let entries = listed.entries(case).clone();
    assert_eq!(
        entries.len(),
        SEEDS.len(),
        "case {case:?}: expected {} entries, got {}",
        SEEDS.len(),
        listed.body
    );
    for (seed, entry) in SEEDS.iter().zip(entries) {
        let row = seed.name;
        let expected_type = match seed.strategy {
            "session-summary" => "SUMMARY",
            _ => "SEMANTIC",
        };
        assert_eq!(
            entry["memoryId"].as_str().unwrap_or_default(),
            seeded.id(seed.name),
            "case {row:?}: expected the stored memoryId, got {entry}"
        );
        assert_eq!(
            entry["memoryType"].as_str().unwrap_or_default(),
            expected_type,
            "case {row:?}: expected the strategy's type {expected_type}, got {entry}"
        );
        assert_eq!(
            entry["strategyName"].as_str().unwrap_or_default(),
            seed.strategy,
            "case {row:?}: expected the strategy name {}, got {entry}",
            seed.strategy
        );
        assert_eq!(
            entry["metadata"]["topic"].as_str().unwrap_or_default(),
            seed.name,
            "case {row:?}: expected the stored metadata, got {entry}"
        );
        assert_eq!(
            entry["systemMetadata"]["actorId"].as_str().unwrap_or_default(),
            seed.actor,
            "case {row:?}: expected the owning actor {}, got {entry}",
            seed.actor
        );
        assert_eq!(
            entry["systemMetadata"]["sessionId"]
                .as_str()
                .unwrap_or_default(),
            seed.session,
            "case {row:?}: expected the owning session {}, got {entry}",
            seed.session
        );
        for (member, at) in [("createdAt", seed.created), ("updatedAt", seed.updated)] {
            let expected = iso(BASE_EPOCH_SECONDS + at);
            let actual = entry["systemMetadata"][member].as_str().unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {row:?}: expected {member} {expected}, got {entry}"
            );
        }
        assert!(
            entry.get("content").is_none(),
            "case {row:?}: expected no content member, got {entry}"
        );
    }
}

/// An empty space lists nothing and hands out no cursor.
#[tokio::test]
async fn a_space_with_no_memories_lists_nothing() {
    let case = "empty";
    let emulator = Emulator::new();
    let space_id = emulator.active_space(case, strategies()).await;
    let listed = emulator.list(json!({"spaceId": space_id})).await;
    assert!(
        listed.entries(case).is_empty(),
        "case {case:?}: expected no memories, got {}",
        listed.body
    );
    assert_eq!(
        listed.next_token(),
        None,
        "case {case:?}: expected no cursor, got {}",
        listed.body
    );
}
