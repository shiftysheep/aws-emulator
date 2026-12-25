// SPDX-License-Identifier: CC0-1.0

//! WHERE a constraint broken inside a COLLECTION is reported, and what that clause nests.
//!
//! The rule under test: a constraint broken by one ELEMENT of a list, or by one VALUE of a
//! map, is reported at the COLLECTION MEMBER the model declares — never at the position the
//! validating walk found it at (`<list>.<position>.member`, `<map member>.<key>`), which is no
//! member of the model and, for a map, carries the caller's own key. The requirement that
//! clause states is the element shape's WHOLE declared constraint set, closed by the presence
//! requirement an element of a collection that is not `@sparse` carries, nested inside
//! `Member must satisfy constraint: [ … ]` for a list and
//! `Map value must satisfy constraint: [ … ]` for a map. So one offending element and three
//! are ONE validation error about one member, and a caller repairing the request is shown
//! every rule the value also has to satisfy.
//!
//! Whether such a clause QUOTES the collection is the value-half rule of this service, pinned
//! by `validation_clause_value_half`: the tagging surface quotes what the request carried, and
//! every other member states the requirement alone.
//!
//! Each row drives the service through the same `MultiServiceRouter` the emulator mounts, so
//! every request takes the production walk over the awsJson1_0 wire. The constraint sets below
//! are written out rather than computed, so a set read off the model differently fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// A `spaceId` of the modelled form: every row is refused before any handler runs, so no
/// space has to exist for the clause to be stated.
const SPACE: &str = "sp-0123456789ab";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// The status and body of one awsJson1_0 call.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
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
        let answered = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        (status, answered)
    }

    /// The message of the `ValidationException` `operation` answers `body` with.
    async fn refusal(&self, case: &str, operation: &str, body: Value) -> String {
        let (status, answered) = self.call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
        );
        let class = answered["__type"].as_str().unwrap_or_default();
        assert!(
            class.ends_with("ValidationException"),
            "case {case:?}: expected a ValidationException, got {class:?} with {answered:?}"
        );
        answered["message"].as_str().unwrap_or_default().to_string()
    }
}

/// An event payload the model admits, so a row's only fault is the one it is about.
fn payload() -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": [{"role": "USER", "content": {"text": "a turn"}}]
    }}}}})
}

/// `MetadataValue`'s whole declared set (`smithy_query` on `MetadataValue`: `@length` 0..256
/// and `@pattern ^[a-zA-Z0-9\s._:\/=+@-]*$`), as a clause at a MAP member nests it — the
/// expression without the whole-value anchors this service's clauses drop, and the presence
/// requirement closing the set.
fn metadata_value_set() -> String {
    "Map value must satisfy constraint: [Member must have length less than or equal to 256, \
     Member must have length greater than or equal to 0, Member must satisfy regular \
     expression pattern: [a-zA-Z0-9\\s._:\\/=+@-]*, Member must not be null]"
        .to_string()
}

/// The whole refusal a clause at `member` with no value half makes up.
fn withheld(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The whole refusal a clause at `member` quoting `collection` makes up.
fn quoting(member: &str, collection: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{collection}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// A constraint one of a map's VALUES broke is reported at the MAP MEMBER, with the value
/// shape's whole declared set.
///
/// The rows span what the rule generalises over: which operation carries the map (every one of
/// this model whose input declares a `MetadataMap` — the metadata a record is written with on
/// `CreateEvent`, `CreateMemory` and `UpdateMemory`, and the metadata a listing filters on,
/// which the model declares under another member name), which constraint of the value shape
/// was broken (its `@length` maximum and its `@pattern`), what the caller's key was spelled
/// like, and how many of the map's entries were at fault.
#[tokio::test]
async fn a_constraint_a_map_value_broke_is_stated_at_the_map_member() {
    let emulator = Emulator::new();
    let over_long = "v".repeat(257);
    let outside = "not a metadata value!";
    let rows: [(&str, &str, Value, String); 7] = [
        (
            "an event's metadata value past its maximum",
            "CreateEvent",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "payload": payload(),
                "metadata": {"label": over_long.clone()},
            }),
            withheld("metadata", &metadata_value_set()),
        ),
        (
            "an event's metadata value outside the expression",
            "CreateEvent",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "payload": payload(),
                "metadata": {"other-key": outside},
            }),
            withheld("metadata", &metadata_value_set()),
        ),
        (
            "an event's metadata value under a key spelled like a list position",
            "CreateEvent",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "payload": payload(),
                "metadata": {"1": over_long.clone()},
            }),
            withheld("metadata", &metadata_value_set()),
        ),
        (
            "two offending entries of one event's metadata map",
            "CreateEvent",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "payload": payload(),
                "metadata": {"label": over_long.clone(), "other-key": outside},
            }),
            withheld("metadata", &metadata_value_set()),
        ),
        (
            "a memory's metadata value past its maximum",
            "CreateMemory",
            json!({
                "spaceId": SPACE,
                "name": "semantic",
                "content": "the customer prefers email",
                "actorId": "actor-1",
                "metadata": {"label": over_long.clone()},
            }),
            withheld("metadata", &metadata_value_set()),
        ),
        (
            "an updated memory's metadata value outside the expression",
            "UpdateMemory",
            json!({
                "spaceId": SPACE,
                "memoryId": "mem-1",
                "metadata": {"label": outside},
            }),
            withheld("metadata", &metadata_value_set()),
        ),
        (
            "a listing's metadata filter value past its maximum",
            "ListEvents",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "sessionId": "session-1",
                "metadataFilters": {"phase": over_long.clone()},
            }),
            withheld("metadataFilters", &metadata_value_set()),
        ),
    ];
    for (case, operation, body, expected) in rows {
        let stated = emulator.refusal(case, operation, body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A constraint one ELEMENT of a list broke is reported at the LIST MEMBER, with the element
/// shape's whole declared set.
///
/// The rows span what the rule generalises over: which list carries the element (a top-level
/// one and one the model declares on a structure the input NESTS), which constraint the
/// element broke, which position of the list was at fault, how many of its elements were, and
/// whether the member is one whose clauses quote the collection the request carried.
///
/// The sets are the model's (`smithy_query` on `TagKeyList`, `ActorIdList`,
/// `BatchGetEventIdList` and `StrategyNameList`).
#[tokio::test]
async fn a_constraint_a_list_element_broke_is_stated_at_the_list_member() {
    let emulator = Emulator::new();
    let arn = service_com_amazonaws_opensearchmemory_opensearchmemory::state::space_arn(
        REGION, SPACE,
    );
    let long_key = "k".repeat(129);
    let long_id = "e".repeat(129);
    let tag_keys = "Member must satisfy constraint: [Member must have length less than or \
                    equal to 128, Member must have length greater than or equal to 1, Member \
                    must not be null]";
    let actor_ids = "Member must satisfy constraint: [Member must have length less than or \
                     equal to 255, Member must have length greater than or equal to 1, Member \
                     must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9-_]*, \
                     Member must not be null]";
    let event_ids = "Member must satisfy constraint: [Member must have length less than or \
                     equal to 128, Member must have length greater than or equal to 1, Member \
                     must not be null]";
    let strategy_names = "Member must satisfy constraint: [Member must have length less than \
                          or equal to 255, Member must have length greater than or equal to 1, \
                          Member must not be null]";
    let rows: [(&str, &str, Value, String); 6] = [
        (
            "the only tag key named, past its maximum",
            "UntagResource",
            json!({"resourceArn": arn, "tagKeys": [long_key.clone()]}),
            quoting("tagKeys", &format!("[{long_key}]"), tag_keys),
        ),
        (
            "an actor id under its minimum",
            "ListMemories",
            json!({"spaceId": SPACE, "actorIds": [""]}),
            withheld("actorIds", actor_ids),
        ),
        (
            "a later actor id outside the expression",
            "ListMemories",
            json!({"spaceId": SPACE, "actorIds": ["actor-1", "-leading-hyphen"]}),
            withheld("actorIds", actor_ids),
        ),
        (
            "two offending event ids of one batch",
            "BatchGetEvent",
            json!({"spaceId": SPACE, "eventIds": [long_id.clone(), ""]}),
            withheld("eventIds", event_ids),
        ),
        (
            "a strategy name of a selector the input nests",
            "ListMemories",
            json!({
                "spaceId": SPACE,
                "memoryStrategies": [{"memoryType": "SEMANTIC", "memoryStrategyNames": [""]}],
            }),
            withheld(
                "memoryStrategies.1.member.memoryStrategyNames",
                strategy_names,
            ),
        ),
        (
            "a strategy name of the SECOND selector",
            "ListMemories",
            json!({
                "spaceId": SPACE,
                "memoryStrategies": [
                    {"memoryType": "SEMANTIC"},
                    {"memoryType": "SUMMARY", "memoryStrategyNames": ["s".repeat(256)]},
                ],
            }),
            withheld(
                "memoryStrategies.2.member.memoryStrategyNames",
                strategy_names,
            ),
        ),
    ];
    for (case, operation, body, expected) in rows {
        let stated = emulator.refusal(case, operation, body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A collection whose every element is INSIDE its declared set reaches the handler rather
/// than a constraint clause: the refusals above are about values one step outside a bound,
/// and nothing about the grouping moves where a bound itself lies.
///
/// The rows sit ON each end of the bounds the sets above quote, so a set read off the model
/// one position out would refuse one of them.
#[tokio::test]
async fn a_collection_inside_its_declared_set_reaches_the_handler() {
    let emulator = Emulator::new();
    let rows: [(&str, &str, Value); 3] = [
        (
            "metadata values on both ends of the value bounds",
            "CreateEvent",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "payload": payload(),
                "metadata": {"label": "v".repeat(256), "other-key": ""},
            }),
        ),
        (
            "actor ids on both ends of the element bounds",
            "ListMemories",
            json!({"spaceId": SPACE, "actorIds": ["a", "a".repeat(255)]}),
        ),
        (
            "a strategy name of the greatest admitted length",
            "ListMemories",
            json!({
                "spaceId": SPACE,
                "memoryStrategies": [{
                    "memoryType": "SEMANTIC",
                    "memoryStrategyNames": ["s".repeat(255)],
                }],
            }),
        ),
    ];
    for (case, operation, body) in rows {
        let (status, answered) = emulator.call(operation, body).await;
        // The space itself is the first thing a handler of this service looks for, and no
        // space was created above — so the not-found refusal is proof the request got past
        // the boundary rather than being refused at it.
        let class = answered["__type"].as_str().unwrap_or_default();
        assert!(
            class.ends_with("ResourceNotFoundException"),
            "case {case:?}: expected the handler's own not-found refusal, got HTTP {status} \
             with {answered:?}"
        );
    }
}
