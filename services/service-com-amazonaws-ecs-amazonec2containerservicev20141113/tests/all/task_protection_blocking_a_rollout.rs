// SPDX-License-Identifier: CC0-1.0

//! What `UpdateTaskProtection` answers about a PROTECTED task that is holding a rollout up,
//! driven end to end over the shared wire harness in [`crate::ecs_wire`] — so every value
//! asserted is read back through `UpdateTaskProtection` and `DescribeTasks`.
//!
//! # The rule under test
//!
//! > `UpdateTaskProtection` answers `protectedTasks` beside `failures: Failures` ("any failures
//! > associated with the call"), and a task it may not protect is reported there rather than
//! > confirmed: a task of no service at all ("invoking this operation for a standalone task
//! > will result in an `TASK_NOT_VALID` failure") and a task the rollout of its service is
//! > already REPLACING — such a task is on its way out of the service, and the protection on it
//! > is what keeps the deployment from completing, so the call names the task a client has to
//! > act on, under the reason that condition carries (`DEPLOYMENT_BLOCKED`).
//!
//! # What the rows span
//!
//! The call is made at each position the rule distinguishes: a task of the service's CURRENT
//! deployment (protected), the same task once a new deployment has superseded it (reported), the
//! call that takes that protection OFF and so releases the rollout (served), and a standalone
//! task (reported) — one table over what makes a task protectable.

use serde_json::{json, Value};

use crate::ecs_wire::{cluster_with_capacity, list, ok, poll_until, service, string};

/// The cluster the service below runs in.
const CLUSTER: &str = "protectionrollout";

/// The service whose rollout the protected task holds up.
const SERVICE: &str = "rollout";

/// The family both revisions of that service belong to.
const FAMILY: &str = "protectionrollout";

/// `Failure$reason` of a task this operation may not protect: one of no service at all, and
/// one whose protection is holding a deployment of its service up.
const TASK_NOT_VALID: &str = "TASK_NOT_VALID";
const DEPLOYMENT_BLOCKED: &str = "DEPLOYMENT_BLOCKED";

/// Register one revision of [`FAMILY`] whose container runs `image`, and answer its ARN — two
/// revisions of one family is what a rollout rolls FROM and TO.
async fn register(
    router: &smithy_server_runtime::MultiServiceRouter,
    image: &str,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [{ "name": "app", "image": image, "memory": 128 }],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// Turn protection on for `task` and answer `(protected task arns, failures)`.
async fn protect(
    router: &smithy_server_runtime::MultiServiceRouter,
    task: &str,
    case: &str,
) -> (Vec<String>, Vec<Value>) {
    let body = ok(
        router,
        "UpdateTaskProtection",
        json!({
            "cluster": CLUSTER,
            "tasks": [task],
            "protectionEnabled": true,
        }),
        case,
    )
    .await;
    (
        list(&body, "protectedTasks", case)
            .iter()
            .map(|protected| string(protected, "taskArn", case))
            .collect(),
        list(&body, "failures", case),
    )
}

#[tokio::test]
async fn a_protected_task_blocking_a_rollout_is_named_in_the_failures() {
    let router = service();
    let case = "a service whose protected task is being replaced";
    cluster_with_capacity(&router, CLUSTER, case).await;
    register(&router, "public.ecr.aws/nginx/nginx:latest", case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": format!("{FAMILY}:1"),
            "desiredCount": 1,
            "launchType": "EC2",
        }),
        case,
    )
    .await;

    // The task the scheduler placed for the service's first deployment.
    let listed = poll_until(
        case,
        "the service's task",
        || {
            ok(
                &router,
                "ListTasks",
                json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
                case,
            )
        },
        |body| !list(body, "taskArns", case).is_empty(),
    )
    .await;
    let task = list(&listed, "taskArns", case)
        .first()
        .and_then(|arn| arn.as_str())
        .unwrap_or_else(|| panic!("case {case:?}: expected the service's task, got {listed}"))
        .to_string();

    // A task of the deployment the service is CONVERGING on is protected: nothing is replacing
    // it, so the protection is confirmed.
    let (protected, failures) = protect(&router, &task, case).await;
    assert_eq!(
        (protected.as_slice(), failures.as_slice()),
        ([task.clone()].as_slice(), [].as_slice()),
        "case {case:?}: expected the task to be protected"
    );

    // A new deployment SUPERSEDES it: the scheduler wants that task gone and the protection on
    // it is what keeps the rollout from completing.
    register(&router, "public.ecr.aws/nginx/nginx:1.27", case).await;
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "taskDefinition": format!("{FAMILY}:2"),
        }),
        case,
    )
    .await;
    let (protected, failures) = protect(&router, &task, case).await;
    assert!(
        protected.is_empty(),
        "case {case:?}: expected no protection to be confirmed, got {protected:?}"
    );
    assert_eq!(
        failures
            .iter()
            .map(|failure| (
                string(failure, "arn", case),
                string(failure, "reason", case)
            ))
            .collect::<Vec<(String, String)>>(),
        vec![(task.clone(), DEPLOYMENT_BLOCKED.to_string())],
        "case {case:?}: expected the blocking task to be named, got {failures:?}"
    );

    // And the task the protection holds in place is still there: the report is what tells a
    // client WHICH task is parking the rollout.
    let described = ok(
        &router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task.clone()] }),
        case,
    )
    .await;
    assert_eq!(
        list(&described, "tasks", case).len(),
        1,
        "case {case:?}: expected the protected task to still be held, got {described}"
    );

    // Taking the protection OFF is what RELEASES the rollout, so that call is served: it is
    // exactly the call a client makes about the task the report named.
    let released = ok(
        &router,
        "UpdateTaskProtection",
        json!({
            "cluster": CLUSTER,
            "tasks": [task.clone()],
            "protectionEnabled": false,
        }),
        case,
    )
    .await;
    assert_eq!(
        list(&released, "failures", case),
        Vec::<Value>::new(),
        "case {case:?}: expected the protection to be released, got {released}"
    );
    assert_eq!(
        list(&released, "protectedTasks", case)
            .iter()
            .map(|protected| (
                string(protected, "taskArn", case),
                protected["protectionEnabled"].as_bool()
            ))
            .collect::<Vec<(String, Option<bool>)>>(),
        vec![(task.clone(), Some(false))],
        "case {case:?}: expected the task to report no protection, got {released}"
    );

    // A STANDALONE task is reported the same way, for the reason the operation documents: it
    // belongs to no service.
    let standalone = ok(
        &router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": format!("{FAMILY}:1"),
            "count": 1,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    let placed = list(&standalone, "tasks", case);
    let task = placed.first().unwrap_or_else(|| {
        panic!("case {case:?}: expected the standalone task to be placed, got {standalone}")
    });
    let arn = string(task, "taskArn", case);
    let (protected, failures) = protect(&router, &arn, case).await;
    assert!(
        protected.is_empty()
            && failures
                .iter()
                .map(|failure| string(failure, "reason", case))
                .eq([TASK_NOT_VALID.to_string()]),
        "case {case:?}: expected a standalone task to be reported, got {protected:?} and \
         {failures:?}"
    );
}
