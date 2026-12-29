// SPDX-License-Identifier: CC0-1.0

//! What a DELETE of a NESTED resource of this data plane reports missing.
//!
//! THE RULE: a delete addressed to a resource nested under a parent in its request path
//! (`DELETE /datasets/{datasetId}/generations/{generationId}`,
//! `DELETE /capacity-providers/{capacityProviderId}/sessions/{sessionId}`) resolves the pair the
//! path spells as ONE lookup of the LEAF, and refuses every path that resolves no live leaf with
//! the modelled `ResourceNotFoundException` (HTTP 404) worded about that leaf — never about the
//! parent it was nested under, and never naming the parent's identifier. A parent the account
//! does not hold holds no leaf either, so it earns the leaf's sentence too. Each delete is
//! `@idempotent`, so what a repeated or raced delete is told is that the resource it addressed
//! is gone.
//!
//! The rows span what the rule generalises over:
//!
//! * which OPERATION deletes — `DeleteDatasetGeneration` and `DeleteCapacityProviderSession` —
//!   since the rule is this plane's and not one handler's;
//! * which STEP of the path does not resolve: a parent this account holds that holds no such
//!   leaf, and a parent this account does not hold at all;
//! * which FORM the identifiers arrive in, each inside the shape the model binds the label to:
//!   the shortest and the longest the shape admits, and ones carrying hyphens or underscores;
//! * whether the leaf EXISTED when the call arrived: never minted, or minted and already
//!   deleted by the same caller.
//!
//! Both AgentCore planes are mounted on ONE engine, exactly as `core/router/src/lib.rs` mounts
//! them: a dataset and a capacity provider are the CONTROL plane's resources, created through
//! its own API rather than by writing its state, and the generation is minted by this plane.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::label;

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The error code every refusal under test carries.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// How long the setup waits for a created dataset to report the status a generation needs, and
/// how long it waits between two looks. Generous: the wait is for the CONDITION, so it ends as
/// soon as the transition the clock owes is due.
const SETTLED_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLED_DEADLINE`].
const SETTLED_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The status a dataset reports once it can take generated examples.
const DATASET_ACTIVE: &str = "ACTIVE";

/// The operator role a capacity provider is managed as, inside `RoleArn`'s own pattern.
const OPERATOR_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentCoreCapacityProviderOperator";

/// A network of the right FORM for a provider this suite creates: which network it names decides
/// nothing here, the refusals being settled before any instance is placed.
const SUBNET_ID: &str = "subnet-0123456789abcdef0";
const SECURITY_GROUP_ID: &str = "sg-0123456789abcdef0";

/// The two AgentCore planes over ONE shared engine, as the router mounts them.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService::new(engine),
    );
    router
}

/// One call to the AgentCore endpoint. Both planes share a signing name and are told apart by
/// the route each model binds.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://bedrock-agentcore.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("bedrock-agentcore.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `restJson1` error code (`__type`) of an answer, or the empty string.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// One member of an answer as text, or the empty string.
fn text<'a>(body: &'a Value, member: &str) -> &'a str {
    body.get(member).and_then(Value::as_str).unwrap_or_default()
}

/// Create a dataset through the CONTROL plane and answer its `datasetId`, once it reports the
/// status a generation needs. Waits for that CONDITION rather than for a span of time.
async fn active_dataset(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        "/datasets",
        Some(json!({"datasetName": name, "schemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1"})),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "setup {name:?}: CreateDataset must be accepted, got {status} with {created}"
    );
    let dataset_id = text(&created, "datasetId").to_string();
    let giving_up_at = Instant::now() + SETTLED_DEADLINE;
    loop {
        let (status, read) = call(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        if status == 200 && text(&read, "status") == DATASET_ACTIVE {
            return dataset_id;
        }
        assert!(
            Instant::now() < giving_up_at,
            "setup {name:?}: the dataset must report {DATASET_ACTIVE}, last read {status} with \
             {read}"
        );
        tokio::time::sleep(SETTLED_POLL_INTERVAL).await;
    }
}

/// Start a generation of `dataset_id` and answer the `generationId` this plane minted.
async fn started_generation(router: &MultiServiceRouter, dataset_id: &str) -> String {
    let (status, started) = call(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(json!({
            "name": "nightly_run",
            "source": {
                "traceGeneration": {
                    "sourceConfig": {
                        "cloudWatchLogs": {
                            "serviceNames": ["checkout-agent"],
                            "startTime": "2026-01-01T00:00:00Z",
                            "endTime": "2026-01-08T00:00:00Z",
                        }
                    }
                }
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: StartDatasetGeneration must be accepted, got {status} with {started}"
    );
    text(&started, "generationId").to_string()
}

/// Create a capacity provider through the CONTROL plane and answer the id it minted.
async fn capacity_provider(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "PUT",
        "/capacity-providers",
        Some(json!({
            "name": name,
            "permissionsConfiguration": {
                "capacityProviderOperatorRoleArn": OPERATOR_ROLE_ARN,
            },
            "computeConfiguration": {
                "ec2Configuration": {
                    "launchTemplateSource": {
                        "launchParameters": {
                            "operatingSystem": "LINUX_X86_64",
                            "instanceRequirements": {"allowedInstanceTypes": ["m5.large"]},
                        }
                    },
                    "vpcConfiguration": {
                        "subnets": [SUBNET_ID],
                        "securityGroups": [SECURITY_GROUP_ID],
                    },
                }
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateCapacityProvider({name:?}) must be accepted, got {status} with {created}"
    );
    text(&created, "capacityProviderId").to_string()
}

/// WHICH nested resource a row addresses: the parent identifier its path carries, the leaf
/// identifier its path carries, and — derived from them — the path, and the sentence the leaf's
/// own API words a missing one with.
enum Addressed {
    /// `DELETE /datasets/{datasetId}/generations/{generationId}`.
    DatasetGeneration { dataset: String, generation: String },
    /// `DELETE /capacity-providers/{capacityProviderId}/sessions/{sessionId}`.
    CapacityProviderSession { provider: String, session: String },
}

impl Addressed {
    /// The request path this addresses, with every label escaped the way an SDK escapes one.
    fn path(&self) -> String {
        match self {
            Self::DatasetGeneration { dataset, generation } => format!(
                "/datasets/{}/generations/{}",
                label(dataset),
                label(generation)
            ),
            Self::CapacityProviderSession { provider, session } => format!(
                "/capacity-providers/{}/sessions/{}",
                label(provider),
                label(session)
            ),
        }
    }

    /// The sentence the LEAF's own API words a missing one with: fixed text for a generation,
    /// which quotes no identifier back, and fixed text around the session id for a session.
    fn leaf_not_found(&self) -> String {
        match self {
            Self::DatasetGeneration { .. } => "Dataset generation not found".to_string(),
            Self::CapacityProviderSession { session, .. } => {
                format!("CapacityProviderSession not found: {session}")
            }
        }
    }

    /// The PARENT identifier the path carries, which the refusal may not name.
    fn parent(&self) -> &str {
        match self {
            Self::DatasetGeneration { dataset, .. } => dataset,
            Self::CapacityProviderSession { provider, .. } => provider,
        }
    }
}

/// Every delete of a nested resource that resolves no live leaf is refused about the LEAF.
#[tokio::test]
async fn a_nested_delete_reports_the_resource_its_path_addressed() {
    let router = router();
    let dataset = active_dataset(&router, "nested_delete_dataset").await;
    let provider = capacity_provider(&router, "nestedDeleteProvider").await;

    // A `datasetId` inside `^[a-zA-Z0-9_-]{1,110}$` that no create ever named, in the shortest
    // and the longest form the shape admits, so the row is about the resource and not the id.
    let absent_dataset = "no_such_dataset".to_string();
    let shortest_dataset = "d".to_string();
    let longest_dataset = "d".repeat(110);
    // A `generationId` inside `^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$` that this plane
    // never minted, and one carrying underscores.
    let absent_generation = "gen-never-minted-0a1b2c3d4e".to_string();
    let underscored_generation = "gen_never_minted-9z8y7x6w5v".to_string();
    // A `capacityProviderId` inside `^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$` (len 12..59)
    // that no create ever minted.
    let absent_provider = "neverCreated-0a1b2c3d4e".to_string();

    // (case, what the path addresses)
    let rows: Vec<(&str, Addressed)> = vec![
        (
            "a generation the dataset never held",
            Addressed::DatasetGeneration {
                dataset: dataset.clone(),
                generation: absent_generation.clone(),
            },
        ),
        (
            "a generation carrying underscores the dataset never held",
            Addressed::DatasetGeneration {
                dataset: dataset.clone(),
                generation: underscored_generation.clone(),
            },
        ),
        (
            "a generation of a dataset the account does not hold",
            Addressed::DatasetGeneration {
                dataset: absent_dataset,
                generation: absent_generation.clone(),
            },
        ),
        (
            "a generation of the shortest dataset id naming no dataset",
            Addressed::DatasetGeneration {
                dataset: shortest_dataset,
                generation: absent_generation.clone(),
            },
        ),
        (
            "a generation of the longest dataset id naming no dataset",
            Addressed::DatasetGeneration {
                dataset: longest_dataset,
                generation: underscored_generation,
            },
        ),
        (
            "a session the provider never started",
            Addressed::CapacityProviderSession {
                provider: provider.clone(),
                session: "session_never_started_0001".to_string(),
            },
        ),
        (
            "the shortest session id the shape admits",
            Addressed::CapacityProviderSession {
                provider: provider.clone(),
                session: "a".to_string(),
            },
        ),
        (
            "the longest session id the shape admits",
            Addressed::CapacityProviderSession {
                provider,
                session: "s".repeat(100),
            },
        ),
        (
            "a session of a provider the account does not hold",
            Addressed::CapacityProviderSession {
                provider: absent_provider.clone(),
                session: "sim2real-session-0001".to_string(),
            },
        ),
        (
            "the longest session id, of a provider the account does not hold",
            Addressed::CapacityProviderSession {
                provider: absent_provider,
                session: "s".repeat(100),
            },
        ),
    ];

    for (case, addressed) in rows {
        let expected = addressed.leaf_not_found();
        let (status, refused) = call(&router, "DELETE", &addressed.path(), None).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, RESOURCE_NOT_FOUND),
            "case {case:?}: expected the modelled 404 for a path that resolves no leaf, got \
             {status} with {refused}"
        );
        assert_eq!(
            text(&refused, "message"),
            expected,
            "case {case:?}: expected the refusal to state {expected:?}, got {refused}"
        );
        // The equality above already settles that the parent is not named; this states it
        // outright, for every identifier long enough not to occur inside the sentence's own
        // words (a one-character id is a substring of ordinary English).
        if addressed.parent().len() > 3 {
            assert!(
                !text(&refused, "message").contains(addressed.parent()),
                "case {case:?}: expected the refusal not to name the parent {:?}, got {refused}",
                addressed.parent()
            );
        }
    }
}

/// The same rule on the leaf this plane MINTS: a generation deletes once, and the repeat of that
/// delete — which the `@idempotent` operation invites — is refused about the generation.
#[tokio::test]
async fn a_repeated_delete_of_a_minted_generation_is_refused_about_it() {
    let router = router();
    let dataset = active_dataset(&router, "nested_delete_round_trip").await;
    let generation = started_generation(&router, &dataset).await;
    let path = format!("/datasets/{dataset}/generations/{generation}");

    let (status, read) = call(&router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "expected the minted generation to read back before it is deleted, got {status} with \
         {read}"
    );

    let (status, deleted) = call(&router, "DELETE", &path, None).await;
    assert_eq!(
        (status, text(&deleted, "generationId")),
        (202, generation.as_str()),
        "expected the delete accepted for the generation it names, got {status} with {deleted}"
    );

    // (case, the path the repeat addresses) — the same generation again, and the same generation
    // under a dataset the account does not hold: both resolve no generation, so both are refused
    // about the generation.
    let rows: [(&str, String); 2] = [
        ("the same path again", path),
        (
            "the deleted generation under a dataset that is not there",
            format!("/datasets/no_such_dataset/generations/{generation}"),
        ),
    ];
    for (case, path) in rows {
        let (status, refused) = call(&router, "DELETE", &path, None).await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (404, RESOURCE_NOT_FOUND, "Dataset generation not found"),
            "case {case:?}: expected the repeat refused about the generation, got {status} with \
             {refused}"
        );
    }
}
