// SPDX-License-Identifier: CC0-1.0

//! The Amazon EKS cluster an AWS Batch compute environment is bound to, read from BOTH sides on
//! one engine: Batch's own create and reader, and the service that HOLDS the cluster and the
//! access entry on it.
//!
//! RULE: **a compute environment created with an `eksConfiguration` is bound to a cluster of
//! Amazon EKS, which "must exist before the compute environment can be created", so the create
//! RESOLVES that cluster through `eks:DescribeCluster` before it stores anything — relaying what
//! that service answers for a cluster the caller cannot read, and refusing the configuration the
//! cluster cannot serve (a Kubernetes version outside the window Batch supports, an `accessEntry`
//! asking Batch to stop managing one on a cluster that authenticates only through access
//! entries) — and the access entry `eksConfiguration.accessEntry` records is a resource of THAT
//! cluster: Batch creates and deletes it there for the principal it assumes, and
//! `accessEntry.status` reports the state it observes on the cluster.** A refused create stores
//! nothing, so a client is never handed a valid-looking environment bound to a cluster that is
//! not there.
//!
//! Sources: `smithy_query(query="shape",shape="EksConfiguration,EksAccessEntry")` for the
//! members and the rule DISABLED is rejected by ("this value is rejected if the cluster's
//! `authenticationMode` is `API`, because such a cluster doesn't support the `aws-auth`
//! ConfigMap"), `smithy_query(query="doc",shape="CreateComputeEnvironmentRequest",
//! member="eksConfiguration")` for the permission the caller must hold, and
//! `smithy_query(query="operation",operation="CreateAccessEntry,ListAccessEntries,
//! ListAssociatedAccessPolicies")` for the readers the entry is resolved through.
//!
//! The rows differ along what the rule generalises over: whether the cluster exists at all, the
//! cluster's `authenticationMode` (`CONFIG_MAP`, `API_AND_CONFIG_MAP`, `API`), the
//! `desiredState` the configuration records (`ENABLED`, `DISABLED`, `INHERIT_FROM_CLUSTER`, and
//! none at all), the operation that records it (the create and the update) and the reader the
//! outcome is read through (Batch's describe, and Amazon EKS's own access-entry readers).
//!
//! What is NOT asserted here: the window of Kubernetes versions itself and the entry-wise merge
//! of a submit's overrides, which need no second service and are pinned by the owning crate's
//! own unit tests (`state::kubernetes_versions`, `state::job_overrides`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The account this emulator mints its ARNs under.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The `CEStatus` a compute environment comes to rest in. Source:
/// `smithy_query(query="shape",shape="CEStatus")`.
const VALID: &str = "VALID";

/// `EksAccessEntryStatus`' two values, spelled out here rather than imported from the service
/// crate, so a wrong constant in the implementation cannot make this suite pass.
const ACTIVE: &str = "ACTIVE";

/// See [`ACTIVE`].
const INACTIVE: &str = "INACTIVE";

/// The principal AWS Batch manages the cluster's access entry for: this account's Batch
/// service-linked role, under IAM's reserved service-role path. Spelled out for the same reason
/// the statuses above are.
const BATCH_SERVICE_LINKED_ROLE: &str =
    "role/aws-service-role/batch.amazonaws.com/AWSServiceRoleForBatch";

/// The cluster-scoped access policy Amazon EKS publishes for AWS Batch, which the entry Batch
/// manages has to carry for the access to mean anything. Source: that service's own
/// `ListAccessPolicies` catalog.
const BATCH_CLUSTER_POLICY: &str = "arn:aws:eks::aws:cluster-access-policy/AWSBatchClusterPolicy";

/// The namespace-scoped half of that pair; see [`BATCH_CLUSTER_POLICY`].
const BATCH_NAMESPACE_POLICY: &str =
    "arn:aws:eks::aws:cluster-access-policy/AWSBatchNamespacePolicy";

/// The namespace every compute environment below has Batch manage pods in.
const NAMESPACE: &str = "batch-jobs";

/// The two sentences AWS Batch refuses `desiredState DISABLED` on an `API`-mode cluster with,
/// spelled out here rather than imported from the service crate, for the same reason the statuses
/// above are: a sentence of the emulator's own invention must not be able to make this suite pass.
const DISABLED_ON_API_REFUSAL: &str = "EKS Access Entry desiredState cannot be DISABLED when \
                                       cluster authentication mode is API. Clusters with API \
                                       authentication mode require an Access Entry for Batch \
                                       access.";

/// How long a wait below gives the clock: far above the spans this emulator gives a compute
/// environment's moves, and every wait looks again for the CONDITION rather than sleeping a
/// fixed stretch, so a loaded machine delays a row instead of breaking it.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// AWS Batch and Amazon EKS over ONE shared engine, the way `core/router/src/lib.rs` mounts
/// every service: the cluster a compute environment names and the access entry on it are Amazon
/// EKS's resources, so both sides of the rule are answered by the service that owns them. Each
/// service claims only requests scoped to its own signing name, so no call below is routed any
/// differently for the other's presence.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 credential scope naming `service`, which is what routes the request. The key id and
/// signature are not credentials: the router above runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// The status and the parsed body of one response.
fn answered(response: http::Response<Bytes>) -> (u16, Value) {
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&payload).into_owned()))
    };
    (status, parsed)
}

/// One AWS Batch call: a `restJson1` service, so `POST <uri>` with a JSON body.
async fn batch_call(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://batch.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("authorization", authorization("batch"))
        .header("content-type", "application/json")
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    answered(router.dispatch(request).await)
}

/// The same, for a call that must answer 200.
async fn batch(router: &MultiServiceRouter, case: &str, uri: &str, body: &Value) -> Value {
    let (status, parsed) = batch_call(router, uri, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Batch {uri}, got {status} with {parsed}"
    );
    parsed
}

/// One Amazon EKS call (`restJson1`, with its own method and URI), which must answer 200.
async fn eks(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Value {
    let payload = body.map(|json| json.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("eks.{REGION}.amazonaws.com"))
        .header("authorization", authorization("eks"))
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let (status, parsed) = answered(router.dispatch(request).await);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon EKS {method} {uri}, got {status} with \
         {parsed}"
    );
    parsed
}

/// Percent-encode one `@httpLabel` segment, the way an AWS SDK does, so a `/` inside a principal
/// ARN is not read as a segment separator.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// Create one Amazon EKS cluster at `authentication_mode` and answer its ARN.
async fn create_cluster(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    authentication_mode: &str,
) -> String {
    let created = eks(
        router,
        case,
        "POST",
        "/clusters",
        Some(json!({
            "name": name,
            "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/eksClusterRole"),
            "resourcesVpcConfig": {"subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"]},
            "accessConfig": {"authenticationMode": authentication_mode},
        })),
    )
    .await;
    created["cluster"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the created cluster's ARN in {created}"))
        .to_string()
}

/// The `eksConfiguration` a create carries for `cluster_arn`, asking for `desired_state`.
fn eks_configuration(cluster_arn: &str, desired_state: Option<&str>) -> Value {
    let mut configuration = json!({
        "eksClusterArn": cluster_arn,
        "kubernetesNamespace": NAMESPACE,
    });
    if let Some(desired_state) = desired_state {
        configuration["accessEntry"] = json!({"desiredState": desired_state});
    }
    configuration
}

/// A `CreateComputeEnvironment` body for an environment Batch orchestrates with Amazon EKS.
fn create_body(name: &str, configuration: &Value) -> Value {
    json!({
        "computeEnvironmentName": name,
        "type": "MANAGED",
        "state": "ENABLED",
        "eksConfiguration": configuration,
        "computeResources": {
            "type": "EC2",
            "maxvCpus": 16,
            "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
            "securityGroupIds": ["sg-aaaa1111"],
        },
    })
}

/// The records `DescribeComputeEnvironments` reports for `name`, which is empty for a name
/// nothing is stored under.
async fn records_for(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    let body = batch(
        router,
        case,
        "/v1/describecomputeenvironments",
        &json!({"computeEnvironments": [name]}),
    )
    .await;
    body["computeEnvironments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Look again until `name` reports `VALID`, then answer its record.
async fn until_valid(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let records = records_for(router, case, name).await;
        let record = records.first().cloned().unwrap_or(Value::Null);
        if record["status"].as_str() == Some(VALID) {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the compute environment never reached {VALID}, last {record}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the environment's `accessEntry.status` reads `status`, then answer the
/// `accessEntry` object it read.
async fn until_access_entry(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    status: &str,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let records = records_for(router, case, name).await;
        let entry = records
            .first()
            .and_then(|record| record.pointer("/eksConfiguration/accessEntry"))
            .cloned()
            .unwrap_or(Value::Null);
        if entry["status"].as_str() == Some(status) {
            return entry;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: accessEntry never reported {status}, last {entry}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The principals `ListAccessEntries` reports for `cluster`.
async fn listed_entries(router: &MultiServiceRouter, case: &str, cluster: &str) -> Vec<String> {
    let body = eks(
        router,
        case,
        "GET",
        &format!("/clusters/{}/access-entries", encoded(cluster)),
        None,
    )
    .await;
    body["accessEntries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.as_str().map(str::to_string))
        .collect()
}

/// Look again until the access entries of `cluster` do (or do not) carry `principal`.
async fn until_entry_present(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    principal: &str,
    present: bool,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = listed_entries(router, case, cluster).await;
        if listed.iter().any(|entry| entry == principal) == present {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {principal} present: {present} on {cluster}, last {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The policies `ListAssociatedAccessPolicies` reports for one principal's entry.
async fn associated_policies(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    principal: &str,
) -> Vec<String> {
    let body = eks(
        router,
        case,
        "GET",
        &format!(
            "/clusters/{}/access-entries/{}/access-policies",
            encoded(cluster),
            encoded(principal)
        ),
        None,
    )
    .await;
    body["associatedAccessPolicies"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|policy| policy["policyArn"].as_str().map(str::to_string))
        .collect()
}

/// One row of the binding table: what the configuration names, and what the create answers.
struct Row {
    case: &'static str,
    /// The `authenticationMode` of the cluster the environment is bound to, or `None` for a row
    /// that names a cluster Amazon EKS holds none of.
    authentication_mode: Option<&'static str>,
    /// The `accessEntry.desiredState` the configuration records, if any.
    desired_state: Option<&'static str>,
    /// Whether the create is accepted.
    accepted: bool,
}

/// RULE: a compute environment is created only for a cluster Amazon EKS answers for and only
/// with an access entry that cluster can serve — a cluster it holds none of is refused with the
/// sentence that service answered, and `desiredState DISABLED` is refused on a cluster whose
/// `authenticationMode` is `API` — and every refused create stores nothing.
#[tokio::test]
async fn a_compute_environment_is_created_only_for_a_cluster_eks_can_serve() {
    let router = router();
    let absent = format!("arn:aws:eks:{REGION}:{ACCOUNT}:cluster/never-created");

    let rows: &[Row] = &[
        Row {
            case: "a cluster Amazon EKS holds none of",
            authentication_mode: None,
            desired_state: None,
            accepted: false,
        },
        Row {
            case: "a cluster Amazon EKS holds none of, asking Batch to manage an entry",
            authentication_mode: None,
            desired_state: Some("ENABLED"),
            accepted: false,
        },
        Row {
            case: "a disabled entry on a cluster that authenticates only through entries",
            authentication_mode: Some("API"),
            desired_state: Some("DISABLED"),
            accepted: false,
        },
        Row {
            case: "a disabled entry on a cluster that carries the ConfigMap too",
            authentication_mode: Some("API_AND_CONFIG_MAP"),
            desired_state: Some("DISABLED"),
            accepted: true,
        },
        Row {
            case: "a disabled entry on a ConfigMap cluster",
            authentication_mode: Some("CONFIG_MAP"),
            desired_state: Some("DISABLED"),
            accepted: true,
        },
        Row {
            case: "an enabled entry on a cluster that authenticates only through entries",
            authentication_mode: Some("API"),
            desired_state: Some("ENABLED"),
            accepted: true,
        },
        Row {
            case: "an inherited entry on a cluster that authenticates only through entries",
            authentication_mode: Some("API"),
            desired_state: Some("INHERIT_FROM_CLUSTER"),
            accepted: true,
        },
        Row {
            case: "no access entry at all, on a ConfigMap cluster",
            authentication_mode: Some("CONFIG_MAP"),
            desired_state: None,
            accepted: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let cluster_arn = match row.authentication_mode {
            Some(mode) => {
                create_cluster(&router, row.case, &format!("cluster-{index}"), mode).await
            }
            None => absent.clone(),
        };
        let name = format!("ce-{index}");
        let (status, answered) = batch_call(
            &router,
            "/v1/createcomputeenvironment",
            &create_body(&name, &eks_configuration(&cluster_arn, row.desired_state)),
        )
        .await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: expected the create to be accepted, got {status} with {answered}",
                row.case
            );
            let record = until_valid(&router, row.case, &name).await;
            assert_eq!(
                record.pointer("/eksConfiguration/eksClusterArn"),
                Some(&json!(cluster_arn)),
                "case {:?}: expected the environment bound to the cluster it named, got {record}",
                row.case
            );
            continue;
        }

        // Every refusal of this operation is the modelled `ClientException` at HTTP 400.
        assert_eq!(
            status, 400,
            "case {:?}: expected the create refused with HTTP 400, got {status} with {answered}",
            row.case
        );
        assert_eq!(
            answered["__type"].as_str(),
            Some("ClientException"),
            "case {:?}: expected a ClientException, got {answered}",
            row.case
        );
        let message = answered["message"].as_str().unwrap_or_default();
        if row.authentication_mode.is_none() {
            // The sentence Amazon EKS answered for the cluster, carried through verbatim: that
            // service's own words about the cluster it holds none of, which is what names it.
            assert!(
                message.starts_with("No cluster found for name: never-created."),
                "case {:?}: expected the Amazon EKS sentence about the cluster, got {message:?}",
                row.case
            );
        } else {
            assert_eq!(
                message, DISABLED_ON_API_REFUSAL,
                "case {:?}: expected {DISABLED_ON_API_REFUSAL:?}, got {message:?}",
                row.case
            );
        }
        // A refused create stores nothing: the name it asked for names no environment.
        let records = records_for(&router, row.case, &name).await;
        assert!(
            records.is_empty(),
            "case {:?}: a refused create stores no compute environment, got {records:?}",
            row.case
        );
    }
}

/// RULE: the access entry `eksConfiguration.accessEntry` records is a resource of the CLUSTER —
/// Batch creates it there for the principal it assumes, with the access policies Amazon EKS
/// publishes for it, and deletes it again when every environment on the cluster asks Batch to
/// stop — and `accessEntry.status` is the state Batch observes on the cluster, `INACTIVE` while
/// that service holds none.
#[tokio::test]
async fn the_access_entry_lives_on_the_cluster_and_follows_the_recorded_state() {
    let router = router();
    let case = "an environment that asks Batch to manage the cluster's access entry";
    let principal = format!("arn:aws:iam::{ACCOUNT}:{BATCH_SERVICE_LINKED_ROLE}");

    let managed = create_cluster(&router, case, "managed-entry", "API_AND_CONFIG_MAP").await;
    let name = "ce-managed-entry";
    batch(
        &router,
        case,
        "/v1/createcomputeenvironment",
        &create_body(name, &eks_configuration(&managed, Some("ENABLED"))),
    )
    .await;

    let entry = until_access_entry(&router, case, name, ACTIVE).await;
    assert_eq!(
        entry["desiredState"].as_str(),
        Some("ENABLED"),
        "case {case:?}: expected the recorded desiredState beside the observed status, got {entry}"
    );
    // The entry EXISTS where Amazon EKS holds it, for the principal Batch assumes.
    until_entry_present(&router, case, "managed-entry", &principal, true).await;
    let policies = associated_policies(&router, case, "managed-entry", &principal).await;
    for expected in [BATCH_CLUSTER_POLICY, BATCH_NAMESPACE_POLICY] {
        assert!(
            policies.iter().any(|policy| policy == expected),
            "case {case:?}: expected {expected} on the Batch access entry, got {policies:?}"
        );
    }

    // Flipping the recorded state to DISABLED removes the entry from the cluster again, and the
    // status the environment reports follows it.
    let disabled = "the same environment, asking Batch to stop managing it";
    batch(
        &router,
        disabled,
        "/v1/updatecomputeenvironment",
        &json!({
            "computeEnvironment": name,
            "eksConfiguration": {"accessEntry": {"desiredState": "DISABLED"}},
        }),
    )
    .await;
    let entry = until_access_entry(&router, disabled, name, INACTIVE).await;
    assert_eq!(
        entry["desiredState"].as_str(),
        Some("DISABLED"),
        "case {disabled:?}: expected the updated desiredState, got {entry}"
    );
    until_entry_present(&router, disabled, "managed-entry", &principal, false).await;

    // An environment that records no desiredState at all still reports the state it OBSERVES,
    // and Batch adds no entry on a cluster that authenticates through the ConfigMap.
    let inherited = "an environment on a ConfigMap cluster that records no desiredState";
    let config_map = create_cluster(&router, inherited, "config-map-entry", "CONFIG_MAP").await;
    let quiet = "ce-config-map-entry";
    batch(
        &router,
        inherited,
        "/v1/createcomputeenvironment",
        &create_body(quiet, &eks_configuration(&config_map, None)),
    )
    .await;
    let record = until_valid(&router, inherited, quiet).await;
    let entry = record
        .pointer("/eksConfiguration/accessEntry")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        entry,
        json!({"status": INACTIVE}),
        "case {inherited:?}: expected the observed status alone, got {entry}"
    );
}

/// RULE: the refusal of an access entry a cluster cannot serve is the SAME two sentences whichever
/// operation would record it — an `UpdateComputeEnvironment` that would leave an environment on a
/// cluster authenticating only through entries asking Batch to stop managing one is refused with
/// AWS's words, and changes nothing a later caller sees.
#[tokio::test]
async fn the_same_refusal_words_an_update_that_would_stop_the_entry() {
    let router = router();
    let case = "an update that would ask Batch to stop on a cluster that authenticates only \
                through entries";
    let principal = format!("arn:aws:iam::{ACCOUNT}:{BATCH_SERVICE_LINKED_ROLE}");

    let cluster = create_cluster(&router, case, "updated-entry", "API").await;
    let name = "ce-updated-entry";
    batch(
        &router,
        case,
        "/v1/createcomputeenvironment",
        &create_body(name, &eks_configuration(&cluster, Some("ENABLED"))),
    )
    .await;
    until_access_entry(&router, case, name, ACTIVE).await;
    until_entry_present(&router, case, "updated-entry", &principal, true).await;

    let (status, answered) = batch_call(
        &router,
        "/v1/updatecomputeenvironment",
        &json!({
            "computeEnvironment": name,
            "eksConfiguration": {"accessEntry": {"desiredState": "DISABLED"}},
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the update refused with HTTP 400, got {status} with {answered}"
    );
    assert_eq!(
        answered["__type"].as_str(),
        Some("ClientException"),
        "case {case:?}: expected a ClientException, got {answered}"
    );
    assert_eq!(
        answered["message"].as_str(),
        Some(DISABLED_ON_API_REFUSAL),
        "case {case:?}: expected {DISABLED_ON_API_REFUSAL:?}, got {answered}"
    );

    // The refused update wrote nothing: the environment still records the state it was created
    // with, and the entry is still on the cluster where Amazon EKS holds it.
    let records = records_for(&router, case, name).await;
    assert_eq!(
        records
            .first()
            .and_then(|record| record.pointer("/eksConfiguration/accessEntry/desiredState")),
        Some(&json!("ENABLED")),
        "case {case:?}: a refused update leaves the recorded desiredState alone, got {records:?}"
    );
    until_entry_present(&router, case, "updated-entry", &principal, true).await;
}
