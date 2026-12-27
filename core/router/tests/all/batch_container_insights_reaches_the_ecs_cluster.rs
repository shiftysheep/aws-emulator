// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch Container Insights mode an AWS Batch compute environment records, and the
//! Amazon ECS cluster it reaches, driven end to end across the two services that own the facts on
//! one engine.
//!
//! The RULE under test: **`ecsSettings.containerInsights` on a compute environment is a setting of
//! the Amazon ECS CLUSTER Batch runs that environment's jobs on, so the mode a create records is
//! the one that cluster holds from the moment it exists, and an `UpdateComputeEnvironment` that
//! changes the mode writes it onto the same cluster.** `EcsSettings$containerInsights` "specifies
//! the CloudWatch Container Insights mode for the compute environment" with the values `ENABLED`,
//! `ENHANCED` and `DISABLED` ("if you don't specify a value, the default is `DISABLED`"), and
//! Amazon ECS holds that question of a cluster: `ClusterSetting$name` is `containerInsights` and
//! `Cluster$settings` "indicates whether CloudWatch Container Insights is on or off for a
//! cluster", in the spelling that service's own documentation uses ("set the `containerInsights`
//! account setting to `enhanced`" / "to `enabled`"). A client cannot verify — or turn off —
//! Container Insights for its Batch environments any other way: the setting is not a member Batch
//! reports back, it is a fact about the cluster.
//!
//! Only the assembled services can pin this: the cluster is Amazon ECS's resource, created through
//! that service's own API over the in-process callback, so what the setting reached is read with
//! `DescribeClusters` rather than out of Batch's own record.
//!
//! The rows differ along what the rule generalises over: WHICH mode the create records (each value
//! the member declares, and an environment that records none), and WHICH mode the update then
//! changes it to (on, enhanced, and off again) — so no row's verdict comes from the one recorded
//! pair.
//!
//! Nothing here asserts on the wall clock: every wait looks again for the CONDITION under a
//! generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and so the Region of every ARN minted for them.
const REGION: &str = "us-east-1";

/// The `CEStatus` a compute environment comes to rest in. Source:
/// `smithy_query(query="shape",shape="CEStatus")`.
const VALID: &str = "VALID";

/// The Amazon ECS cluster setting this suite reads, by the name that model gives it
/// (`smithy_query(query="shape",shape="ClusterSettingName")`).
const CONTAINER_INSIGHTS: &str = "containerInsights";

/// The values Amazon ECS holds that setting as, spelled out here rather than imported from a
/// service crate so a wrong constant in the implementation cannot make this suite pass. Source:
/// `smithy_query(query="doc",shape="ClusterSetting",member="value")` and the account setting's own
/// documentation.
const ENABLED: &str = "enabled";
const ENHANCED: &str = "enhanced";
const DISABLED: &str = "disabled";

/// How long one condition of this suite is given to hold, looked for rather than waited out: far
/// above the spans Batch owes a created environment, so a loaded machine delays the suite instead
/// of breaking it.
const DEADLINE: Duration = Duration::from_secs(180);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// AWS Batch and Amazon ECS over ONE shared engine, the way `core/router/src/lib.rs` mounts every
/// service: the cluster behind a compute environment is Amazon ECS's resource, so the two have to
/// be assembled for the setting to reach anything at all. Each claims only requests scoped to its
/// own signing name.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(engine),
    );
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

/// One AWS Batch call: a `restJson1` service, so `POST <uri>` with a JSON body, which must answer
/// 200.
async fn batch(router: &MultiServiceRouter, case: &str, uri: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://batch.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("authorization", authorization("batch"))
        .header("content-type", "application/json")
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let (status, parsed) = answered(router.dispatch(request).await);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Batch {uri}, got {status} with {parsed}"
    );
    parsed
}

/// One Amazon ECS call (`awsJson1_1`, `AmazonEC2ContainerServiceV20141113.<Operation>`).
async fn ecs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ecs"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        )
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let (status, parsed) = answered(router.dispatch(request).await);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon ECS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// The `ecsClusterArn` the compute environment `name` reports once it has settled `VALID`, looked
/// for rather than waited out.
async fn settled_cluster_arn(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = batch(
            router,
            case,
            "/v1/describecomputeenvironments",
            &json!({"computeEnvironments": [name]}),
        )
        .await;
        let detail = &described["computeEnvironments"][0];
        if detail["status"].as_str() == Some(VALID) {
            if let Some(arn) = detail["ecsClusterArn"].as_str() {
                return arn.to_string();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the compute environment must settle {VALID} naming its cluster, last \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The value Amazon ECS holds the `containerInsights` setting of `cluster` as, or `None` when it
/// holds no entry for that name.
async fn container_insights_of(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
) -> Option<String> {
    let described = ecs(
        router,
        case,
        "DescribeClusters",
        &json!({"clusters": [cluster], "include": ["SETTINGS"]}),
    )
    .await;
    let settings = described["clusters"][0]["settings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    settings
        .iter()
        .find(|setting| setting["name"].as_str() == Some(CONTAINER_INSIGHTS))
        .and_then(|setting| setting["value"].as_str())
        .map(str::to_string)
}

/// Look again until the `containerInsights` setting of `cluster` reads `wanted`.
async fn until_container_insights(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = container_insights_of(router, case, cluster).await;
        if read.as_deref() == Some(wanted) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster's {CONTAINER_INSIGHTS} setting never read {wanted:?}, \
             last {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: the mode the create records, the value the cluster must then hold, the mode an update
/// changes it to, and the value the cluster must hold after that.
struct Row {
    case: &'static str,
    /// The `ecsSettings.containerInsights` the create states, absent where it states none.
    created_with: Option<&'static str>,
    /// What Amazon ECS must hold for the cluster once the environment exists.
    cluster_holds: &'static str,
    /// The mode `UpdateComputeEnvironment` then states.
    updated_to: &'static str,
    /// What Amazon ECS must hold once that update has been made.
    then_holds: &'static str,
}

/// The rows: every value the member declares on the way in, an environment that records none, and
/// an update in each direction.
const ROWS: &[Row] = &[
    Row {
        case: "created ENABLED and turned off by an update",
        created_with: Some("ENABLED"),
        cluster_holds: ENABLED,
        updated_to: "DISABLED",
        then_holds: DISABLED,
    },
    Row {
        case: "created ENHANCED and turned off by an update",
        created_with: Some("ENHANCED"),
        cluster_holds: ENHANCED,
        updated_to: "DISABLED",
        then_holds: DISABLED,
    },
    Row {
        case: "created DISABLED and turned on by an update",
        created_with: Some("DISABLED"),
        cluster_holds: DISABLED,
        updated_to: "ENABLED",
        then_holds: ENABLED,
    },
    Row {
        case: "created stating no mode at all and turned on by an update",
        created_with: None,
        cluster_holds: DISABLED,
        updated_to: "ENHANCED",
        then_holds: ENHANCED,
    },
];

/// RULE: the Container Insights mode a compute environment records is the setting its Amazon ECS
/// cluster holds, from the create onwards and after every update that changes it.
#[tokio::test]
async fn the_container_insights_mode_a_compute_environment_records_reaches_its_ecs_cluster() {
    let router = router();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("batch-insights-ce-{index}");
        let mut request = json!({
            "computeEnvironmentName": &name,
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": 16,
                "subnets": [format!("subnet-insights-{index}")],
                "securityGroupIds": [format!("sg-insights-{index}")],
            },
        });
        if let Some(mode) = row.created_with {
            request["ecsSettings"] = json!({"containerInsights": mode});
        }
        batch(&router, case, "/v1/createcomputeenvironment", &request).await;

        // The cluster the environment names is the one Amazon ECS holds for it, and the mode the
        // create recorded is the setting that cluster carries.
        let cluster = settled_cluster_arn(&router, case, &name).await;
        until_container_insights(&router, case, &cluster, row.cluster_holds).await;

        // The update writes the new mode onto that same cluster.
        batch(
            &router,
            case,
            "/v1/updatecomputeenvironment",
            &json!({
                "computeEnvironment": &name,
                "ecsSettings": {"containerInsights": row.updated_to},
            }),
        )
        .await;
        until_container_insights(&router, case, &cluster, row.then_holds).await;

        // And the environment reports the mode it now records, so the two sides agree.
        let described = batch(
            &router,
            case,
            "/v1/describecomputeenvironments",
            &json!({"computeEnvironments": [&name]}),
        )
        .await;
        assert_eq!(
            described["computeEnvironments"][0]["ecsSettings"]["containerInsights"].as_str(),
            Some(row.updated_to),
            "case {case:?}: expected the environment to record the mode the update stated, got \
             {described}"
        );
    }
}
