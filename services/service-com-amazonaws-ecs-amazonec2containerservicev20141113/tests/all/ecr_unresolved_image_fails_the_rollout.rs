// SPDX-License-Identifier: CC0-1.0

//! What a client watching a DEPLOYMENT observes when the revision it is rolling out names an
//! image Amazon ECR resolves to nothing — the whole path from the pull the registry refuses to
//! the rollout's terminal state and the revision the service is left on, driven end to end over
//! the shared wire harness with Amazon ECR and IAM mounted beside this service on one engine, so
//! every repository, image and role is created through the OWNING service's own API.
//!
//! The rule under test:
//!
//! > A container's image is fetched before the container starts, so a rollout onto a revision
//! > whose image reference the registry that holds it resolves to NOTHING cannot launch a task
//! > at all: every launch of it is stopped with `Task$stopCode` `TaskFailedToStart` — "the stop
//! > code indicating why a task was stopped" — and a `Task$stoppedReason` carrying the container
//! > runtime's `CannotPullContainerError` for that reference, with no `Task$startedAt`. Such a
//! > rollout therefore never reaches a steady state, which is what `Deployment$rolloutState`
//! > keys on: "When a service deployment is started, it begins in an `IN_PROGRESS` state. ... If
//! > the service fails to reach a steady state and circuit breaker is turned on, the deployment
//! > transitions to a `FAILED` state." The scheduler records that verdict on `Service$events`,
//! > "the event stream for your service", naming the deployment it failed; and
//! > `DeploymentCircuitBreaker$rollback` decides where it leaves the service — "if rollback is
//! > on, when a service deployment fails, the service is rolled back to the last deployment that
//! > completed successfully", which the rollout itself reports as `ROLLBACK_SUCCESSFUL` with the
//! > restored revision named on its `rollback`.
//!
//! The rows differ along what the rule generalises over: the FORM the reference the registry
//! resolves to nothing takes — a tag never pushed into a repository the registry holds, a
//! repository created and left empty, a repository that registry does not hold at all, and a
//! manifest digest no image of the repository was stored under. Every row's first rollout runs
//! the ONE reference the registry does serve, so each service has "the last deployment that
//! completed successfully" for its rollback to put back.
//!
//! What the breaker COUNTS and the thresholds it computes are
//! [`crate::deployment_circuit_breaker`]'s table, and the stop a failed fetch earns is
//! [`crate::ecr_image_pull`]'s; this suite is about the two meeting — a registry that resolves
//! nothing taking a DEPLOYMENT to its terminal state and back to the revision that ran.
//!
//! Nothing here reaches into either state struct: every value asserted is read back through
//! `DescribeServices`, `ListTasks`, `DescribeTasks` and `DescribeServiceDeployments`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, count, create_cluster, ecr, emulator_with_ecr_and_iam, iam, list,
    ok, string, ACCOUNT,
};
use crate::task_lifecycle::container;

/// The cluster every service below runs in.
const CLUSTER: &str = "unresolvedimage";

/// The repository of this account's registry that holds ONE tagged image: the reference every
/// row's FIRST rollout runs, and so the only one of these references a pull is served for.
const HELD_REPOSITORY: &str = "rolloutapp";

/// The tag that repository's one image carries.
const HELD_TAG: &str = "1";

/// A repository created and then left EMPTY — nothing is ever pushed to it, which is the state
/// a repository is in between its create and its first push.
const EMPTY_REPOSITORY: &str = "rolloutstaging";

/// A repository name the registry is never asked to create.
const ABSENT_REPOSITORY: &str = "rolloutnosuchrepository";

/// A manifest digest no image of this registry was stored under: a well-formed `sha256` digest,
/// so what the registry answers about the reference is that it resolves to nothing rather than
/// that it cannot be read at all.
const UNHELD_DIGEST: &str =
    "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// A Docker image manifest V2 schema 2 referencing no blob: what these rows are about is the
/// deployment the pull decides, not which blobs an image is built from.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}]}"#
);

/// The error class a container runtime reports a failed image fetch under, which is the fixed
/// part of such a `stoppedReason`. Spelled out here rather than imported, so a wrong constant in
/// the implementation cannot make this suite pass.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of
/// (`smithy_query(query="shape", shape="TaskStopCode")`).
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// `Task$lastStatus`/`Container$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Deployment$rolloutState` of a rollout that reached the steady state it was rolling out.
const COMPLETED: &str = "COMPLETED";

/// The `ServiceDeploymentStatus` a rollout the breaker rolled back ends in.
const ROLLBACK_SUCCESSFUL: &str = "ROLLBACK_SUCCESSFUL";

/// The `statusReason` such a rollout reports, and the `Rollback$reason` its rollback carries
/// ("the reason the rollback happened. For example, the circuit breaker initiated the rollback
/// operation").
const ROLLED_BACK_REASON: &str =
    "Service deployment rolled back because the circuit breaker threshold was exceeded.";

/// `ServiceDeploymentCircuitBreaker$status` of a breaker that fired.
const TRIGGERED: &str = "TRIGGERED";

/// How often a poll looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How long a poll keeps trying before it gives up.
///
/// Every row's service walks three rollouts' worth of clock-owed steps — the first rollout's
/// `awsvpc` task start, the failing launch that follows it (whose interface is attached and then
/// released again) and the rollback's own task start — and a poll stops the instant its own
/// condition holds, so this deadline only turns a failure into a failure rather than a hang.
/// With wide margin for a loaded test machine.
const POLL_BUDGET: Duration = Duration::from_secs(90);

/// One row: a service whose second rollout runs an image reference the registry resolves to
/// nothing, in one of the forms such a reference takes.
struct Row {
    case: &'static str,
    /// The service's name, which is also its revision family.
    name: &'static str,
    /// The reference the row's SECOND rollout runs, which no pull resolves.
    unresolved: String,
}

/// Create the IAM role `name`, trusted by Amazon ECS and granted both calls an image pull makes,
/// through IAM's own API — and answer the role's ARN.
///
/// Amazon ECS pulls as the task's execution role (`TaskDefinition$executionRoleArn`), so the
/// role every row below pulls as is granted the whole pull: what the rows differ in is what the
/// registry RESOLVES, not what it authorizes.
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

/// Create `name` in this account's registry through Amazon ECR's own API, and answer the
/// `Repository$repositoryUri` that registry published for it — "the URI for the repository. You
/// can use this URI for container image push and pull operations", which is the value a client
/// composes the image reference in its container definition from.
async fn repository(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ecr(
        router,
        "CreateRepository",
        json!({ "repositoryName": name }),
        case,
    )
    .await;
    string(&created["repository"], "repositoryUri", case)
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

/// Read one service deployment back through `DescribeServiceDeployments`.
async fn describe_deployment(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServiceDeployments",
        json!({ "serviceDeploymentArns": [arn] }),
        case,
    )
    .await;
    list(&body, "serviceDeployments", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the rollout {arn} back, got {body}"))
}

/// The tasks of `name`'s service that `ListTasks` reports under the stopped desired status, read
/// back through `DescribeTasks` — reached exactly as a caller diagnosing the service reaches
/// them, and read as the STORED records rather than as the answer of the call that placed them.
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

/// Poll one service until `settled` holds of it, and answer the service it settled as.
async fn poll_service(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
    what: &str,
    settled: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let service = describe(router, name, case).await;
        if settled(&service) {
            return service;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}, got {service}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert everything the stop a failed fetch earns carries, on one task of `row`.
fn assert_failed_fetch(row: &Row, task: &Value) {
    let case = row.case;
    let reason = string(task, "stoppedReason", case);
    for expected in [CANNOT_PULL, row.unresolved.as_str()] {
        assert!(
            reason.contains(expected),
            "case {case:?}: expected the stoppedReason to carry {expected:?}, got {reason:?}"
        );
    }
    assert!(
        task["startedAt"].is_null(),
        "case {case:?}: expected no startedAt on a task that never ran, got {task}"
    );
    let container = list(task, "containers", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task's container, got {task}"));
    let carried = container["reason"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected the failed fetch on the container, got {container}")
    });
    for expected in [CANNOT_PULL, row.unresolved.as_str()] {
        assert!(
            carried.contains(expected),
            "case {case:?}: expected the container's reason to carry {expected:?}, got \
             {carried:?}"
        );
    }
    assert_eq!(
        container["lastStatus"].as_str(),
        Some(STOPPED),
        "case {case:?}: expected the container of a stopped task to be stopped, got {container}"
    );
}

#[tokio::test]
async fn a_rollout_onto_an_image_the_registry_resolves_to_nothing_fails_and_rolls_back() {
    let router = emulator_with_ecr_and_iam();
    create_cluster(&router, CLUSTER, "cluster").await;

    // The registry's own records, written through Amazon ECR's API: one repository holding one
    // tagged image, and one created and left empty.
    let records = "the registry's records";
    let held = repository(&router, HELD_REPOSITORY, records).await;
    ecr(
        &router,
        "PutImage",
        json!({
            "repositoryName": HELD_REPOSITORY,
            "imageManifest": MANIFEST,
            "imageTag": HELD_TAG,
        }),
        records,
    )
    .await;
    let empty = repository(&router, EMPTY_REPOSITORY, records).await;
    // The repository nothing creates is named in the SAME registry as the two above, so the rows
    // differ in what that registry holds rather than in which registry they address.
    let absent = held.replace(HELD_REPOSITORY, ABSENT_REPOSITORY);
    let role = execution_role(&router, "rolloutpull").await;

    // The one reference this registry serves, which every row's FIRST rollout runs.
    let served = format!("{held}:{HELD_TAG}");

    let rows = vec![
        Row {
            case: "a tag the repository never held",
            name: "missingtagrollout",
            unresolved: format!("{held}:never-pushed"),
        },
        Row {
            case: "a repository created and left empty",
            name: "emptyreporollout",
            unresolved: format!("{empty}:{HELD_TAG}"),
        },
        Row {
            case: "a repository this registry does not hold",
            name: "absentreporollout",
            unresolved: format!("{absent}:{HELD_TAG}"),
        },
        Row {
            case: "a digest the repository cannot resolve",
            name: "missingdigestrollout",
            unresolved: format!("{held}@{UNHELD_DIGEST}"),
        },
    ];

    // Every service is created on the reference the registry SERVES, so each has a deployment
    // that completes — "the last deployment that completed successfully", the one its rollback
    // puts back. The whole table is created first and polled afterwards: each service converges
    // on its own clock, so the suite costs one convergence rather than one per row.
    let mut first_revisions = Vec::new();
    for row in &rows {
        let first = register(&router, row.name, &served, &role, row.case).await;
        ok(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": row.name,
                "taskDefinition": first,
                "desiredCount": 1,
                "launchType": "FARGATE",
                "deploymentController": { "type": "ECS" },
                "deploymentConfiguration": {
                    "deploymentCircuitBreaker": {
                        "enable": true,
                        "rollback": true,
                        // "COUNT ... uses value directly as the threshold": one launch the
                        // registry refuses is all it takes to fail this rollout.
                        "thresholdConfiguration": { "type": "COUNT", "value": 1 },
                    }
                },
                "networkConfiguration": awsvpc_network_configuration(),
            }),
            row.case,
        )
        .await;
        first_revisions.push(first);
    }

    // The steady state those first rollouts reach, and the service revision each completed on —
    // `ServiceCurrentRevisionSummary$arn`, "the ARN of the current service revision", which is
    // what a rollback names when it puts that revision back.
    let mut completed_revisions = Vec::new();
    for row in &rows {
        let service = poll_service(
            &router,
            row.name,
            row.case,
            "the first rollout to complete with its task running",
            |service| {
                string(&primary(service, "steady"), "rolloutState", "steady") == COMPLETED
                    && count(service, "runningCount", "steady") == 1
            },
        )
        .await;
        let revision = list(&service, "currentServiceRevisions", row.case)
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a current service revision, got {service}",
                    row.case
                )
            });
        completed_revisions.push(string(&revision, "arn", row.case));
    }

    // The rollout that cannot be launched: the revision whose image the registry resolves to
    // nothing.
    let mut failing = Vec::new();
    for row in &rows {
        let second = register(&router, row.name, &row.unresolved, &role, row.case).await;
        let body = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": row.name,
                "taskDefinition": second,
            }),
            row.case,
        )
        .await;
        let service = &body["service"];
        let deployment = primary(service, row.case);
        assert_eq!(
            string(&deployment, "taskDefinition", row.case),
            second,
            "case {:?}: expected the update to roll the service onto the revision it asked for, \
             got {service}",
            row.case
        );
        failing.push((
            string(service, "currentServiceDeployment", row.case),
            string(&deployment, "id", row.case),
            second,
        ));
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (rollout, deployment_id, second) = failing[index].clone();

        // 1. The launch the registry refused: a task stopped as one that never started, saying
        //    which reference could not be fetched.
        let deadline = Instant::now() + POLL_BUDGET;
        let failed = loop {
            let found = stopped_tasks(&router, row.name, case)
                .await
                .into_iter()
                .find(|task| {
                    task["lastStatus"].as_str() == Some(STOPPED)
                        && task["stopCode"].as_str() == Some(TASK_FAILED_TO_START)
                });
            if let Some(task) = found {
                break task;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected a task stopped as one that failed to start, got {:?}",
                stopped_tasks(&router, row.name, case).await
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_failed_fetch(row, &failed);
        assert_eq!(
            string(&failed, "taskDefinitionArn", case),
            second,
            "case {case:?}: expected the failed launch to belong to the revision that was rolled \
             out, got {failed}"
        );

        // 2. Where that leaves the service: rolled back to the revision that completed, running
        //    the one task it wants, with no task of the rejected revision left running.
        let restored = first_revisions[index].clone();
        let service = poll_service(
            &router,
            row.name,
            case,
            "the service to be rolled back to the revision that completed, running the task \
             count it wants",
            |service| {
                string(service, "taskDefinition", "rolled back") == restored
                    && string(&primary(service, "rolled back"), "rolloutState", "rolled back")
                        == COMPLETED
                    && count(service, "runningCount", "rolled back") == 1
            },
        )
        .await;
        let deployment = primary(&service, case);
        assert_eq!(
            string(&deployment, "taskDefinition", case),
            first_revisions[index],
            "case {case:?}: expected the PRIMARY deployment to run the revision that completed, \
             got {deployment}"
        );

        // 3. The scheduler's own account of the verdict, on the service's event stream: the
        //    entry names the service and the deployment it failed.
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

        // 4. And the rollout itself, as a resource of its own: it ended rolled back, onto the
        //    revision that had completed.
        let record = describe_deployment(&router, &rollout, case).await;
        assert_eq!(
            string(&record, "status", case),
            ROLLBACK_SUCCESSFUL,
            "case {case:?}: expected the failed rollout to end rolled back, got {record}"
        );
        assert_eq!(
            string(&record, "statusReason", case),
            ROLLED_BACK_REASON,
            "case {case:?}: expected the status reason to report the rollback the breaker made, \
             got {record}"
        );
        assert_eq!(
            string(&record["rollback"], "reason", case),
            ROLLED_BACK_REASON,
            "case {case:?}: expected the rollback to name the circuit breaker, got {record}"
        );
        assert_eq!(
            string(&record["rollback"], "serviceRevisionArn", case),
            completed_revisions[index],
            "case {case:?}: expected the rollback to deploy the revision that completed, got \
             {record}"
        );
        assert_eq!(
            string(&record["deploymentCircuitBreaker"], "status", case),
            TRIGGERED,
            "case {case:?}: expected the breaker to report that it fired, got {record}"
        );
        assert!(
            count(&record["deploymentCircuitBreaker"], "failureCount", case) >= 1,
            "case {case:?}: expected the refused launch to be counted as a failure, got {record}"
        );
    }
}
