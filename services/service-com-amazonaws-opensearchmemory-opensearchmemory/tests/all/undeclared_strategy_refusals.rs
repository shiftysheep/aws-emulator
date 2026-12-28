// SPDX-License-Identifier: CC0-1.0

//! The sentence a request naming a strategy its space does not declare is refused with.
//!
//! Two classes, each with its own wording, because the two leave the caller with different
//! work:
//!
//! * a WRITE that submits a pre-formed memory to a strategy (`CreateMemory`, where the
//!   strategy is named by `name` alone) is refused
//!   `<member> '<name>' does not match any strategy declared on space <spaceId>; declare the
//!   strategy before submitting a pre-formed memory to it` — the member the name was read
//!   from, that name single-quoted, and the space the request named are the only variable
//!   parts, and the clause that follows states the one remedy: "The space must already
//!   declare the strategy, and the memory's type comes from that strategy"
//!   (`CreateMemoryInput$name`), so the write cannot proceed until it is declared;
//! * a READ whose `memoryStrategies` selector names one (`ListMemories`, `SearchMemories`)
//!   is refused `No strategy named '<name>' of type <memoryType> exists in this space.` —
//!   the selector carries a type of its own, the space is not named, and no remedy follows,
//!   because the read can simply drop the name.
//!
//! The rows vary the parts the write sentence interpolates — the submitted `name` over the
//! forms `CreateMemory`'s own `name` doc admits ("1 to 64 characters: letters, digits,
//! periods, hyphens, and underscores, starting with a letter or digit"), including both
//! bounds, and the `spaceId` over more than one space of the account, one of which DOES
//! declare the name the other does not — so a sentence built for one shape of input, or one
//! that reports whichever space exists, fails here.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator mounts,
//! so each request takes the production walk (deserialize → validate → handle → serialize)
//! over the awsJson1_0 wire.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The error class both refusals belong to.
const VALIDATION: &str = "ValidationException";

/// The actor every write below is made by.
const ACTOR: &str = "agent-a";

/// The strategy the first space declares, and the second one does not.
const DECLARED: &str = "traveller-facts";

/// The strategy the second space declares.
const OTHER_DECLARED: &str = "weekly-summary";

/// The sentence a write submitted to an undeclared strategy must carry.
fn write_refusal(member: &str, name: &str, space_id: &str) -> String {
    format!(
        "{member} '{name}' does not match any strategy declared on space {space_id}; \
         declare the strategy before submitting a pre-formed memory to it"
    )
}

/// The sentence a read's selector naming an undeclared strategy must carry.
fn read_refusal(name: &str, memory_type: &str) -> String {
    format!("No strategy named '{name}' of type {memory_type} exists in this space.")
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

    /// A space of this account declaring `strategies`, settled so that it takes memories.
    async fn active_space(&self, case: &str, name: &str, strategies: Value) -> String {
        let created = self
            .call(
                "CreateSpace",
                json!({"name": name, "memoryStrategies": strategies}),
            )
            .await;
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

/// The names a write is refused for, each well formed for `CreateMemoryInput$name` ("1 to
/// 64 characters: letters, digits, periods, hyphens, and underscores, starting with a
/// letter or digit") and declared by neither space in the table: the shortest admitted
/// name, a hyphenated one, one carrying digits, periods, underscores and mixed case, and
/// the longest admitted name.
fn undeclared_names() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest admitted name", "a".to_string()),
        ("a hyphenated name", "undeclared-notes".to_string()),
        (
            "digits, periods, underscores and mixed case",
            "Trip.Facts_v2".to_string(),
        ),
        ("the longest admitted name", "n".repeat(64)),
    ]
}

/// Every write that submits a pre-formed memory to a strategy the named space does not
/// declare is refused with the member, the submitted name and that space — and the clause
/// that states the remedy.
#[tokio::test]
async fn a_write_to_an_undeclared_strategy_names_the_member_the_name_and_the_space() {
    let emulator = Emulator::new();

    // Two spaces of the same account, each declaring a strategy the other does not, so the
    // sentence is checked against the space the REQUEST named rather than against whichever
    // space exists — and a name DECLARED on one of them is an undeclared name for the other.
    let first = emulator
        .active_space(
            "setup",
            "first space",
            json!([{"type": "SEMANTIC", "name": DECLARED}]),
        )
        .await;
    let second = emulator
        .active_space(
            "setup",
            "second space",
            json!([{"type": "SUMMARY", "name": OTHER_DECLARED}]),
        )
        .await;

    let mut rows = undeclared_names();
    rows.push((
        "a name the OTHER space declares",
        OTHER_DECLARED.to_string(),
    ));

    for (row, name) in rows {
        for space_id in [&first, &second] {
            // The name the second space declares is declared there, so that pairing is not
            // a refusal and belongs to the accepted case below.
            if space_id == &second && name == OTHER_DECLARED {
                continue;
            }
            let case = format!("{row} / {space_id}");
            let refused = emulator
                .call(
                    "CreateMemory",
                    json!({
                        "spaceId": space_id,
                        "name": name,
                        "actorId": ACTOR,
                        "content": "Books the aisle seat.",
                    }),
                )
                .await;

            assert_eq!(
                (refused.status, refused.code().as_str()),
                (wire_http_status(400), VALIDATION),
                "case {case:?}: expected HTTP {} {VALIDATION}, got {} with body {}",
                wire_http_status(400),
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.message(),
                write_refusal("name", &name, space_id),
                "case {case:?}: expected the write's undeclared-strategy sentence, got {:?}",
                refused.message()
            );
            assert_eq!(
                refused.blamed_fields(),
                vec!["name".to_string()],
                "case {case:?}: expected the `name` member blamed, got {}",
                refused.body
            );
        }
    }

    // A name each space DOES declare is written, so the refusals above are about the name
    // the space does not declare and not about pre-formed memories in general.
    for (space_id, declared) in [(&first, DECLARED), (&second, OTHER_DECLARED)] {
        let case = format!("the declared name of {space_id}");
        let created = emulator
            .call(
                "CreateMemory",
                json!({
                    "spaceId": space_id,
                    "name": declared,
                    "actorId": ACTOR,
                    "content": "Books the aisle seat.",
                }),
            )
            .await;
        assert_eq!(
            created.ok(&case)["memory"]["name"].as_str(),
            Some(declared),
            "case {case:?}: expected the memory written to {declared}, got {}",
            created.body
        );
    }
}

/// A read whose selector names an undeclared strategy keeps its OWN sentence: the type the
/// selector asked the name under, no space and no remedy — so the two classes stay apart.
#[tokio::test]
async fn a_read_selector_keeps_the_sentence_of_its_own_class() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            "setup",
            "read space",
            json!([{"type": "SEMANTIC", "name": DECLARED}]),
        )
        .await;

    // The rows are the same names the write table uses, asked under each memory type a
    // selector can name them with.
    for (row, name) in undeclared_names() {
        for memory_type in ["SEMANTIC", "SUMMARY"] {
            let case = format!("{row} / {memory_type}");
            let refused = emulator
                .call(
                    "ListMemories",
                    json!({
                        "spaceId": space_id,
                        "memoryStrategies": [
                            {"memoryType": memory_type, "memoryStrategyNames": [name]},
                        ],
                    }),
                )
                .await;

            assert_eq!(
                (refused.status, refused.code().as_str()),
                (wire_http_status(400), VALIDATION),
                "case {case:?}: expected HTTP {} {VALIDATION}, got {} with body {}",
                wire_http_status(400),
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.message(),
                read_refusal(&name, memory_type),
                "case {case:?}: expected the read's undeclared-strategy sentence, got {:?}",
                refused.message()
            );
            // The read's sentence names neither the space nor the write's remedy.
            for withheld in [space_id.as_str(), "declare the strategy"] {
                assert!(
                    !refused.message().contains(withheld),
                    "case {case:?}: the read refusal must not carry {withheld:?}, got {:?}",
                    refused.message()
                );
            }
        }
    }
}
