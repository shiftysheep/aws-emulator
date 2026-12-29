// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the member a caller may not assert for itself, driven over HTTP
//! through the real router so every assertion goes through routing, deserialization, the
//! handler and serialization.
//!
//! The rule under test: `provenance` is reserved for the service principal that
//! auto-detects registry records, so EVERY write path the model declares the member on
//! rejects a request that includes it with the modelled 403 `AccessDeniedException` and
//! writes nothing — whatever the lineage carries, and whichever of the two operations
//! carries it. A record created through this control plane therefore reports no lineage
//! beside the `createdByAutoDetection: false` it records.
//!
//! Every test asserts over a TABLE of inputs, so it holds for a class of requests rather
//! than for the one body a recording happened to carry. The rows differ along the number of
//! lineage entries the list holds (`ProvenanceList` admits at most one, so an empty list is
//! the other count), along the optional members an entry carries (`sourceType`,
//! `sourceDetails`), along which member of the source-details union is populated, and along
//! the record type the create addresses.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region in the test's SigV4 credential scope; every minted ARN carries it.
const REGION: &str = "us-west-2";

/// A signed-looking request, so the router resolves this service's signing name
/// (`agent-registry`). The signature itself is never checked: the test router runs with
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTAGENTREGISTRY/20260101/us-west-2/agent-registry/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// How long a wait for a transition the clock owes may take before a test gives up.
/// Generous on purpose: the wait is on the CONDITION, so a loaded host only polls more.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll loop pauses between two looks at a resource.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The modelled error a write that asserts a lineage is refused with, and the status it
/// carries (`smithy_query(query="shape", shape="AccessDeniedException")`).
const ACCESS_DENIED: (u16, &str) = (403, "AccessDeniedException");

/// The sentence this service states that refusal with, on either write path.
const RESERVED_SENTENCE: &str = "provenance is reserved for the Agent Registry auto-detection \
                                 service principal and cannot be asserted by this caller";

/// An MCP server definition a supported MCP server schema version accepts.
const MCP_SERVER_DEFINITION: &str =
    r#"{"name":"com.example/checkout","description":"Checkout tools","version":"1.4.2"}"#;

/// One HTTP answer, reduced to what these tests assert on.
struct Reply {
    status: u16,
    body: Value,
    /// The wire error code (`x-amzn-errortype`), present only on a failure.
    error_code: Option<String>,
}

impl Reply {
    fn str_field(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }

    fn field(&self, name: &str) -> &Value {
        &self.body[name]
    }

    fn message(&self) -> String {
        self.body["message"]
            .as_str()
            .or_else(|| self.body["Message"].as_str())
            .unwrap_or_default()
            .to_string()
    }
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Reply {
    let payload = match &body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serializable body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://agent-registry-control.{REGION}.amazonaws.com{path}"
        ))
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.rsplit('#').next().unwrap_or(value).to_string());
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        body,
        error_code,
    }
}

/// Percent-encode a path segment the way an SDK encodes a non-greedy `@httpLabel`.
fn encode_label(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn id_of(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// A `descriptors` value per `RecordType`, so each row carries a descriptor of its own
/// shape. Member names are `Descriptors`' own
/// (`smithy_query(query="shape", shape="Descriptors")`).
fn descriptors_for(record_type: &str) -> Value {
    match record_type {
        "MCP" => {
            json!({ "mcpServer": { "data": MCP_SERVER_DEFINITION, "dataSchemaVersion": "2025-06-18" } })
        }
        "AGENT" => {
            json!({ "a2aAgentCard": { "data": "{\"name\":\"checkout\"}", "dataSchemaVersion": "0.2.1" } })
        }
        "SKILL" => json!({ "agentSkillsDefinition": { "data": "{\"skills\":[]}" } }),
        "GATEWAY" => {
            json!({ "http": { "source": { "fromUrl": { "url": "https://example.test/gateway" } } } })
        }
        _ => json!({ "custom": { "data": "{\"anything\":true}" } }),
    }
}

async fn create_record(router: &MultiServiceRouter, registry: &str, body: Value) -> Reply {
    call(
        router,
        "POST",
        &format!("/registries/{}/records", encode_label(registry)),
        Some(body),
    )
    .await
}

async fn get_record(router: &MultiServiceRouter, registry: &str, record: &str) -> Reply {
    call(
        router,
        "GET",
        &format!(
            "/registries/{}/records/{}",
            encode_label(registry),
            encode_label(record)
        ),
        None,
    )
    .await
}

async fn update_record(
    router: &MultiServiceRouter,
    registry: &str,
    record: &str,
    body: Value,
) -> Reply {
    call(
        router,
        "PATCH",
        &format!(
            "/registries/{}/records/{}",
            encode_label(registry),
            encode_label(record)
        ),
        Some(body),
    )
    .await
}

async fn list_records(router: &MultiServiceRouter, registry: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/registries/{}/records-list", encode_label(registry)),
        Some(json!({})),
    )
    .await
}

/// Look at a record until it reports `wanted`, or give up at the deadline. The wait is on
/// the CONDITION — a transition the clock owes — never on a fixed span.
async fn record_reaching(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    record: &str,
    wanted: &str,
) -> Reply {
    let started = std::time::Instant::now();
    loop {
        let reply = get_record(router, registry, record).await;
        if reply.str_field("status") == wanted {
            return reply;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the record never reached {wanted}, last answer {} {:?}",
            reply.status,
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A `READY` registry, created through this service's own operations.
async fn ready_registry(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = call(router, "POST", "/registries", Some(json!({ "name": name }))).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: CreateRegistry must answer 202, got {} {:?}",
        created.status, created.body
    );
    let registry_id = id_of(created.str_field("registryArn")).to_string();

    let started = std::time::Instant::now();
    loop {
        let reply = call(
            router,
            "GET",
            &format!("/registries/{}", encode_label(&registry_id)),
            None,
        )
        .await;
        if reply.str_field("status") == "READY" {
            return registry_id;
        }
        assert!(
            started.elapsed() < TRANSITION_DEADLINE,
            "case {case:?}: the registry never became READY, last answer {} {:?}",
            reply.status,
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The lineages a caller may not assert, one row per shape a request could carry. Enum
/// values, the source id's ARN form and the source-details members are the model's own
/// (`smithy_query(query="shape", shape="Provenance,SourceType,SourceDetails")`); the third
/// element of each row is the `RecordType` the create addresses, so the refusal is shown to
/// be about the member rather than about one record shape.
fn refused_rows() -> Vec<(&'static str, Value, &'static str)> {
    vec![
        // The list's other admitted count: `ProvenanceList` has `@length(max: 1)`, so a
        // request either carries one entry or none at all. An empty list still INCLUDES the
        // member, so it is refused with the rest.
        ("an empty lineage", json!([]), "MCP"),
        (
            "an entry with only its required members",
            json!([{
                "relation": "DETECTED_FROM",
                "sourceId": format!("arn:aws:bedrock-agentcore:{REGION}:012345678901:runtime/r-1")
            }]),
            "AGENT",
        ),
        (
            "an entry naming its source type",
            json!([{
                "relation": "DETECTED_FROM",
                "sourceId": format!("arn:aws:quicksight:{REGION}:012345678901:agent/a-1"),
                "sourceType": "AWS::QuickSight::Agent"
            }]),
            "SKILL",
        ),
        (
            "an entry carrying AgentCore Gateway source details",
            json!([{
                "relation": "DETECTED_FROM",
                "sourceId": format!("arn:aws:bedrock-agentcore:{REGION}:012345678901:gateway/g-1"),
                "sourceType": "AWS::BedrockAgentCore::Gateway",
                "sourceDetails": { "agentcoreGateway": { "protocolType": "MCP" } }
            }]),
            "GATEWAY",
        ),
        (
            "an entry carrying EKS Deployment source details",
            json!([{
                "relation": "DETECTED_FROM",
                "sourceId": format!("arn:aws:eks:{REGION}:012345678901:deployment/checkout"),
                "sourceType": "AWS::EKS::Deployment",
                "sourceDetails": {
                    "eksDeployment": {
                        "clusterArn": format!("arn:aws:eks:{REGION}:012345678901:cluster/agents"),
                        "namespace": "agents",
                        "deploymentName": "checkout",
                        "workloadType": "AGENT"
                    }
                }
            }]),
            "CUSTOM",
        ),
    ]
}

/// Assert one refusal: the modelled status and error code, and the sentence this service
/// states it with.
fn assert_refused(case: &str, path: &str, refused: &Reply) {
    assert_eq!(
        (refused.status, refused.error_code.as_deref()),
        (ACCESS_DENIED.0, Some(ACCESS_DENIED.1)),
        "case {case:?}: {path} must answer the modelled {} {}, got {} {:?}",
        ACCESS_DENIED.0,
        ACCESS_DENIED.1,
        refused.status,
        refused.body
    );
    assert_eq!(
        refused.message(),
        RESERVED_SENTENCE,
        "case {case:?}: {path} must state why the member is refused, got {:?}",
        refused.message()
    );
}

#[tokio::test]
async fn every_write_path_refuses_a_caller_asserted_provenance() {
    let router = router();
    let registry_id = ready_registry(&router, "setup", "reserved-provenance").await;

    // A settled record for the edit path to address, created without a lineage.
    let created = create_record(
        &router,
        &registry_id,
        json!({
            "name": "settled-record",
            "recordType": "MCP",
            "descriptors": descriptors_for("MCP")
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case \"setup\": a create without a lineage is accepted, got {} {:?}",
        created.status, created.body
    );
    let record_id = id_of(created.str_field("recordArn")).to_string();
    record_reaching(&router, "setup", &registry_id, &record_id, "DRAFT").await;

    for (case, provenance, record_type) in refused_rows() {
        // The create path: the member is refused, and nothing is written for the request
        // that carried it.
        let name = format!("refused-{}", record_type.to_lowercase());
        let refused = create_record(
            &router,
            &registry_id,
            json!({
                "name": name,
                "recordType": record_type,
                "descriptors": descriptors_for(record_type),
                "provenance": provenance.clone()
            }),
        )
        .await;
        assert_refused(case, "CreateRegistryRecord", &refused);
        assert!(
            refused.field("recordArn").is_null(),
            "case {case:?}: a refused create mints no record, got {:?}",
            refused.body
        );
        let listed = list_records(&router, &registry_id).await;
        let names: Vec<&str> = listed
            .field("registryRecords")
            .as_array()
            .map(|summaries| {
                summaries
                    .iter()
                    .filter_map(|summary| summary["name"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !names.contains(&name.as_str()),
            "case {case:?}: a refused create leaves no record behind, got {names:?}"
        );

        // The edit path: the same lineage on the same resource is refused the same way, so
        // the two write paths agree.
        let refused = update_record(
            &router,
            &registry_id,
            &record_id,
            json!({ "provenance": provenance }),
        )
        .await;
        assert_refused(case, "UpdateRegistryRecord", &refused);

        // And the record the refused edit addressed is untouched: it did not enter the
        // asynchronous update, and it reports no lineage.
        let got = get_record(&router, &registry_id, &record_id).await;
        assert_eq!(
            got.str_field("status"),
            "DRAFT",
            "case {case:?}: a refused edit starts no update, got {:?}",
            got.body
        );
        assert!(
            got.field("provenance").is_null(),
            "case {case:?}: no lineage a caller asserted is reported, got {:?}",
            got.field("provenance")
        );
    }
}

#[tokio::test]
async fn a_record_created_without_a_lineage_reports_none() {
    let router = router();
    let registry_id = ready_registry(&router, "setup", "lineage-free").await;

    // The rows differ along the record type, hence the descriptor shape: the refusal above
    // is about the reserved member, so a create that omits it is accepted whatever it
    // describes, and what it stores is what a read reports.
    for record_type in ["MCP", "SKILL", "CUSTOM"] {
        let case = format!("{record_type} without a lineage");
        let created = create_record(
            &router,
            &registry_id,
            json!({
                "name": format!("clean-{}", record_type.to_lowercase()),
                "recordType": record_type,
                "descriptors": descriptors_for(record_type)
            }),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: CreateRegistryRecord answers 202, got {} {:?}",
            created.status, created.body
        );
        let record_id = id_of(created.str_field("recordArn")).to_string();
        let got = record_reaching(&router, &case, &registry_id, &record_id, "DRAFT").await;
        assert!(
            got.field("provenance").is_null(),
            "case {case:?}: a record created through the API has no lineage, got {:?}",
            got.field("provenance")
        );
        assert_eq!(
            got.field("createdByAutoDetection"),
            &json!(false),
            "case {case:?}: a record created through the API is not auto-detected, got {:?}",
            got.body
        );
    }
}
