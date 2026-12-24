// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a list member that carried one value TWICE.
//!
//! The rule under test: a list member the model declares `@uniqueItems` is checked for a
//! repeated value by the service itself, once the constraints the model declares on the
//! request already hold, and the refusal is HTTP 400 `ValidationException` stating
//! `<member> must not contain duplicates: <the value that repeated>` — the member as the
//! request position it sits at, and the first value the request repeated there. It is not a
//! clause of the `N validation error(s) detected: …` envelope this service states for a
//! declared constraint, so no refusal of this service states the framework's
//! `Member must have unique values` requirement: a request that broke a declared constraint
//! TOO is stated over that constraint's clauses alone.
//!
//! `eventIds` on `BatchGetEvent` (target `BatchGetEventIdList`, `@length` 1..10 and
//! `@uniqueItems`) is the one member of this model that declares it; each row below is one
//! request the rule covers, and the recorded case is the first.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// A space id of the form the model admits (`^sp-[a-f0-9]{12}$`), so a refusal below is
/// never about the space the batch names.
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
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        (status, body)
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

/// The sentence this service states for `member` repeating `repeated`.
fn duplicates(member: &str, repeated: &str) -> String {
    format!("{member} must not contain duplicates: {repeated}")
}

/// A batch naming one id twice is refused with the member, the fixed text and the value that
/// repeated — whichever positions repeat, however the id is spelled, and however many ids the
/// batch names.
#[tokio::test]
async fn a_repeated_id_is_refused_naming_the_value_that_repeated() {
    let emulator = Emulator::new();
    // The longest an event id may be (`smithy_query` on `EventId`: length 1..128), so the
    // value is stated whole rather than through any echo ceiling.
    let longest = "e".repeat(128);
    // A batch at its own maximum (`BatchGetEventIdList`: length 1..10), one of whose ids
    // repeats.
    let mut full: Vec<String> = (1..=9).map(|at| format!("ev-{at:012}")).collect();
    full.push("ev-000000000009".to_string());
    let rows: [(&str, Value, String); 6] = [
        (
            "the second of three ids repeated",
            json!({"spaceId": SPACE, "eventIds": ["ev-000000000001", "ev-000000000002", "ev-000000000002"]}),
            duplicates("eventIds", "ev-000000000002"),
        ),
        (
            "the first id repeated at the end",
            json!({"spaceId": SPACE, "eventIds": ["ev-aaa", "ev-bbb", "ev-ccc", "ev-aaa"]}),
            duplicates("eventIds", "ev-aaa"),
        ),
        (
            "a batch of two naming the same id twice",
            json!({"spaceId": SPACE, "eventIds": ["event_1", "event_1"]}),
            duplicates("eventIds", "event_1"),
        ),
        (
            "one id named three times",
            json!({"spaceId": SPACE, "eventIds": ["ev-x", "ev-x", "ev-x"]}),
            duplicates("eventIds", "ev-x"),
        ),
        (
            "the longest admitted id, repeated",
            json!({"spaceId": SPACE, "eventIds": [longest.clone(), longest.clone()]}),
            duplicates("eventIds", &longest),
        ),
        (
            "a full batch whose last id repeats an earlier one",
            json!({"spaceId": SPACE, "eventIds": full}),
            duplicates("eventIds", "ev-000000000009"),
        ),
    ];
    for (case, body, expected) in rows {
        let stated = emulator.refusal(case, "BatchGetEvent", body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// The repetition is refused the same way whatever ELSE the request carries, because it is
/// about the list alone: the scope members a batch may narrow by change nothing, and neither
/// does naming a space this emulator holds no space for.
#[tokio::test]
async fn a_repeated_id_is_refused_whatever_scope_the_batch_names() {
    let emulator = Emulator::new();
    let rows: [(&str, Value); 3] = [
        (
            "a batch narrowed to one actor",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "eventIds": ["ev-1", "ev-1"],
            }),
        ),
        (
            "a batch narrowed to one actor and session",
            json!({
                "spaceId": SPACE,
                "actorId": "actor-1",
                "sessionId": "session-1",
                "eventIds": ["ev-1", "ev-1"],
            }),
        ),
        (
            "a batch against a space that does not exist",
            json!({"spaceId": "sp-ffffffffffff", "eventIds": ["ev-1", "ev-1"]}),
        ),
    ];
    let expected = duplicates("eventIds", "ev-1");
    for (case, body) in rows {
        let stated = emulator.refusal(case, "BatchGetEvent", body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A request that also broke a constraint the model DECLARES never reached the repetition
/// check: it is stated over that constraint's clauses alone, and no refusal of this service
/// states the framework's unique-values requirement.
#[tokio::test]
async fn a_declared_constraint_is_stated_without_the_repetition() {
    let emulator = Emulator::new();
    // Eleven ids, one of them repeated: past `BatchGetEventIdList`'s maximum of 10.
    let mut over_long: Vec<String> = (1..=10).map(|at| format!("ev-{at:012}")).collect();
    over_long.push("ev-000000000001".to_string());
    let rows: [(&str, Value, &str); 2] = [
        (
            "a repetition in a batch past its maximum",
            json!({"spaceId": SPACE, "eventIds": over_long}),
            "1 validation error detected: Value at 'eventIds' failed to satisfy constraint: \
             Member must have length less than or equal to 10",
        ),
        (
            "a repetition beside a space id outside its expression",
            json!({"spaceId": "sp-not-a-space", "eventIds": ["ev-1", "ev-1"]}),
            "1 validation error detected: Value at 'spaceId' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: sp-[a-f0-9]{12}",
        ),
    ];
    for (case, body, expected) in rows {
        let stated = emulator.refusal(case, "BatchGetEvent", body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("unique values"),
            "case {case:?}: expected no unique-values requirement, got {stated:?}"
        );
    }
}

/// A batch whose ids are all DISTINCT is not refused for a repetition at all — the refusals
/// above are about the repetition, not about asking for several events.
#[tokio::test]
async fn a_batch_of_distinct_ids_is_not_refused_for_a_repetition() {
    let emulator = Emulator::new();
    let rows: [(&str, Value); 3] = [
        (
            "two distinct ids",
            json!({"spaceId": SPACE, "eventIds": ["ev-1", "ev-2"]}),
        ),
        (
            "one id alone",
            json!({"spaceId": SPACE, "eventIds": ["ev-1"]}),
        ),
        (
            "a full batch of distinct ids",
            json!({
                "spaceId": SPACE,
                "eventIds": (1..=10).map(|at| format!("ev-{at:012}")).collect::<Vec<_>>(),
            }),
        ),
    ];
    for (case, body) in rows {
        let (status, answered) = emulator.call("BatchGetEvent", body).await;
        let message = answered["message"].as_str().unwrap_or_default();
        assert!(
            !message.contains("must not contain duplicates"),
            "case {case:?}: expected no repetition refusal, got {status} with {answered:?}"
        );
        assert_ne!(
            status, 400,
            "case {case:?}: expected the request admitted past validation, got {status} with \
             {answered:?}"
        );
    }
}
