// SPDX-License-Identifier: CC0-1.0

//! What a client watching a service it created STRAIGHT ONTO an image reference Amazon ECR
//! resolves to nothing observes — driven end to end over the shared wire harness in
//! [`crate::ecs_wire`] with Amazon ECR and IAM mounted beside this service on one engine, so the
//! repository, the (never pushed) tag and the task execution role are created through the OWNING
//! service's own API.
//!
//! The rule under test:
//!
//! > A container's image is fetched before the container starts, so a rollout onto a revision the
//! > registry resolves to nothing cannot place a task that runs: every launch it makes is stopped
//! > with `Task$stopCode` `TaskFailedToStart` carrying the container runtime's
//! > `CannotPullContainerError` for that reference. Such a rollout never reaches a steady state,
//! > which is what `Deployment$rolloutState` keys on: "If the service fails to reach a steady
//! > state and circuit breaker is turned on, the deployment transitions to a `FAILED` state" —
//! > once `Deployment$failedTasks` ("the number of consecutively failed tasks in the deployment")
//! > has reached the threshold the breaker computes, whether those launches are the service's
//! > FIRST or a later rollout's. `DeploymentCircuitBreaker$rollback` decides where that leaves
//! > the service: "if rollback is on, when a service deployment fails, the service is rolled back
//! > to the last deployment that completed successfully" — which a service whose FIRST rollout
//! > failed has none of, so nothing is put back and the rollout ends `ROLLBACK_FAILED`, while one
//! > that asked for no rollback ends `STOPPED` where it stands. Either way the verdict is
//! > terminal and readable, on the service's `deployments` and `events` and on the rollout's own
//! > record.
//!
//! The rows differ along what the rule generalises over: the FORM of the threshold the breaker
//! computes (the documented default, which clamps up to three consecutively failed launches, and
//! a count used directly, which fails the rollout on the first), hence HOW MANY launches the
//! rollout loses before the verdict, and whether `rollback` is on — which for a first rollout is
//! the difference between a rollback that finds nothing to put back and a rollout left where it
//! stands. Every row's service is created on the unpullable reference: there is no earlier
//! revision of it anywhere, which is what this suite adds to [`crate::deployment_circuit_breaker`]
//! (whose services all roll BACK onto a revision that completed) and to
//! [`crate::ecr_unresolved_image_fails_the_rollout`] (whose rows are the FORMS such a reference
//! takes, each over a service with a completed deployment behind it). Where a rollback that finds
//! nothing to put back leaves a rollout is also asserted by [`crate::service_deployment_stops`]
//! (for the rollback a CALLER asks for) and by the terminal-status table in
//! [`crate::essential_container_exit`] (for a first rollout whose task exits as soon as it
//! starts); the rows below are the only ones that reach it from a reference the registry resolves
//! to nothing, which is the path a client deploying an image that was never pushed takes.
//!
//! Nothing here reaches into either state struct: every value asserted is read back through
//! `DescribeServices`, `DescribeServiceDeployments`, `ListTasks` and `DescribeTasks`.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, count, create_cluster, describe_service_deployment, ecr,
    emulator_with_ecr_and_iam, iam, list, ok, poll_until_within, string, ACCOUNT,
};
use crate::task_lifecycle::container;

/// The cluster every service below runs in.
const CLUSTER: &str = "firstrollout";

/// The repository of this account's registry the revisions below name — created, and never
/// pushed to, which is the state a repository is in between its create and its first push.
const REPOSITORY: &str = "firstrolloutapp";

/// The tag nothing is ever pushed under: the reference every row's one container runs.
const UNPUSHED_TAG: &str = "does-not-exist";

/// The error class a container runtime reports a failed image fetch under, which is the fixed
/// part of such a `stoppedReason`. Spelled out here rather than imported, so a wrong constant in
/// the implementation cannot make this suite pass.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of
/// (`smithy_query(query="shape", shape="TaskStopCode")`).
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Deployment$rolloutState` of a rollout the circuit breaker failed.
const FAILED: &str = "FAILED";

/// The `rolloutStateReason` such a rollout carries — the wording Amazon ECS words a
/// circuit-breaker failure in.
const FAILURE_REASON: &str = "ECS deployment circuit breaker: tasks failed to start.";

/// The `ServiceDeploymentStatus` a rollout the breaker failed with nothing to put back ends in.
const ROLLBACK_FAILED: &str = "ROLLBACK_FAILED";

/// The `ServiceDeploymentStatus` a rollout the breaker failed with no rollback configured ends
/// in, and the `statusReason` it carries.
const DEPLOYMENT_STOPPED: &str = "STOPPED";

/// That reason: fixed text, naming no value of the request's.
const STOPPED_REASON: &str =
    "Service deployment stopped because the circuit breaker threshold was exceeded.";

/// What a rollback that found no earlier revision of the service reports, as the part of the
/// sentence that carries no ARN.
const NO_PREVIOUS_REVISION: &str = "no previous service revision";

/// `ServiceDeploymentCircuitBreaker$status` of a breaker that fired.
const TRIGGERED: &str = "TRIGGERED";

/// How long a poll keeps looking before it gives up.
///
/// The slowest row loses three launches one after another — each the whole start of an `awsvpc`
/// task, whose interface is attached a documented step at a time before the fetch is attempted —
/// and the rollback the verdict asks for falls due a span after the failure. Every poll stops the
/// instant its own condition holds, so this deadline only turns a failure into a failure rather
/// than a hang; wide margin for a loaded test machine.
const POLL_BUDGET: Duration = Duration::from_secs(90);

/// A Docker image manifest V2 schema 2 referencing no blob: what these rows are about is the
/// deployment the pull decides, not which blobs an image is built from.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}]}"#
);

/// Where the breaker leaves a FIRST rollout it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ends {
    /// `rollback` was on, and the service has no deployment that completed to put back.
    RollbackFailed,
    /// `rollback` was off, so the rollout ends where it stands.
    Stopped,
}

/// One row: a service created straight onto the unpullable reference, the breaker it is created
/// with, the threshold that breaker computes and where it leaves the rollout.
struct Row {
    case: &'static str,
    /// The service's name, which is also its revision family.
    name: &'static str,
    /// The `deploymentCircuitBreaker` the create configures.
    breaker: Value,
    /// The failure threshold that breaker computes for a desired count of one, as
    /// `ThresholdConfiguration$type` documents it: the percentage types multiply `value` by the
    /// desired count, `BOUNDED_PERCENT` clamping to "a minimum of 3 and a maximum of 200", and
    /// `COUNT` "uses `value` directly as the threshold".
    threshold: i64,
    ends: Ends,
}

/// The rows, each its own service in the one cluster.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the documented default threshold, rollback on",
            name: "defaultthreshold",
            // "By default, the threshold configuration uses a type of BOUNDED_PERCENT with a
            // value of 50", whose product with a desired count of one clamps up to 3: the
            // rollout has to lose three launches, one replacement after another.
            breaker: json!({ "enable": true, "rollback": true }),
            threshold: 3,
            ends: Ends::RollbackFailed,
        },
        Row {
            case: "a count threshold of one, rollback on",
            name: "countrollback",
            breaker: json!({
                "enable": true,
                "rollback": true,
                "thresholdConfiguration": { "type": "COUNT", "value": 1 },
            }),
            threshold: 1,
            ends: Ends::RollbackFailed,
        },
        Row {
            case: "a count threshold of one, no rollback",
            name: "countnorollback",
            breaker: json!({
                "enable": true,
                "rollback": false,
                "thresholdConfiguration": { "type": "COUNT", "value": 1 },
            }),
            threshold: 1,
            ends: Ends::Stopped,
        },
    ]
}

/// Create the IAM role every row pulls as, trusted by Amazon ECS and granted the whole pull,
/// through IAM's own API — and answer its ARN.
///
/// Amazon ECS pulls as the task's execution role (`TaskDefinition$executionRoleArn`), so what the
/// rows are decided by is what the registry RESOLVES rather than what it authorizes.
async fn execution_role(router: &MultiServiceRouter, name: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }]
    })
    .to_string();
    let grant = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["ecr:GetAuthorizationToken", "ecr:BatchGetImage"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        name,
    )
    .await;
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", grant),
        ],
        name,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// Register one `awsvpc`, Fargate-compatible revision of `family` running `image` as
/// `execution_role`, and answer its ARN.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    image: &str,
    execution_role: &str,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "executionRoleArn": execution_role,
            "containerDefinitions": [container("app", image)],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// Read one service back through `DescribeServices`.
async fn describe(router: &MultiServiceRouter, name: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service {name} back, got {body}"))
}

/// The service's current (`PRIMARY`) deployment, which is the first of the deployments it
/// reports.
fn primary(service: &Value, case: &str) -> Value {
    list(service, "deployments", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a deployment, got {service}"))
}

/// The tasks of `name`'s service that `ListTasks` reports under the stopped desired status, read
/// back through `DescribeTasks` — reached exactly as a caller diagnosing the service reaches
/// them.
async fn stopped_tasks(router: &MultiServiceRouter, name: &str, case: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": name, "desiredStatus": STOPPED }),
        case,
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        case,
    )
    .await;
    list(&described, "tasks", case)
}

#[tokio::test]
async fn a_service_created_on_an_unpullable_image_reaches_a_terminal_rollout_verdict() {
    let router = emulator_with_ecr_and_iam();
    create_cluster(&router, CLUSTER, "cluster").await;

    // The registry's own records: one repository, created through Amazon ECR's API and left
    // without the tag the revisions below name. A second repository holding one tagged image is
    // NOT created: these rows are about a service that never had a revision that ran.
    let created = ecr(
        &router,
        "CreateRepository",
        json!({ "repositoryName": REPOSITORY }),
        "the registry's records",
    )
    .await;
    let uri = string(&created["repository"], "repositoryUri", "the registry's records");
    // The repository is real and holds an image under ANOTHER tag, so what the rows turn on is
    // the tag the reference names rather than the repository being absent.
    ecr(
        &router,
        "PutImage",
        json!({
            "repositoryName": REPOSITORY,
            "imageManifest": MANIFEST,
            "imageTag": "1",
        }),
        "the registry's records",
    )
    .await;
    let unpullable = format!("{uri}:{UNPUSHED_TAG}");
    let role = execution_role(&router, "firstrolloutpull").await;

    let rows = rows();

    // Every service is created STRAIGHT onto the reference the registry resolves to nothing. The
    // whole table is created first and polled afterwards: each service converges on its own
    // clock, so the suite costs one convergence rather than one per row.
    let mut rollouts = Vec::new();
    for row in &rows {
        let revision = register(&router, row.name, &unpullable, &role, row.case).await;
        let body = ok(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": row.name,
                "taskDefinition": revision,
                "desiredCount": 1,
                "launchType": "FARGATE",
                "deploymentController": { "type": "ECS" },
                "deploymentConfiguration": { "deploymentCircuitBreaker": row.breaker },
                "networkConfiguration": awsvpc_network_configuration(),
            }),
            row.case,
        )
        .await;
        let service = &body["service"];
        rollouts.push((
            string(service, "currentServiceDeployment", row.case),
            string(&primary(service, row.case), "id", row.case),
            revision,
        ));
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (rollout, deployment_id, revision) = rollouts[index].clone();

        // 1. The verdict a client polling `DescribeServices` is waiting for: the rollout leaves
        //    `IN_PROGRESS` for the terminal state the breaker takes it to.
        let service = poll_until_within(
            case,
            "the rollout to reach a terminal state",
            POLL_BUDGET,
            || describe(&router, row.name, case),
            |service| string(&primary(service, case), "rolloutState", case) == FAILED,
        )
        .await;
        let deployment = primary(&service, case);
        assert_eq!(
            string(&deployment, "rolloutStateReason", case),
            FAILURE_REASON,
            "case {case:?}: expected the breaker's own account of the failure, got {deployment}"
        );
        assert!(
            count(&deployment, "failedTasks", case) >= row.threshold,
            "case {case:?}: expected at least the threshold {} of consecutively failed tasks, got \
             {deployment}",
            row.threshold
        );
        assert_eq!(
            count(&service, "runningCount", case),
            0,
            "case {case:?}: expected no task of an unpullable revision to be running, got {service}"
        );
        // Nothing was put back: a service whose first rollout failed has no earlier revision, so
        // it is still reported on the one that failed.
        assert_eq!(
            string(&service, "taskDefinition", case),
            revision,
            "case {case:?}: expected the service to be left on the revision it was created on, \
             got {service}"
        );

        // 2. The scheduler's own account of it, on `Service$events` — "the event stream for your
        //    service" — naming the service and the deployment it failed.
        let announced = format!(
            "(service {}) (deployment {deployment_id}) deployment failed: tasks failed to start.",
            row.name
        );
        let events: Vec<String> = list(&service, "events", case)
            .into_iter()
            .map(|event| string(&event, "message", case))
            .collect();
        assert!(
            events.contains(&announced),
            "case {case:?}: expected the event stream to carry {announced:?}, got {events:?}"
        );

        // 3. The launches the rollout lost, as the records a caller diagnosing it reads: a task
        //    that never started, saying which reference could not be fetched.
        let stopped = stopped_tasks(&router, row.name, case).await;
        let failed: Vec<&Value> = stopped
            .iter()
            .filter(|task| task["stopCode"].as_str() == Some(TASK_FAILED_TO_START))
            .collect();
        assert!(
            i64::try_from(failed.len()).unwrap_or(i64::MAX) >= row.threshold,
            "case {case:?}: expected at least {} launches stopped as tasks that failed to start, \
             got {stopped:?}",
            row.threshold
        );
        for task in failed {
            let reason = string(task, "stoppedReason", case);
            for expected in [CANNOT_PULL, unpullable.as_str()] {
                assert!(
                    reason.contains(expected),
                    "case {case:?}: expected the stoppedReason to carry {expected:?}, got \
                     {reason:?}"
                );
            }
            assert!(
                task["startedAt"].is_null(),
                "case {case:?}: expected no startedAt on a task that never ran, got {task}"
            );
            assert_eq!(
                string(task, "taskDefinitionArn", case),
                revision,
                "case {case:?}: expected the failed launch to belong to the revision rolled out, \
                 got {task}"
            );
        }

        // 4. And the rollout as a resource of its own: it stops moving in the status its
        //    `rollback` decides, with the reason that end carries.
        let wanted = match row.ends {
            Ends::RollbackFailed => ROLLBACK_FAILED,
            Ends::Stopped => DEPLOYMENT_STOPPED,
        };
        let record = poll_until_within(
            case,
            &format!("the rollout's own record to end {wanted:?}"),
            POLL_BUDGET,
            || describe_service_deployment(&router, &rollout, case),
            |record| record["status"] == json!(wanted),
        )
        .await;
        let status_reason = string(&record, "statusReason", case);
        match row.ends {
            Ends::RollbackFailed => assert!(
                status_reason.contains(NO_PREVIOUS_REVISION),
                "case {case:?}: expected the rollback to report that there was nothing to put \
                 back, got {status_reason:?}"
            ),
            Ends::Stopped => assert_eq!(
                status_reason, STOPPED_REASON,
                "case {case:?}: expected the breaker's account of a rollout it ended where it \
                 stood, got {status_reason:?}"
            ),
        }
        assert!(
            record["rollback"].is_null(),
            "case {case:?}: expected no rollback on a rollout that put nothing back, got {record}"
        );
        assert_eq!(
            string(&record["deploymentCircuitBreaker"], "status", case),
            TRIGGERED,
            "case {case:?}: expected the breaker to report that it fired, got {record}"
        );
        assert!(
            count(&record["deploymentCircuitBreaker"], "failureCount", case) >= row.threshold,
            "case {case:?}: expected the refused launches to be counted as failures, got {record}"
        );
    }
}
