// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHEN a created memory is ready to be used.
//!
//! RULE: the provisioning `CreateMemory` starts is complete when the call answers. The create
//! itself answers with the status it entered (`CREATING`, with each strategy it minted
//! reporting the same), and the FIRST read of that memory — with no wait, no poll and no
//! second look — reports `ACTIVE`, so every call that needs a settled memory is served from
//! then on.
//!
//! The rows span what the rule generalises over: how many strategies the create configures,
//! which KIND they are, whether the request carries the members beside them, and which
//! operation does the reading (`GetMemory` and `ListMemories`), since the status a memory
//! reports cannot differ between two answers that carry it.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the tests sign for.
const REGION: &str = "us-east-1";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The status a memory reports, or the answer itself when it carries none.
fn status_of(memory: &Value) -> String {
    memory["status"]
        .as_str()
        .map_or_else(|| format!("<no status in {memory}>"), str::to_string)
}

/// One strategy of a `CreateMemory` body: the kind under its own member, with the name the
/// row gives it (`MemoryStrategyInput`'s members, source: smithy_query query="shape"
/// shape="MemoryStrategyInput").
fn strategy(member: &str, name: &str) -> Value {
    json!({member: {"name": name}})
}

/// RULE: the create answers with the status it entered, and the first read reports ACTIVE.
#[tokio::test]
async fn a_created_memory_is_active_on_its_first_read() {
    let router = router();

    // (case, the strategies the create configures)
    let rows: [(&str, Vec<Value>); 5] = [
        ("no strategy at all", Vec::new()),
        (
            "one semantic strategy",
            vec![strategy("semanticMemoryStrategy", "facts")],
        ),
        (
            "one summary strategy",
            vec![strategy("summaryMemoryStrategy", "summaries")],
        ),
        (
            "three strategies of different kinds",
            vec![
                strategy("semanticMemoryStrategy", "facts"),
                strategy("summaryMemoryStrategy", "summaries"),
                strategy("userPreferenceMemoryStrategy", "preferences"),
            ],
        ),
        (
            "ten strategies of one kind",
            (0..10)
                .map(|index| strategy("semanticMemoryStrategy", &format!("facts{index}")))
                .collect(),
        ),
    ];

    for (index, (case, strategies)) in rows.into_iter().enumerate() {
        let mut body = json!({
            "name": format!("ready{index}"),
            "eventExpiryDuration": 7,
        });
        if !strategies.is_empty() {
            body["memoryStrategies"] = Value::Array(strategies.clone());
        }

        let (status, created) = send(&router, "POST", "/memories/create", Some(&body)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from CreateMemory, got {status} ({created})"
        );
        // The status the call ENTERED, for the memory and for every strategy it minted.
        assert_eq!(
            status_of(&created["memory"]),
            "CREATING",
            "case {case:?}: the create answers with the status it entered, got {created}"
        );
        for strategy in created["memory"]["strategies"]
            .as_array()
            .expect("a created memory reports its strategies")
        {
            assert_eq!(
                status_of(strategy),
                "CREATING",
                "case {case:?}: a strategy the create minted is reported CREATING, got \
                 {strategy}"
            );
        }

        // The FIRST read: no wait, no poll, no second look.
        let id = created["memory"]["id"]
            .as_str()
            .expect("a created memory reports its id")
            .to_string();
        let (status, read) = send(&router, "GET", &format!("/memories/{id}/details"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetMemory, got {status} ({read})"
        );
        assert_eq!(
            status_of(&read["memory"]),
            "ACTIVE",
            "case {case:?}: the first read of a new memory reports ACTIVE, got {read}"
        );
        assert_eq!(
            read["memory"]["strategies"]
                .as_array()
                .map(|held| held.iter().map(status_of).collect::<Vec<_>>()),
            Some(vec!["ACTIVE".to_string(); strategies.len()]),
            "case {case:?}: every strategy of it is ACTIVE on that same read, got {read}"
        );

        // The listing of the same account reports the same status for it: one memory cannot
        // be ready to one reader and not to another.
        let (status, listed) = send(&router, "POST", "/memories/", Some(&json!({}))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListMemories, got {status} ({listed})"
        );
        let summary = listed["memories"]
            .as_array()
            .expect("the listing carries the account's memories")
            .iter()
            .find(|summary| summary["id"].as_str() == Some(id.as_str()))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            status_of(&summary),
            "ACTIVE",
            "case {case:?}: the listing reports the memory ACTIVE too, got {listed}"
        );
    }
}

/// RULE, the consequence a caller depends on: a memory takes the mutation and the read that
/// need it settled straight after the create, rather than conflicting with its own
/// provisioning.
#[tokio::test]
async fn a_created_memory_takes_an_update_straight_away() {
    let router = router();

    let (status, created) = send(
        &router,
        "POST",
        "/memories/create",
        Some(&json!({
            "name": "usedAtOnce",
            "eventExpiryDuration": 7,
            "memoryStrategies": [strategy("semanticMemoryStrategy", "facts")],
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "the memory this case updates is created, got {status} ({created})"
    );
    let id = created["memory"]["id"]
        .as_str()
        .expect("a created memory reports its id")
        .to_string();

    let (status, updated) = send(
        &router,
        "PUT",
        &format!("/memories/{id}/update"),
        Some(&json!({"description": "edited straight after the create"})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case \"an update straight after the create\": expected HTTP 202, got {status} \
         ({updated})"
    );
    assert_eq!(
        updated["memory"]["description"].as_str(),
        Some("edited straight after the create"),
        "case \"an update straight after the create\": expected the description it set, got \
         {updated}"
    );
}
