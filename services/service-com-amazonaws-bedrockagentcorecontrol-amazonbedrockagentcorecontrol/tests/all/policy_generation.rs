// SPDX-License-Identifier: CC0-1.0

//! The policy GENERATION plane — `StartPolicyGeneration`, `GetPolicyGeneration`,
//! `GetPolicyGenerationSummary` and the `CreatePolicy` definition that references a
//! generated asset — end to end over HTTP.
//!
//! Each test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised against the one shared engine.
//!
//! The rule under test, read off the Smithy model rather than off any one recorded request
//! (`smithy_query(query="operation",operation="StartPolicyGeneration,GetPolicyGeneration,\
//! GetPolicyGenerationSummary,CreatePolicy")`): a policy generation is started IN a policy
//! engine, so the engine the request path names has to be one this account holds — an id
//! naming no engine is refused the modelled `ResourceNotFoundException` (HTTP 404) and
//! records nothing — and a generation started in an engine that does exist is persisted
//! under a minted `policyGenerationId`, reported `GENERATING` with the terminal status owed
//! by the clock, and reads back through `GetPolicyGeneration` and
//! `GetPolicyGenerationSummary` as it was recorded. No generated asset is produced for it
//! (the translation is a generative step this emulator does not perform, which the terminal
//! status and its `statusReasons` state), so a `CreatePolicy` whose `definition` references
//! a generated asset resolves against the generation that would hold it and is refused the
//! modelled 404 — naming the generation when the engine holds none under that id, and the
//! asset otherwise.
//!
//! The rows differ along what the rule generalises over: the shape of the generation's
//! name (the shortest the pattern admits, one carrying underscores, the longest this suite
//! uses), the length and sentence count of the natural language content, the resource the
//! generation is requested for, and whether a `clientToken` is supplied.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a row waits for a clock-owed transition before it calls it a failure, and how
/// often it looks. Generous: the test waits for the CONDITION, never for a fixed span.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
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

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

async fn create_policy_engine(router: &MultiServiceRouter, name: &str) -> Answer {
    send(router, "POST", "/policy-engines", Some(&json!({"name": name}))).await
}

/// `StartPolicyGeneration`: `POST /policy-engines/{policyEngineId}/policy-generations`.
async fn start_generation(
    router: &MultiServiceRouter,
    policy_engine_id: &str,
    body: &Value,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/policy-engines/{policy_engine_id}/policy-generations"),
        Some(body),
    )
    .await
}

/// `GetPolicyGeneration`:
/// `GET /policy-engines/{policyEngineId}/policy-generations/{policyGenerationId}`.
async fn get_generation(
    router: &MultiServiceRouter,
    policy_engine_id: &str,
    policy_generation_id: &str,
) -> Answer {
    send(
        router,
        "GET",
        &format!("/policy-engines/{policy_engine_id}/policy-generations/{policy_generation_id}"),
        None,
    )
    .await
}

/// `GetPolicyGenerationSummary`:
/// `GET /policy-engines/{policyEngineId}/policy-generation-summaries/{policyGenerationId}`.
async fn get_generation_summary(
    router: &MultiServiceRouter,
    policy_engine_id: &str,
    policy_generation_id: &str,
) -> Answer {
    send(
        router,
        "GET",
        &format!(
            "/policy-engines/{policy_engine_id}/policy-generation-summaries/\
             {policy_generation_id}"
        ),
        None,
    )
    .await
}

async fn create_policy(
    router: &MultiServiceRouter,
    policy_engine_id: &str,
    body: &Value,
) -> Answer {
    send(
        router,
        "POST",
        &format!("/policy-engines/{policy_engine_id}/policies"),
        Some(body),
    )
    .await
}

/// Look at the generation until it leaves `GENERATING`, which is the transition the clock
/// owes it: the wait is on the CONDITION, bounded by a generous deadline.
async fn poll_until_settled(
    router: &MultiServiceRouter,
    case: &str,
    policy_engine_id: &str,
    policy_generation_id: &str,
) -> Answer {
    let started = Instant::now();
    loop {
        let read = get_generation(router, policy_engine_id, policy_generation_id).await;
        if read.status == 200 && text(&read.body, "status") != "GENERATING" {
            return read;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the generation never left GENERATING, last answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The sentence this service refuses a call with when the path names no policy engine of
/// this account. The fixed text is the service's; the only variable part is the id the
/// request's path carried.
fn engine_not_found_message(policy_engine_id: &str) -> String {
    format!("Policy engine with ID {policy_engine_id} not found")
}

/// The sentence a generation read is refused with when the engine the path names holds no
/// generation under the id beside it: the engine resolved, so the refusal names the
/// generation the read could not find in it.
fn generation_not_found_message(policy_generation_id: &str) -> String {
    format!("Policy generation with ID {policy_generation_id} not found")
}

/// The sentence a `CreatePolicy` is refused with when the generation it references holds no
/// asset under the id the definition named.
fn asset_not_found_message(policy_generation_asset_id: &str) -> String {
    format!("Policy generation asset with ID {policy_generation_asset_id} not found")
}

/// An id is a well-formed `ResourceId`: a name, `-`, and 10 characters of `[a-z0-9_]`,
/// 12..59 characters in all.
fn well_formed_resource_id(resource_id: &str, name: &str) -> bool {
    let Some(suffix) = resource_id.strip_prefix(&format!("{name}-")) else {
        return false;
    };
    (12..=59).contains(&resource_id.chars().count())
        && suffix.chars().count() == 10
        && suffix.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// One row of the start table.
struct Row {
    case: &'static str,
    /// The engine's name (`PolicyEngineName` is `^[A-Za-z][A-Za-z0-9_]*$`, 1..48).
    engine_name: &'static str,
    /// The generation's name (`PolicyGenerationName` carries the same pattern, 1..48).
    generation_name: &'static str,
    /// The natural language description (`NaturalLanguage` is 1..2000 characters).
    raw_text: String,
    /// The resource the generation is requested for (`Resource$arn` is 20..1011).
    resource_arn: String,
    /// A `ClientToken` (33..256, `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`), where the row
    /// supplies one.
    client_token: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the shortest name the pattern admits, one sentence, no client token",
            engine_name: "A",
            generation_name: "G",
            raw_text: "Allow the orders agent to read invoices.".to_string(),
            resource_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
            ),
            client_token: None,
        },
        Row {
            case: "a name carrying underscores, several sentences, a client token",
            engine_name: "Gateway_engine",
            generation_name: "Policy_generation_for_orders",
            raw_text: "Deny every tool call that writes to the ledger. Permit readers to \
                       list orders. Nobody may delete an invoice."
                .to_string(),
            resource_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Ledger_gateway-zz00zz00zz"
            ),
            client_token: Some("ClientToken000000000000000000000000"),
        },
        Row {
            case: "the longest names this suite uses and a long description",
            engine_name: "Engine_with_a_long_but_valid_name_for_account",
            generation_name: "Generation_with_a_long_but_valid_name_for_acct",
            raw_text: "x".repeat(2_000),
            resource_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/\
                 Gateway_with_a_long_but_valid_name-0123456789"
            ),
            client_token: None,
        },
        Row {
            case: "a one-character description",
            engine_name: "Minimal_engine",
            generation_name: "Minimal",
            raw_text: "x".to_string(),
            resource_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Minimal_gw-0000000000"
            ),
            client_token: None,
        },
    ]
}

impl Row {
    /// The `StartPolicyGeneration` body this row sends.
    fn body(&self) -> Value {
        let mut body = json!({
            "name": self.generation_name,
            "content": {"rawText": self.raw_text},
            "resource": {"arn": self.resource_arn},
        });
        if let Some(client_token) = self.client_token {
            body["clientToken"] = json!(client_token);
        }
        body
    }
}

/// A generation started in an engine that exists is persisted, reported `GENERATING`, reads
/// back through both generation reads, and reaches the terminal status the clock owes it.
#[tokio::test]
async fn a_started_generation_reads_back_and_settles() {
    for row in rows() {
        let router = router();
        let engine = create_policy_engine(&router, row.engine_name).await;
        assert_eq!(
            engine.status, 202,
            "case {:?}: expected HTTP 202 from CreatePolicyEngine, got {} ({})",
            row.case, engine.status, engine.body
        );
        let policy_engine_id = text(&engine.body, "policyEngineId");

        let started = start_generation(&router, &policy_engine_id, &row.body()).await;
        assert_eq!(
            started.status, 202,
            "case {:?}: expected HTTP 202 from StartPolicyGeneration, got {} ({})",
            row.case, started.status, started.body
        );
        let policy_generation_id = text(&started.body, "policyGenerationId");
        assert!(
            well_formed_resource_id(&policy_generation_id, row.generation_name),
            "case {:?}: the generation id is the name plus a generated suffix, got \
             {policy_generation_id:?}",
            row.case
        );
        assert_eq!(
            text(&started.body, "policyGenerationArn"),
            format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:policy-engine/\
                 {policy_engine_id}/policy-generation/{policy_generation_id}"
            ),
            "case {:?}: the generation ARN nests it under the engine that provides its \
             context, got {}",
            row.case,
            started.body
        );
        assert_eq!(
            (
                text(&started.body, "status"),
                text(&started.body, "policyEngineId"),
                text(&started.body, "name"),
                started.body.get("statusReasons").cloned(),
                started.body.get("resource").cloned(),
            ),
            (
                "GENERATING".to_string(),
                policy_engine_id.clone(),
                row.generation_name.to_string(),
                Some(json!([])),
                Some(json!({"arn": row.resource_arn})),
            ),
            "case {:?}: a new generation is GENERATING in the engine the path named, for \
             the resource the request carried and with no status reason yet, got {}",
            row.case,
            started.body
        );
        assert_eq!(
            started.body.get("createdAt"),
            started.body.get("updatedAt"),
            "case {:?}: nothing has changed the generation yet, so both instants are the \
             start's, got {}",
            row.case,
            started.body
        );

        // The round trip: every member the start reported is what the read reports.
        let read = get_generation(&router, &policy_engine_id, &policy_generation_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the generation must read back, got {} ({})",
            row.case, read.status, read.body
        );
        for member in [
            "policyGenerationId",
            "policyEngineId",
            "name",
            "policyGenerationArn",
            "resource",
            "status",
            "statusReasons",
            "createdAt",
            "updatedAt",
        ] {
            assert_eq!(
                read.body.get(member),
                started.body.get(member),
                "case {:?}: the read reports the {member} the start did, got {}",
                row.case,
                read.body
            );
        }

        // The summary is the same record projected onto its own members: everything the
        // read reports but the status reasons, which the summary does not declare.
        let summary =
            get_generation_summary(&router, &policy_engine_id, &policy_generation_id).await;
        assert_eq!(
            summary.status, 200,
            "case {:?}: the generation summary must read back, got {} ({})",
            row.case, summary.status, summary.body
        );
        for member in [
            "policyGenerationId",
            "policyEngineId",
            "name",
            "policyGenerationArn",
            "resource",
            "status",
            "createdAt",
            "updatedAt",
        ] {
            assert_eq!(
                summary.body.get(member),
                read.body.get(member),
                "case {:?}: the summary reports the {member} the read does, got {}",
                row.case,
                summary.body
            );
        }
        assert!(
            summary.body.get("statusReasons").is_none(),
            "case {:?}: the summary carries no status reasons, got {}",
            row.case,
            summary.body
        );

        // The clock owes the transition, and only the clock performs it: the terminal
        // status says what became of the work, with the reason beside it.
        let settled =
            poll_until_settled(&router, row.case, &policy_engine_id, &policy_generation_id).await;
        assert_eq!(
            text(&settled.body, "status"),
            "GENERATE_FAILED",
            "case {:?}: the generation reaches the modelled status of a request that \
             generated nothing, got {}",
            row.case,
            settled.body
        );
        let reasons = settled
            .body
            .get("statusReasons")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reasons.len(),
            1,
            "case {:?}: the terminal status carries the one reason that says what was not \
             performed, got {}",
            row.case,
            settled.body
        );
        assert!(
            reasons
                .first()
                .and_then(Value::as_str)
                .is_some_and(|reason| !reason.trim().is_empty()),
            "case {:?}: that reason says something, got {}",
            row.case,
            settled.body
        );
        assert_ne!(
            settled.body.get("updatedAt"),
            settled.body.get("createdAt"),
            "case {:?}: the status moved, so the instant it was last updated at did too, \
             got {}",
            row.case,
            settled.body
        );
        // The summary read reports the same terminal status, off the same record.
        let settled_summary =
            get_generation_summary(&router, &policy_engine_id, &policy_generation_id).await;
        assert_eq!(
            (
                settled_summary.status,
                text(&settled_summary.body, "status")
            ),
            (200, "GENERATE_FAILED".to_string()),
            "case {:?}: the summary reports the status the read does, got {} ({})",
            row.case,
            settled_summary.status,
            settled_summary.body
        );
    }
}

/// A generation is recorded only in an engine this account holds, is addressed by its own
/// id, and a replayed `clientToken` answers with the generation that token first produced.
#[tokio::test]
async fn a_generation_is_addressed_through_its_own_engine() {
    let router = router();
    // Every id below satisfies `ResourceId`'s pattern, so the refusal is the handler's
    // lookup and not the boundary constraint walk: the shortest id the pattern admits, one
    // carrying underscores, one at the top of the length range, and one whose suffix is
    // all underscores.
    let unknown = [
        "A-0123456789",
        "Missing_engine-abcdefghij",
        "Engine_with_a_long_but_valid_name_for_account-zz00zz00zz",
        "Underscores-__________",
    ];
    let body = json!({
        "name": "AnyGeneration",
        "content": {"rawText": "Allow readers to list orders."},
        "resource": {"arn": format!(
            "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
        )},
    });
    for policy_engine_id in unknown {
        let refused = start_generation(&router, policy_engine_id, &body).await;
        assert_eq!(
            (refused.status, error_code(&refused.body)),
            (404, "ResourceNotFoundException".to_string()),
            "case {policy_engine_id:?}: expected HTTP 404 ResourceNotFoundException, got \
             {} ({})",
            refused.status,
            refused.body
        );
        assert_eq!(
            text(&refused.body, "message"),
            engine_not_found_message(policy_engine_id),
            "case {policy_engine_id:?}: the refusal names the engine the path carried, got {}",
            text(&refused.body, "message")
        );
        assert!(
            refused.body.get("policyGenerationId").is_none(),
            "case {policy_engine_id:?}: a refused start answers no success envelope, got {}",
            refused.body
        );
        // Nothing was recorded by the refused call: a read through that path resolves no
        // engine either, so it reports the engine the path carried.
        let read = get_generation(&router, policy_engine_id, "AnyGeneration-0123456789").await;
        assert_eq!(
            (read.status, text(&read.body, "message")),
            (404, engine_not_found_message(policy_engine_id)),
            "case {policy_engine_id:?}: the refused start left no generation behind and the \
             read names the engine the path carried, got {} ({})",
            read.status,
            read.body
        );
    }

    let first = create_policy_engine(&router, "First_engine").await;
    let second = create_policy_engine(&router, "Second_engine").await;
    let first_id = text(&first.body, "policyEngineId");
    let second_id = text(&second.body, "policyEngineId");
    assert!(
        !first_id.is_empty() && !second_id.is_empty() && first_id != second_id,
        "setup: two engines are two resources, got {first_id:?} and {second_id:?}"
    );

    let started = start_generation(&router, &first_id, &body).await;
    assert_eq!(
        started.status, 202,
        "setup: the generation must be recorded, got {} ({})",
        started.status, started.body
    );
    let policy_generation_id = text(&started.body, "policyGenerationId");

    for (case, read) in [
        (
            "the full read",
            get_generation(&router, &second_id, &policy_generation_id).await,
        ),
        (
            "the summary read",
            get_generation_summary(&router, &second_id, &policy_generation_id).await,
        ),
    ] {
        assert_eq!(
            (read.status, text(&read.body, "message")),
            (404, generation_not_found_message(&policy_generation_id)),
            "case {case:?}: a generation of one engine is not readable through another, got \
             {} ({})",
            read.status,
            read.body
        );
    }

    let missing = get_generation(&router, &first_id, "NoSuchGeneration-0123456789").await;
    assert_eq!(
        (
            missing.status,
            error_code(&missing.body),
            text(&missing.body, "message")
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            generation_not_found_message("NoSuchGeneration-0123456789")
        ),
        "an id no generation of the engine carries is the modelled 404, got {} ({})",
        missing.status,
        missing.body
    );
}

/// "If you retry a request with the same client token, the service returns the same response
/// without starting a duplicate generation", and a request carrying another token starts one
/// of its own.
#[tokio::test]
async fn a_replayed_client_token_answers_with_the_first_generation() {
    let router = router();
    let engine = create_policy_engine(&router, "Token_engine").await;
    let policy_engine_id = text(&engine.body, "policyEngineId");
    // `ClientToken` is 33..256 characters of `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`.
    let tokens = [
        "Aa0000000000000000000000000000000",
        "Replayed-client-token-for-the-generation",
    ];
    for token in tokens {
        let body = json!({
            "name": "Replayed",
            "content": {"rawText": "Permit readers to list orders."},
            "resource": {"arn": format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
            )},
            "clientToken": token,
        });
        let first = start_generation(&router, &policy_engine_id, &body).await;
        let replay = start_generation(&router, &policy_engine_id, &body).await;
        assert_eq!(
            (first.status, replay.status),
            (202, 202),
            "case {token:?}: both calls are accepted, got {} and {}",
            first.status,
            replay.status
        );
        assert_eq!(
            (
                text(&replay.body, "policyGenerationId"),
                replay.body.get("createdAt").cloned()
            ),
            (
                text(&first.body, "policyGenerationId"),
                first.body.get("createdAt").cloned()
            ),
            "case {token:?}: the replay answers with the generation the token first \
             produced, got {} after {}",
            replay.body,
            first.body
        );
    }
    // Two tokens are two generations, so the replay above is the token's doing and not a
    // store that holds one generation per engine.
    let one = start_generation(
        &router,
        &policy_engine_id,
        &json!({
            "name": "Replayed",
            "content": {"rawText": "Permit readers to list orders."},
            "resource": {"arn": format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
            )},
            "clientToken": tokens[0],
        }),
    )
    .await;
    let other = start_generation(
        &router,
        &policy_engine_id,
        &json!({
            "name": "Replayed",
            "content": {"rawText": "Permit readers to list orders."},
            "resource": {"arn": format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
            )},
            "clientToken": tokens[1],
        }),
    )
    .await;
    assert_ne!(
        text(&one.body, "policyGenerationId"),
        text(&other.body, "policyGenerationId"),
        "two client tokens are two generations, got {} and {}",
        one.body,
        other.body
    );

    // A replay is a replay only on the engine the first request addressed: the same token
    // sent against another engine starts that engine's own generation, and against an id
    // naming no engine it is refused the 404 an unknown engine is owed rather than
    // answering with the first engine's generation.
    let elsewhere = create_policy_engine(&router, "Other_token_engine").await;
    let other_engine_id = text(&elsewhere.body, "policyEngineId");
    let body = json!({
        "name": "Replayed",
        "content": {"rawText": "Permit readers to list orders."},
        "resource": {"arn": format!(
            "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
        )},
        "clientToken": tokens[0],
    });
    let against_other = start_generation(&router, &other_engine_id, &body).await;
    assert_eq!(
        (
            against_other.status,
            text(&against_other.body, "policyEngineId")
        ),
        (202, other_engine_id.clone()),
        "the token replayed against another engine starts a generation in THAT engine, got \
         {} ({})",
        against_other.status,
        against_other.body
    );
    assert_ne!(
        text(&against_other.body, "policyGenerationId"),
        text(&one.body, "policyGenerationId"),
        "and it is not the generation the first engine holds, got {} and {}",
        against_other.body,
        one.body
    );
    let against_unknown = start_generation(&router, "No_such_engine-abcdefghij", &body).await;
    assert_eq!(
        (
            against_unknown.status,
            text(&against_unknown.body, "message")
        ),
        (404, engine_not_found_message("No_such_engine-abcdefghij")),
        "and against an id naming no engine the token hides no refusal, got {} ({})",
        against_unknown.status,
        against_unknown.body
    );
}

/// A `CreatePolicy` whose `definition` references a GENERATED asset is resolved against the
/// generation that would hold it: a generation the engine does not hold is the modelled 404
/// for the generation, an asset the generation does not hold is the modelled 404 for the
/// asset, and neither call creates a policy.
#[tokio::test]
async fn a_policy_from_an_unknown_generated_asset_is_refused() {
    let router = router();
    let engine = create_policy_engine(&router, "Asset_engine").await;
    let policy_engine_id = text(&engine.body, "policyEngineId");
    let started = start_generation(
        &router,
        &policy_engine_id,
        &json!({
            "name": "Asset_generation",
            "content": {"rawText": "Allow the orders agent to read invoices."},
            "resource": {"arn": format!(
                "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:gateway/Orders_gw-abcdefghij"
            )},
        }),
    )
    .await;
    assert_eq!(
        started.status, 202,
        "setup: the generation must be recorded, got {} ({})",
        started.status, started.body
    );
    let policy_generation_id = text(&started.body, "policyGenerationId");

    // Every asset id below is a well-formed `ResourceId`, so what refuses the create is the
    // resolution of the reference and not the boundary constraint walk.
    let unknown_assets = [
        "A-0123456789",
        "Asset_generation-abcdefghij",
        "Generated_asset_with_a_long_but_valid_name-zz00zz00zz",
        "Underscores-__________",
    ];
    for (index, asset_id) in unknown_assets.iter().enumerate() {
        let refused = create_policy(
            &router,
            &policy_engine_id,
            &json!({
                "name": format!("FromAsset{index}"),
                "definition": {"policyGeneration": {
                    "policyGenerationId": policy_generation_id,
                    "policyGenerationAssetId": asset_id,
                }},
            }),
        )
        .await;
        assert_eq!(
            (refused.status, error_code(&refused.body)),
            (404, "ResourceNotFoundException".to_string()),
            "case {asset_id:?}: an asset the generation does not hold is the modelled 404, \
             got {} ({})",
            refused.status,
            refused.body
        );
        assert_eq!(
            text(&refused.body, "message"),
            asset_not_found_message(asset_id),
            "case {asset_id:?}: the refusal names the asset the definition referenced, got {}",
            text(&refused.body, "message")
        );
        assert!(
            refused.body.get("policyId").is_none(),
            "case {asset_id:?}: a refused create answers no success envelope, got {}",
            refused.body
        );
    }

    // A generation the engine holds none of is reported as the missing GENERATION, which is
    // the resource the reference could not be resolved against.
    for unknown_generation in [
        "A-0123456789",
        "Missing_generation-abcdefghij",
        "Underscores-__________",
    ] {
        let refused = create_policy(
            &router,
            &policy_engine_id,
            &json!({
                "name": "FromMissingGeneration",
                "definition": {"policyGeneration": {
                    "policyGenerationId": unknown_generation,
                    "policyGenerationAssetId": "Asset_generation-abcdefghij",
                }},
            }),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                error_code(&refused.body),
                text(&refused.body, "message")
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                generation_not_found_message(unknown_generation)
            ),
            "case {unknown_generation:?}: the refusal names the generation the definition \
             referenced, got {} ({})",
            refused.status,
            refused.body
        );
    }

    // The refused creates left no policy behind, and a policy whose definition carries its
    // own statement is still created in the same engine — the resolution refuses only a
    // reference that resolves to nothing.
    let listed = send(
        &router,
        "GET",
        &format!("/policy-engines/{policy_engine_id}/policies"),
        None,
    )
    .await;
    assert_eq!(
        (
            listed.status,
            listed
                .body
                .get("policies")
                .and_then(Value::as_array)
                .map(Vec::len)
        ),
        (200, Some(0)),
        "the refused creates stored no policy, got {} ({})",
        listed.status,
        listed.body
    );
    let created = create_policy(
        &router,
        &policy_engine_id,
        &json!({
            "name": "WithItsOwnStatement",
            "definition": {"cedar": {"statement":
                "permit(principal, action == Action::\"invokeTool\", \
                 resource is AgentCore::Gateway);"
            }},
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "a definition carrying its own statement is still created, got {} ({})",
        created.status, created.body
    );
}
