// SPDX-License-Identifier: CC0-1.0

//! The documented create -> poll -> use flow of a space, and the bounds a listing's
//! metadata filter is held to.
//!
//! Two rules are pinned here, each over the class it holds for rather than over one
//! request:
//!
//! * A space is served by `GetSpace` from the instant `CreateSpace` answers — in the
//!   transient status the create reported, and then, once the move the clock owes comes
//!   due, in the settled one — WHATEVER configuration the create carried, including a
//!   create that carries none beyond the required name. From the settled status on, the
//!   space's own contents plane answers for it: an event written into it is listed back.
//!   `CreateSpace`'s own doc states the flow — "The operation returns before provisioning
//!   finishes, with status CREATING. Call GetSpace until the status is ACTIVE, and then
//!   use the space" — and nothing in it is conditional on an optional member, so the
//!   table below spans the optional configuration surface and every row must complete the
//!   same flow.
//! * `ListEvents`' `metadataFilters` is the modelled `MetadataMap` (`smithy_query
//!   query="shape" shape="MetadataMap"`: `length 0..15`, keys `MetadataKey` `length
//!   1..128`, values `MetadataValue` `length 0..256`), so a request inside every one of
//!   those bounds is SERVED and has its filter applied, and a request one past any of them
//!   is refused as a validation error. Those bounds are what the filter rows below walk.
//!
//! Neither rule is about how fast the host runs: the status move is brought due through
//! the store and then POLLED for, so nothing waits on the wall clock.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// How long a poll loop waits for the move the clock owes before giving up. Deliberately
/// far larger than `osm_state::TRANSITION_SPAN`, so a loaded machine cannot fail it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long that poll loop pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The actor and session every event below belongs to.
const ACTOR: &str = "actor1";
const SESSION: &str = "session1";

/// The largest `metadataFilters` map `ListEvents` accepts: `MetadataMap`'s modelled
/// `length {min: 0, max: 15}`.
const MAX_FILTER_PAIRS: usize = 15;

/// The longest `metadataFilters` key and value: `MetadataKey`'s modelled `length {min: 1,
/// max: 128}` and `MetadataValue`'s `length {min: 0, max: 256}`.
const MAX_FILTER_KEY_LEN: usize = 128;
const MAX_FILTER_VALUE_LEN: usize = 256;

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

    /// Bring every status move the clock owes due, the way the passage of time would: the
    /// due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does, and the next operation materialises the move.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
            for memory in space.memories.values_mut() {
                if memory.pending_index.is_some() {
                    memory.pending_index = Some(SystemTime::UNIX_EPOCH);
                }
            }
        }
    }

    async fn get_space(&self, space_id: &str) -> Call {
        self.call("GetSpace", json!({"spaceId": space_id})).await
    }

    async fn list_events(&self, space_id: &str, filters: Value) -> Call {
        let mut request = json!({
            "spaceId": space_id,
            "actorId": ACTOR,
            "sessionId": SESSION,
            "sortOrder": "ASC",
        });
        if !filters.is_null() {
            request["metadataFilters"] = filters;
        }
        self.call("ListEvents", request).await
    }

    /// Look at `GetSpace` until it reports `want`, or until [`SETTLE_DEADLINE`] passes.
    /// Waits for the CONDITION, never for a span of the wall clock.
    async fn poll_until_status(&self, case: &str, space_id: &str, want: &str) {
        let started = Instant::now();
        loop {
            let got = self.get_space(space_id).await;
            if got.status == 200 && got.body["status"].as_str() == Some(want) {
                return;
            }
            assert!(
                started.elapsed() < SETTLE_DEADLINE,
                "case {case:?}: GetSpace never reported status {want}; last answer was \
                 HTTP {} with body {}",
                got.status,
                got.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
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

    /// The `eventId`s of a listing, in the order it answered them.
    fn event_ids(&self) -> Vec<String> {
        self.body["events"]
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .map(|event| event["eventId"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Whether `candidate` satisfies `SpaceId`'s modelled `^sp-[a-f0-9]{12}$`.
fn is_space_id(candidate: &str) -> bool {
    let Some(hex) = candidate.strip_prefix("sp-") else {
        return false;
    };
    hex.len() == 12
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// A `conversational` payload carrying one `role`/`text` turn.
fn conversational_payload(role: &str, text: &str) -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": [{"role": role, "content": {"text": text}}]
    }}}}})
}

/// One create request per kind of configuration `CreateSpace` takes beside the required
/// name: none at all, each optional member on its own at a bound the model declares, and
/// the whole surface at once.
fn create_shapes() -> Vec<(&'static str, Value)> {
    vec![
        ("no optional configuration at all", json!({"name": "plain flow space"})),
        (
            "tags and a client token",
            json!({
                "name": "tagged flow space",
                "tags": [{"key": "team", "value": "agents"}],
                "clientToken": "7c1f0b24-flow",
            }),
        ),
        (
            "an empty strategy list",
            json!({"name": "strategyless flow space", "memoryStrategies": []}),
        ),
        (
            "one memory strategy",
            json!({
                "name": "semantic flow space",
                "memoryStrategies": [{"type": "SEMANTIC"}],
            }),
        ),
        (
            "event retention at its low bound",
            json!({"name": "short retention flow space", "eventExpiryDays": 1}),
        ),
        (
            "memories that never expire",
            json!({"name": "unexpiring flow space", "memoryExpiryDays": 0}),
        ),
        (
            "the whole configuration",
            json!({
                "name": "configured flow space",
                "memoryStrategies": [{"type": "SEMANTIC"}, {"type": "SUMMARY", "name": "weekly"}],
                "eventExpiryDays": 365,
                "memoryExpiryDays": 3650,
                "extractionModelId": "anthropic.claude-opus-5-5",
                "encryptionConfiguration": {
                    "kmsKeyArn": "arn:aws:kms:us-west-2:000000000000:key/k1"
                },
                "tags": [{"key": "env", "value": "test"}],
                "clientToken": "41b9e2d6-flow",
            }),
        ),
    ]
}

/// `CreateSpace` -> `GetSpace` until `ACTIVE` -> use the space: the whole documented flow,
/// for every shape of create request, against ONE store, so the rule holds for the second
/// and later spaces an account holds as well as for the first id this service mints.
#[tokio::test]
async fn every_shape_of_create_is_served_by_the_read_and_then_usable() {
    let emulator = Emulator::new();

    for (case, request) in create_shapes() {
        let created = emulator.call("CreateSpace", request).await;
        let create_body = created.ok(case).clone();
        let space_id = create_body["spaceId"].as_str().unwrap_or_default().to_string();
        assert!(
            is_space_id(&space_id),
            "case {case:?}: CreateSpace must answer an id of the modelled form \
             ^sp-[a-f0-9]{{12}}$, got {:?}",
            create_body["spaceId"]
        );
        assert_eq!(
            create_body["status"].as_str(),
            Some("CREATING"),
            "case {case:?}: CreateSpace returns before provisioning finishes, got body \
             {create_body}"
        );

        // The very next read serves the space, in the status the create reported, and
        // every member the read's output declares required is the create's own.
        let read = emulator.get_space(&space_id).await;
        let read_body = read.ok(case).clone();
        assert_eq!(
            read_body["status"].as_str(),
            Some("CREATING"),
            "case {case:?}: the first read of a just-created space reports CREATING, got \
             body {read_body}"
        );
        for member in ["spaceId", "arn", "name", "createdAt"] {
            assert_eq!(
                read_body[member], create_body[member],
                "case {case:?}: GetSpace must report the same {member} CreateSpace did, \
                 got {} against {}",
                read_body[member], create_body[member]
            );
        }

        // The move the clock owes, brought due through the store and then polled for.
        emulator.bring_pending_due();
        emulator.poll_until_status(case, &space_id, "ACTIVE").await;

        // "and then use the space": the contents plane answers for it, and what it wrote
        // is what the listing reads back.
        let written = emulator
            .call(
                "CreateEvent",
                json!({
                    "spaceId": space_id,
                    "actorId": ACTOR,
                    "sessionId": SESSION,
                    "payload": conversational_payload("USER", "where did we leave off?"),
                    "metadata": {"phase": "first"},
                }),
            )
            .await;
        let event_id = written.ok(case)["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !event_id.is_empty(),
            "case {case:?}: CreateEvent must answer the eventId it minted, got body {}",
            written.body
        );

        let listed = emulator.list_events(&space_id, Value::Null).await;
        listed.ok(case);
        assert_eq!(
            listed.event_ids(),
            vec![event_id.clone()],
            "case {case:?}: the space lists back the event written into it, got body {}",
            listed.body
        );
    }
}

/// A `metadataFilters` map of `pairs` pairs, the first of which is `(key, value)` and the
/// rest of which match nothing.
fn filters_of(pairs: usize, key: &str, value: &str) -> Value {
    let mut map = serde_json::Map::new();
    if pairs > 0 {
        map.insert(key.to_string(), json!(value));
    }
    for extra in 1..pairs {
        map.insert(format!("unmatched{extra}"), json!("none"));
    }
    Value::Object(map)
}

/// Every operation of this service that WRITES a metadata map holds its keys to the one key
/// shape the model declares, and so does the one that filters on it: a key outside
/// `MetadataKey` is refused wherever the map arrives, and a key inside it is written.
///
/// The rows span both axes of the rule: the operations that take such a map, and each part
/// of the key shape a key can break.
#[tokio::test]
async fn every_metadata_map_is_held_to_the_same_key_shape() {
    let emulator = Emulator::new();
    let case = "written metadata keys";

    let created = emulator
        .call(
            "CreateSpace",
            json!({
                "name": "metadata key space",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "notes"}],
            }),
        )
        .await;
    let space_id = created.ok(case)["spaceId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emulator.bring_pending_due();
    emulator.poll_until_status(case, &space_id, "ACTIVE").await;

    let minted = emulator
        .call(
            "CreateMemory",
            json!({
                "spaceId": space_id,
                "name": "notes",
                "content": "the memory's content",
                "actorId": ACTOR,
            }),
        )
        .await;
    let memory_id = minted.ok(case)["memory"]["memoryId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // A memory is readable once its indexing is due, which the clock owes and nothing waits
    // for.
    emulator.bring_pending_due();

    // Every input member of this service that targets `MetadataMap`
    // (`smithy_query query="operation"` over each: `CreateEvent.metadata`,
    // `CreateMemory.metadata`, `UpdateMemory.metadata`, `ListEvents.metadataFilters`), with
    // one well-formed value under whatever key a row puts there.
    //
    /// One member a metadata map arrives on: the operation that takes it, the member a
    /// clause about it names, and the request carrying that map.
    type MetadataMember<'a> = (&'a str, &'a str, &'a dyn Fn(&str) -> Value);

    let members: [MetadataMember<'_>; 4] = [
        ("CreateEvent", "metadata", &|metadata: &str| {
            json!({
                "spaceId": "",
                "actorId": ACTOR,
                "sessionId": SESSION,
                "payload": conversational_payload("USER", "a turn"),
                "metadata": serde_json::from_str::<Value>(metadata).expect("the map"),
            })
        }),
        ("CreateMemory", "metadata", &|metadata: &str| {
            json!({
                "spaceId": "",
                "name": "",
                "content": "another memory's content",
                "actorId": ACTOR,
                "metadata": serde_json::from_str::<Value>(metadata).expect("the map"),
            })
        }),
        ("UpdateMemory", "metadata", &|metadata: &str| {
            json!({
                "spaceId": "",
                "memoryId": "",
                "metadata": serde_json::from_str::<Value>(metadata).expect("the map"),
            })
        }),
        ("ListEvents", "metadataFilters", &|metadata: &str| {
            json!({
                "spaceId": "",
                "actorId": ACTOR,
                "sessionId": SESSION,
                "metadataFilters": serde_json::from_str::<Value>(metadata).expect("the map"),
            })
        }),
    ];

    // (what the key exercises, the key, whether the key shape admits it). The bounds and the
    // alphabet are the model's: `MetadataKey` is `@length 1..128` over `^[a-zA-Z0-9_-]+$`.
    let keys: [(&str, String, bool); 6] = [
        ("a key inside the key shape", "phase_1-A".to_string(), true),
        ("a key at the length maximum", "k".repeat(MAX_FILTER_KEY_LEN), true),
        (
            "a key one character past the maximum",
            "k".repeat(MAX_FILTER_KEY_LEN + 1),
            false,
        ),
        ("an empty key", String::new(), false),
        ("a key carrying a dot", "phase.one".to_string(), false),
        ("a key carrying a space", "phase one".to_string(), false),
    ];

    for (operation, member, request_of) in members {
        for (what, key, admitted) in &keys {
            let case = format!("{operation}.{member} with {what}");
            let map = json!({ key.clone(): "v" }).to_string();
            let mut request = request_of(&map);
            request["spaceId"] = json!(space_id);
            if operation == "CreateMemory" {
                request["name"] = json!("notes");
            }
            if operation == "UpdateMemory" {
                request["memoryId"] = json!(memory_id);
            }
            let answered = emulator.call(operation, request).await;
            if *admitted {
                answered.ok(&case);
                continue;
            }
            assert_eq!(
                (answered.status, answered.code().as_str()),
                (wire_http_status(400), "ValidationException"),
                "case {case:?}: a key outside the key shape is refused as a validation \
                 error, got HTTP {} {:?} with body {}",
                answered.status,
                answered.code(),
                answered.body
            );
            let message = answered.message();
            assert!(
                message.contains(member) && message.contains("Map keys must satisfy constraint:"),
                "case {case:?}: the clause names the map member and what a key of it must \
                 satisfy, got {message:?}"
            );
        }
    }
}

/// One `ListEvents` metadata-filter row: the filter it sends, and what the modelled bounds
/// say about it.
struct FilterRow {
    case: &'static str,
    filters: Value,
    /// Whether the bounds admit this filter, so the call is served rather than refused.
    served: bool,
    /// For a refusal, the text the clause has to carry: the member it is about and the
    /// requirement whichever bound the filter crossed states.
    stated: Vec<String>,
    /// For a served call, whether the one stored event satisfies the filter.
    matches: bool,
}

/// What a clause about the MAP's own length states, over `limit` ([`MAX_FILTER_PAIRS`]).
fn map_length_clause(limit: usize) -> Vec<String> {
    vec![
        "metadataFilters".to_string(),
        format!("Member must have length less than or equal to {limit}"),
    ]
}

/// What a clause about one of the map's KEYS states: the key shape's whole declared set,
/// which is the same sentence whichever of its constraints a key broke.
fn map_key_clause() -> Vec<String> {
    vec![
        "metadataFilters".to_string(),
        format!(
            "Map keys must satisfy constraint: [Member must have length less than or equal \
             to {MAX_FILTER_KEY_LEN}, Member must have length greater than or equal to 1, \
             Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+]"
        ),
    ]
}

/// What a clause about one of the map's VALUES states: the value shape's whole declared set,
/// stated at the MAP MEMBER — the same sentence whichever of its constraints a value broke,
/// and whichever key that value was held under, so one offending map is one validation error.
fn map_value_clause() -> Vec<String> {
    vec![
        "metadataFilters".to_string(),
        format!(
            "Map value must satisfy constraint: [Member must have length less than or equal \
             to {MAX_FILTER_VALUE_LEN}, Member must have length greater than or equal to 0, \
             Member must satisfy regular expression pattern: [a-zA-Z0-9\\s._:\\/=+@-]*, \
             Member must not be null]"
        ),
    ]
}

/// `ListEvents` serves every filter inside the bounds `MetadataMap` declares, applies it,
/// and refuses one that is a single pair, character or key past any of them.
#[tokio::test]
async fn a_listings_metadata_filter_is_bounded_as_the_model_declares() {
    let emulator = Emulator::new();
    let case = "metadata filter bounds";

    let created = emulator
        .call("CreateSpace", json!({"name": "filter bounds space"}))
        .await;
    let space_id = created.ok(case)["spaceId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emulator.bring_pending_due();
    emulator.poll_until_status(case, &space_id, "ACTIVE").await;

    let at_key_bound = "k".repeat(MAX_FILTER_KEY_LEN);
    let at_value_bound = "v".repeat(MAX_FILTER_VALUE_LEN);
    let written = emulator
        .call(
            "CreateEvent",
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": SESSION,
                "payload": conversational_payload("USER", "a turn to filter for"),
                "metadata": {"phase": "odd", at_key_bound.clone(): at_value_bound.clone()},
            }),
        )
        .await;
    let event_id = written.ok(case)["event"]["eventId"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let rows = vec![
        FilterRow {
            case: "no filter at all",
            filters: Value::Null,
            served: true,
            stated: Vec::new(),
            matches: true,
        },
        FilterRow {
            case: "the empty map, the low bound of the map's own length",
            filters: filters_of(0, "", ""),
            served: true,
            stated: Vec::new(),
            matches: true,
        },
        FilterRow {
            case: "one pair the stored event carries",
            filters: filters_of(1, "phase", "odd"),
            served: true,
            stated: Vec::new(),
            matches: true,
        },
        FilterRow {
            case: "one pair the stored event does not carry",
            filters: filters_of(1, "phase", "even"),
            served: true,
            stated: Vec::new(),
            matches: false,
        },
        FilterRow {
            case: "the most pairs the map admits",
            filters: filters_of(MAX_FILTER_PAIRS, "phase", "odd"),
            served: true,
            stated: Vec::new(),
            matches: false,
        },
        FilterRow {
            case: "one pair past the most the map admits",
            filters: filters_of(MAX_FILTER_PAIRS + 1, "phase", "odd"),
            served: false,
            stated: map_length_clause(MAX_FILTER_PAIRS),
            matches: false,
        },
        FilterRow {
            case: "a key of the longest length a key admits",
            filters: filters_of(1, &at_key_bound, &at_value_bound),
            served: true,
            stated: Vec::new(),
            matches: true,
        },
        FilterRow {
            case: "a key one character past the longest a key admits",
            filters: filters_of(1, &"k".repeat(MAX_FILTER_KEY_LEN + 1), "odd"),
            served: false,
            stated: map_key_clause(),
            matches: false,
        },
        FilterRow {
            case: "an empty key, under the fewest characters a key admits",
            filters: filters_of(1, "", "odd"),
            served: false,
            stated: map_key_clause(),
            matches: false,
        },
        FilterRow {
            case: "a key carrying a dot, outside the alphabet a key admits",
            filters: filters_of(1, "phase.one", "odd"),
            served: false,
            stated: map_key_clause(),
            matches: false,
        },
        FilterRow {
            case: "a value of the longest length a value admits",
            filters: filters_of(1, "phase", &"v".repeat(MAX_FILTER_VALUE_LEN)),
            served: true,
            stated: Vec::new(),
            matches: false,
        },
        FilterRow {
            case: "a value one character past the longest a value admits",
            filters: filters_of(1, "phase", &"v".repeat(MAX_FILTER_VALUE_LEN + 1)),
            served: false,
            stated: map_value_clause(),
            matches: false,
        },
        FilterRow {
            case: "a value outside the alphabet a value admits",
            filters: filters_of(1, "phase", "odd!"),
            served: false,
            stated: map_value_clause(),
            matches: false,
        },
    ];

    for row in rows {
        let answered = emulator.list_events(&space_id, row.filters.clone()).await;
        if row.served {
            answered.ok(row.case);
            let want: Vec<String> = if row.matches {
                vec![event_id.clone()]
            } else {
                Vec::new()
            };
            assert_eq!(
                answered.event_ids(),
                want,
                "case {:?}: a filter inside the bounds is applied to the listing, \
                 expected {want:?}, got body {}",
                row.case,
                answered.body
            );
            continue;
        }
        assert_eq!(
            (answered.status, answered.code().as_str()),
            (wire_http_status(400), "ValidationException"),
            "case {:?}: a filter past a modelled bound is refused as a validation error, \
             got HTTP {} {:?} with body {}",
            row.case,
            answered.status,
            answered.code(),
            answered.body
        );
        let message = answered.message();
        for stated in &row.stated {
            assert!(
                message.contains(stated.as_str()),
                "case {:?}: the clause states {stated:?}, got {message:?}",
                row.case
            );
        }
    }
}
