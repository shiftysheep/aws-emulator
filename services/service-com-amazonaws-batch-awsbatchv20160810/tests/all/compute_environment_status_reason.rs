// SPDX-License-Identifier: CC0-1.0

//! The `statusReason` a COMPUTE ENVIRONMENT is described with, over the statuses its lifecycle
//! passes through.
//!
//! The RULE under test: **`ComputeEnvironmentDetail$statusReason` is the documented companion of
//! `status`, so every read that reports an environment's status reports the detail AWS Batch
//! publishes beside it — the fixed `ComputeEnvironment Healthy` for the settled, healthy
//! `VALID`, and nothing at all for a status the service publishes no fixed detail for.**
//!
//! `ComputeEnvironmentDetail$statusReason` is "a short, human-readable string to provide
//! additional details for the current status of the compute environment", the twin of
//! `JobQueueDetail$statusReason` ("… for the current status of the job queue"), which this
//! service already answers with its own published detail. Source:
//! `smithy_query(query="doc",shape="ComputeEnvironmentDetail",member="statusReason")` and
//! `smithy_query(query="shape",shape="CEStatus")` for the statuses an environment passes
//! through.
//!
//! What the rows span is the STATUS: the `CREATING` a create leaves, the settled `VALID` the
//! clock moves it to, the `UPDATING` an update leaves and the `VALID` it settles back into —
//! each read through the service's own front door rather than out of a state struct, so what a
//! client is told is what is asserted. The deletion is driven too, because the detail must not
//! survive the environment it belonged to.
//!
//! Every wait polls for its CONDITION under a generous deadline; nothing sleeps for a span and
//! nothing asserts on elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{batch, POLL_INTERVAL, VALID};

/// The environment this suite drives, named so nothing of it collides with another suite's
/// resources in the one test binary.
const ENVIRONMENT: &str = "cestatusreason-ce";

/// The detail AWS Batch publishes beside the settled, healthy status. Spelled out here rather
/// than imported, so a wrong constant in the implementation cannot make this suite pass.
const HEALTHY: &str = "ComputeEnvironment Healthy";

/// The transient statuses an environment passes through, which publish no fixed detail.
const CREATING: &str = "CREATING";
const UPDATING: &str = "UPDATING";

/// How long a wait below gives the clock, polled for the CONDITION rather than waited out.
const SETTLES_WITHIN: Duration = Duration::from_secs(60);

/// AWS Batch over one engine, beside the Amazon ECS that holds the cluster backing a managed
/// environment: the ARN a read reports for that cluster is that service's own.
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

/// The `ComputeEnvironmentDetail` this emulator reports for [`ENVIRONMENT`].
async fn described(router: &MultiServiceRouter) -> Value {
    let body = batch(
        router,
        "/v1/describecomputeenvironments",
        json!({"computeEnvironments": [ENVIRONMENT]}),
    )
    .await;
    body["computeEnvironments"][0].clone()
}

/// Look again until the environment reports `status`, and answer the detail it was reported
/// with — so the assertion reads the SAME answer the status came from.
async fn until_status(router: &MultiServiceRouter, status: &str) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let detail = described(router).await;
        if detail["status"].as_str() == Some(status) {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case waiting for {status:?}: expected the environment to reach it inside \
             {SETTLES_WITHIN:?}, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the published detail accompanies the settled, healthy status of a compute environment,
/// and no other status carries one.
#[tokio::test]
async fn a_compute_environment_is_described_with_the_detail_its_status_publishes() {
    let router = router();

    // A create leaves the environment in `CREATING`, which publishes no fixed detail: the FIRST
    // read after the create is the one that sees it, before the clock settles the environment.
    let created = batch(
        &router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": ENVIRONMENT,
            "type": "MANAGED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": 4,
                "subnets": ["subnet-0000000000000cafe"],
                "securityGroupIds": ["sg-0000000000000cafe"],
            },
        }),
    )
    .await;
    assert_eq!(
        created["computeEnvironmentName"].as_str(),
        Some(ENVIRONMENT),
        "setup: expected the create to answer the environment it made, got {created}"
    );
    let creating = described(&router).await;
    if creating["status"].as_str() == Some(CREATING) {
        assert_eq!(
            creating["statusReason"],
            Value::Null,
            "case {CREATING}: a status the service publishes no fixed detail for carries none, \
             got {creating}"
        );
    }

    // The clock settles it into `VALID`, which publishes the healthy detail.
    let valid = until_status(&router, VALID).await;
    assert_eq!(
        valid["statusReason"].as_str(),
        Some(HEALTHY),
        "case {VALID}: expected the published detail beside the settled status, got {valid}"
    );
    // Two reads at one instant answer identically: the detail is read off the record, not
    // invented per call.
    let again = described(&router).await;
    assert_eq!(
        again["statusReason"].as_str(),
        Some(HEALTHY),
        "case {VALID} read twice: expected the same published detail, got {again}"
    );

    // An update leaves it in `UPDATING`, which publishes no fixed detail — so the detail the
    // settled status carried is gone while the update is owed, and comes back with `VALID`.
    let updated = batch(
        &router,
        "/v1/updatecomputeenvironment",
        json!({"computeEnvironment": ENVIRONMENT, "state": "DISABLED"}),
    )
    .await;
    assert_eq!(
        updated["computeEnvironmentName"].as_str(),
        Some(ENVIRONMENT),
        "setup: expected the update to answer the environment it changed, got {updated}"
    );
    let updating = described(&router).await;
    if updating["status"].as_str() == Some(UPDATING) {
        assert_eq!(
            updating["statusReason"],
            Value::Null,
            "case {UPDATING}: a status the service publishes no fixed detail for carries none, \
             got {updating}"
        );
    }
    let settled = until_status(&router, VALID).await;
    assert_eq!(
        settled["statusReason"].as_str(),
        Some(HEALTHY),
        "case {VALID} after an update: expected the published detail back, got {settled}"
    );

    // And the detail does not outlive the environment: a deleted environment is reported by
    // nothing at all, detail included.
    batch(
        &router,
        "/v1/deletecomputeenvironment",
        json!({"computeEnvironment": ENVIRONMENT}),
    )
    .await;
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let detail = described(&router).await;
        if detail == Value::Null {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case a deleted environment: expected it to stop being reported inside \
             {SETTLES_WITHIN:?}, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
