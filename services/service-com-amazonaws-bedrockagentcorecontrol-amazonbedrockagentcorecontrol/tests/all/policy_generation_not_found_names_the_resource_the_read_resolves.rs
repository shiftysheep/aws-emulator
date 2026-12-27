// SPDX-License-Identifier: CC0-1.0

//! Which of the two resources a generation route's path carries its 404 names.
//!
//! A generation route addresses a PAIR: the engine and the generation requested in it
//! (`GET /policy-engines/{policyEngineId}/policy-generations/{policyGenerationId}` and
//! `GET /policy-engines/{policyEngineId}/policy-generation-summaries/{policyGenerationId}`,
//! `smithy_query(query="operation",operation="GetPolicyGeneration,GetPolicyGenerationSummary")`),
//! and both ids are `@httpLabel` members, so a refusal has two resources it could name.
//!
//! The rule under test, one sentence: a generation read resolves the policy engine the path
//! names BEFORE the generation it holds — that engine "provides the context for the
//! generation operation and schema validation"
//! (`smithy_query(query="doc",shape="GetPolicyGenerationRequest",member="policyEngineId")`) —
//! so a path whose engine id names no engine of the account is refused the modelled
//! `ResourceNotFoundException` naming the policy ENGINE and echoing that `policyEngineId`,
//! and only a path whose engine resolves is refused naming the generation and echoing the
//! `policyGenerationId`.
//!
//! The rows differ along what the rule generalises over: which read asked (the full read and
//! the summary), WHY the pair fails to resolve (an engine that never existed, an engine the
//! clock has removed after a delete, a generation the engine never held, and a generation
//! held by ANOTHER engine of the account), and the spelling of the ids the path carries
//! (`ResourceId` is 12..59 with `^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$`: the shortest id the
//! pattern admits, one carrying underscores, one at the top of the length range).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows are signed for.
const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a row waits for a clock-owed removal before it calls it a failure, and how often
/// it looks. Generous: the row waits for the CONDITION, never for a fixed span.
const REMOVAL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The error code `restJson1` puts in the body's `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The sentence this plane words a missing policy engine in; the only variable part is the
/// id the path carried.
fn engine_not_found(policy_engine_id: &str) -> String {
    format!("Policy engine with ID {policy_engine_id} not found")
}

/// The sentence this plane words a missing generation in.
fn generation_not_found(policy_generation_id: &str) -> String {
    format!("Policy generation with ID {policy_generation_id} not found")
}

/// The request body `StartPolicyGeneration` takes: a name, the natural language content and
/// the resource the policies are requested for.
fn generation_request(name: &str) -> Value {
    json!({
        "name": name,
        "content": {"rawText": "Allow readers to list orders."},
        "resource": {"arn": format!(
            "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
        )},
    })
}

/// Which read a row asks on: both routes that address one generation record.
#[derive(Debug, Clone, Copy)]
enum Read {
    Full,
    Summary,
}

impl Read {
    fn uri(self, policy_engine_id: &str, policy_generation_id: &str) -> String {
        match self {
            Self::Full => format!(
                "/policy-engines/{policy_engine_id}/policy-generations/{policy_generation_id}"
            ),
            Self::Summary => format!(
                "/policy-engines/{policy_engine_id}/\
                 policy-generation-summaries/{policy_generation_id}"
            ),
        }
    }
}

async fn read(router: &MultiServiceRouter, route: Read, engine_id: &str, generation_id: &str) -> Answer {
    send(router, "GET", &route.uri(engine_id, generation_id), None).await
}

/// Both reads of the pair answer the modelled 404 naming `expected`.
async fn assert_both_reads_name(
    router: &MultiServiceRouter,
    case: &str,
    engine_id: &str,
    generation_id: &str,
    expected: &str,
) {
    for route in [Read::Full, Read::Summary] {
        let refused = read(router, route, engine_id, generation_id).await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.text("message")),
            (
                404,
                "ResourceNotFoundException".to_string(),
                expected.to_string()
            ),
            "case {case}/{route:?}: expected HTTP 404 ResourceNotFoundException \
             {expected:?}, got {} ({})",
            refused.status,
            refused.body
        );
    }
}

/// Create a policy engine and return the id it minted.
async fn create_engine(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(router, "POST", "/policy-engines", Some(&json!({"name": name}))).await;
    assert_eq!(
        created.status, 202,
        "setup: the engine {name:?} must be created, got {} ({})",
        created.status, created.body
    );
    created.text("policyEngineId")
}

/// Start a generation in `engine_id` and return the id it minted.
async fn start_generation(router: &MultiServiceRouter, engine_id: &str, name: &str) -> String {
    let started = send(
        router,
        "POST",
        &format!("/policy-engines/{engine_id}/policy-generations"),
        Some(&generation_request(name)),
    )
    .await;
    assert_eq!(
        started.status, 202,
        "setup: the generation {name:?} must be recorded, got {} ({})",
        started.status, started.body
    );
    started.text("policyGenerationId")
}

/// Delete `engine_id` and look again until the removal the clock owes has been materialised,
/// which is when a read of the engine itself answers the modelled 404.
async fn delete_engine_and_await_removal(router: &MultiServiceRouter, engine_id: &str) {
    let accepted = send(
        router,
        "DELETE",
        &format!("/policy-engines/{engine_id}"),
        None,
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "setup: the engine delete must be accepted, got {} ({})",
        accepted.status, accepted.body
    );
    let deadline = Instant::now() + REMOVAL_DEADLINE;
    loop {
        let engine_read = send(router, "GET", &format!("/policy-engines/{engine_id}"), None).await;
        if engine_read.status == 404 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the deleted engine {engine_id:?} must be removed by the clock, it still \
             reads {} ({})",
            engine_read.status,
            engine_read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every way a generation path fails to resolve, over both reads: the ENGINE when the path
/// names no engine of the account, the GENERATION when the engine resolves and holds none
/// under that id.
#[tokio::test]
async fn a_generation_read_names_the_resource_it_resolved_first() {
    // Ids `ResourceId` admits that no resource of the account carries, so every refusal is
    // the handler's own lookup rather than the boundary constraint walk.
    let unknown_ids: [&str; 3] = [
        "A-0123456789",
        "Missing_resource-abcdefghij",
        "Engine_with_a_long_but_valid_name_for_account-zz00zz00zz",
    ];

    for unknown in unknown_ids {
        let router = router();
        let holding_id = create_engine(&router, "Holding_engine").await;
        let other_id = create_engine(&router, "Other_engine").await;
        let held_generation = start_generation(&router, &holding_id, "Held_generation").await;

        // The engine the path names does not exist: the read resolves nothing to read the
        // generation out of, so it reports the engine and the id the path carried for it.
        assert_both_reads_name(
            &router,
            &format!("{unknown:?}/engine absent"),
            unknown,
            &held_generation,
            &engine_not_found(unknown),
        )
        .await;

        // Neither half of the pair exists: still the engine, the resource resolved first.
        assert_both_reads_name(
            &router,
            &format!("{unknown:?}/both absent"),
            unknown,
            unknown,
            &engine_not_found(unknown),
        )
        .await;

        // The engine resolves and holds no generation under that id: now the refusal names
        // the generation the read could not find in it.
        assert_both_reads_name(
            &router,
            &format!("{unknown:?}/generation absent"),
            &holding_id,
            unknown,
            &generation_not_found(unknown),
        )
        .await;

        // Both resources exist, but the generation belongs to another engine: the engine the
        // path named holds none under that id, so the generation is what is missing here.
        assert_both_reads_name(
            &router,
            &format!("{unknown:?}/generation of another engine"),
            &other_id,
            &held_generation,
            &generation_not_found(&held_generation),
        )
        .await;

        // None of those refusals touched the generation that IS held: it still reads back
        // through the engine that holds it.
        let still_there = read(&router, Read::Full, &holding_id, &held_generation).await;
        assert_eq!(
            still_there.status, 200,
            "case {unknown:?}: the held generation is still readable, got {} ({})",
            still_there.status, still_there.body
        );
    }
}

/// A generation whose engine the clock has removed: the engine is what the caller has to
/// recreate, so that is what both reads name — the generation went with it.
#[tokio::test]
async fn a_generation_read_names_the_engine_a_delete_took_away() {
    let router = router();
    let engine_id = create_engine(&router, "Doomed_engine").await;
    let generation_id = start_generation(&router, &engine_id, "Orphaned_generation").await;

    // While the engine is there, the generation reads back: the refusals below are the
    // delete's doing and not a generation that was never recorded.
    let before = read(&router, Read::Full, &engine_id, &generation_id).await;
    assert_eq!(
        before.status, 200,
        "setup: the generation reads back while its engine is there, got {} ({})",
        before.status, before.body
    );

    delete_engine_and_await_removal(&router, &engine_id).await;

    assert_both_reads_name(
        &router,
        "engine deleted",
        &engine_id,
        &generation_id,
        &engine_not_found(&engine_id),
    )
    .await;
}
