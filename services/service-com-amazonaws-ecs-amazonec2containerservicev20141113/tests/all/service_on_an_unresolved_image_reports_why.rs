// SPDX-License-Identifier: CC0-1.0

//! The DIFFERENTIAL a client deploying two sibling services observes — one on an image reference
//! no registry resolves, one on a reference that is served — driven end to end over the shared
//! wire harness in [`crate::ecs_wire`] with Amazon ECR and IAM mounted beside this service on one
//! engine, so every repository, image and role is created through the OWNING service's own API.
//!
//! The rule under test:
//!
//! > What decides whether a service's scheduler can launch a task is what the registry holding
//! > its image reference RESOLVES that reference to, whichever registry that is: a reference
//! > resolving to nothing launches nothing — every launch of it is stopped with
//! > `Task$lastStatus` `STOPPED` and the container runtime's `CannotPullContainerError` for that
//! > reference, reported both as `Task$stoppedReason` ("the reason that the task was stopped")
//! > and as the `Container$reason` of the container whose image it was, listed by `ListTasks`
//! > under the STOPPED desired status and read back with `DescribeTasks`, while
//! > `Service$runningCount` ("the number of tasks in the cluster that are in the RUNNING state")
//! > stays `0` — and a reference the registry does serve reaches `runningCount >= 1` instead.
//! > The cluster, the placement, the execution role and the names decide none of it.
//!
//! The rows differ along what the rule generalises over: WHICH registry resolves the reference
//! and WHAT it answers, over both verdicts — a repository of this account's private Amazon ECR
//! registry on a tag nothing was ever pushed to and on the one tag it holds, the public gallery's
//! mirror of an upstream image on a release it publishes and on a tag it publishes none under,
//! and the bare name a container runtime resolves against the registry that mirror carries from.
//! Both verdicts are in one table because the rule is a differential: every row shares one
//! cluster, one `awsvpc` Fargate placement with a public address and one task-execution role
//! granted the whole pull, so a service that never runs and a sibling that does are told apart
//! by the registry's answer and by nothing else.
//!
//! The PRIVATE registry's own table — every form a reference into it can resolve to nothing, the
//! container the failure belongs to, and the leading class token — is
//! [`crate::ecr_image_pull`]'s, and the releases the gallery's mirror publishes are
//! [`crate::mirrored_image_release_branches`]'s; this suite is the one place the two meet at the
//! SERVICE level, which is what a client deploying onto an unpushed tag beside a positive control
//! keys its rollback on.
//!
//! Nothing here reaches into either state struct: every value asserted is read back through
//! `DescribeServices`, `ListTasks` and `DescribeTasks`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    count, create_cluster, ecr, emulator_with_ecr_and_iam, iam, list, ok, poll_until, string,
    ACCOUNT, AWSVPC_SUBNET,
};
use crate::task_lifecycle::container;

/// The cluster every service below runs in.
const CLUSTER: &str = "deployverdict";

/// The repository of this account's private registry that holds ONE tagged image.
const HELD_REPOSITORY: &str = "deployapp";

/// The tag that repository's one image carries.
const HELD_TAG: &str = "1";

/// A tag nothing was ever pushed under — the state every tag of a repository is in before a push
/// names it, which is what a deployment onto an image that was never published addresses.
const UNPUSHED_TAG: &str = "does-not-exist";

/// A release of the public gallery's mirror of an upstream web server image: a reference this
/// emulator's gallery resolves, in another registry altogether than the account's own
/// ([`crate::mirrored_image_release_branches`] is that mirror's own table of releases).
const GALLERY_RELEASE: &str = "public.ecr.aws/docker/library/nginx:1.30";

/// A tag of that same mirrored repository the gallery publishes NO release under: the gallery's
/// own form of a reference that resolves to nothing.
const GALLERY_UNPUBLISHED: &str = "public.ecr.aws/docker/library/nginx:does-not-exist";

/// A release of that same image written as the bare name a container runtime resolves against
/// the registry the mirror carries it from — the same image in a third registry spelling, so the
/// row proves the rule turns on what a registry ANSWERS rather than on the text of the
/// reference.
const MIRRORED_RELEASE: &str = "nginx:1.31";

/// A Docker image manifest V2 schema 2 referencing no blob: what these rows are about is what
/// the registry resolves, not which blobs an image is built from.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}]}"#
);

/// The error class a container runtime reports a failed image fetch under, which is the fixed
/// part of such a reason. Spelled out here rather than imported, so a wrong constant in the
/// implementation cannot make this suite pass.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// `Task$lastStatus`/`Container$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$lastStatus` of a task that is up.
const RUNNING: &str = "RUNNING";

/// The container every revision below runs its one image as.
const CONTAINER: &str = "app";

/// What the registry holding a row's reference answers for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolution {
    /// The registry serves an image for the reference, so the task runs.
    Served,
    /// The registry resolves the reference to nothing, so no task ever starts.
    Nothing,
}

/// One row: a service created straight onto one image reference.
struct Row {
    case: &'static str,
    /// The service's name, which is also its revision family.
    name: &'static str,
    /// The reference its one container runs.
    image: String,
    /// What the registry holding that reference answers for it.
    resolution: Resolution,
}

/// The `networkConfiguration` every row places into: the `awsvpc` interface a Fargate task gets,
/// given the public address a client deploying a public-facing service asks for
/// (`AwsVpcConfiguration$assignPublicIp`).
fn network_configuration() -> Value {
    json!({
        "awsvpcConfiguration": {
            "subnets": [AWSVPC_SUBNET],
            "securityGroups": ["sg-0123456789abcdef0"],
            "assignPublicIp": "ENABLED",
        }
    })
}

/// Create the task-execution role every row pulls as, trusted by Amazon ECS and granted both
/// calls an image pull makes, through IAM's own API — and answer its ARN.
///
/// Amazon ECS pulls as `TaskDefinition$executionRoleArn`, and a role refused the registry's
/// authorization token has reached no image at all, so the role below is granted the WHOLE pull:
/// what the rows differ in is what the registry RESOLVES, not what it authorizes.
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
/// can use this URI for container image push and pull operations", which is what a client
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
/// `execution_role`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    image: &str,
    execution_role: &str,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "executionRoleArn": execution_role,
            "containerDefinitions": [container(CONTAINER, image)],
        }),
        case,
    )
    .await;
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

/// The tasks of `name`'s service that `ListTasks` reports under the STOPPED desired status, read
/// back through `DescribeTasks` — reached exactly as a caller diagnosing the deployment reaches
/// them, and answered as a document so one poll can wait for the task to appear.
async fn stopped_tasks(router: &MultiServiceRouter, name: &str, case: &str) -> Value {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": name, "desiredStatus": STOPPED }),
        case,
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    if arns.is_empty() {
        return json!({ "tasks": [] });
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        case,
    )
    .await;
    json!({ "tasks": list(&described, "tasks", case) })
}

/// The first task of `document` that was stopped carrying a failed fetch, if any.
fn failed_launch(document: &Value) -> Option<Value> {
    document["tasks"]
        .as_array()?
        .iter()
        .find(|task| {
            task["lastStatus"] == json!(STOPPED)
                && task["stoppedReason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains(CANNOT_PULL))
        })
        .cloned()
}

/// Assert that `text` carries the error class a failed fetch is reported under and the reference
/// it could not resolve — the two things rollback automation keys on.
fn assert_names_the_failed_fetch(row: &Row, what: &str, text: &str) {
    let case = row.case;
    for expected in [CANNOT_PULL, row.image.as_str()] {
        assert!(
            text.contains(expected),
            "case {case:?}: expected the {what} to carry {expected:?}, got {text:?}"
        );
    }
}

#[tokio::test]
async fn the_registry_that_resolves_a_services_image_decides_whether_it_runs() {
    let router = emulator_with_ecr_and_iam();
    create_cluster(&router, CLUSTER, "cluster").await;

    // This account's own registry, written through Amazon ECR's API: one repository holding one
    // tagged image, and nothing under any other tag of it.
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
    let role = execution_role(&router, "deploypull").await;

    let rows = vec![
        Row {
            case: "this account's registry, on a tag nothing was pushed to",
            name: "unpushedtag",
            image: format!("{held}:{UNPUSHED_TAG}"),
            resolution: Resolution::Nothing,
        },
        Row {
            case: "this account's registry, on the one tag it holds",
            name: "pushedtag",
            image: format!("{held}:{HELD_TAG}"),
            resolution: Resolution::Served,
        },
        Row {
            case: "the public gallery, on a tag it publishes no release under",
            name: "unpublishedrelease",
            image: GALLERY_UNPUBLISHED.to_string(),
            resolution: Resolution::Nothing,
        },
        Row {
            case: "the public gallery, on a release it publishes",
            name: "publishedrelease",
            image: GALLERY_RELEASE.to_string(),
            resolution: Resolution::Served,
        },
        Row {
            case: "the bare name of that same release, resolved against the mirrored registry",
            name: "mirroredrelease",
            image: MIRRORED_RELEASE.to_string(),
            resolution: Resolution::Served,
        },
    ];

    // Every row's service is created first and polled afterwards: each converges on its own
    // clock, so the whole table costs one convergence rather than one per row.
    for row in &rows {
        register(&router, row.name, &row.image, &role, row.case).await;
        let created = ok(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": row.name,
                "taskDefinition": row.name,
                "desiredCount": 1,
                "launchType": "FARGATE",
                "networkConfiguration": network_configuration(),
            }),
            row.case,
        )
        .await;
        assert_eq!(
            count(&created["service"], "runningCount", row.case),
            0,
            "case {:?}: expected runningCount 0 at the instant of the create, got {created}",
            row.case
        );
    }

    for row in &rows {
        let case = row.case;
        match row.resolution {
            Resolution::Nothing => {
                // 1. The launch the registry refused, reached the way a caller diagnosing the
                //    deployment reaches it.
                let document = poll_until(
                    case,
                    "a stopped task recording the fetch that failed",
                    || stopped_tasks(&router, row.name, case),
                    |document| failed_launch(document).is_some(),
                )
                .await;
                let task = failed_launch(&document)
                    .unwrap_or_else(|| panic!("case {case:?}: expected a failed launch"));
                let stopped_reason = string(&task, "stoppedReason", case);
                assert_names_the_failed_fetch(row, "stoppedReason", &stopped_reason);
                assert!(
                    task["startedAt"].is_null(),
                    "case {case:?}: expected no startedAt on a task that never ran, got {task}"
                );

                // 2. And the same account on the container whose image it was.
                let reported = list(&task, "containers", case)
                    .into_iter()
                    .find(|reported| reported["name"] == json!(CONTAINER))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected the task's container, got {task}")
                    });
                let reason = reported["reason"].as_str().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the failed fetch on the container, got {reported}"
                    )
                });
                assert_names_the_failed_fetch(row, "container's reason", reason);
                assert_eq!(
                    reported["lastStatus"].as_str(),
                    Some(STOPPED),
                    "case {case:?}: expected the container of a stopped task to be stopped, got \
                     {reported}"
                );

                // 3. Where that leaves the service: nothing running.
                let service = describe(&router, row.name, case).await;
                assert_eq!(
                    count(&service, "runningCount", case),
                    0,
                    "case {case:?}: expected a service whose image cannot be fetched to run \
                     nothing, got {service}"
                );
            }
            Resolution::Served => {
                // The sibling that registry does serve: the same cluster, placement and role, and
                // it runs.
                let service = poll_until(
                    case,
                    "the service to reach a running task",
                    || describe(&router, row.name, case),
                    |service| service["runningCount"].as_i64().unwrap_or_default() >= 1,
                )
                .await;
                assert!(
                    count(&service, "runningCount", case) >= 1,
                    "case {case:?}: expected a service whose image is served to run at least one \
                     task, got {service}"
                );
                let stopped = stopped_tasks(&router, row.name, case).await;
                assert!(
                    failed_launch(&stopped).is_none(),
                    "case {case:?}: expected no failed fetch for an image the registry serves, \
                     got {stopped}"
                );
                // The task the count reports is a task of this service that is up, read back
                // through `DescribeTasks` rather than taken from the count alone.
                let listed = ok(
                    &router,
                    "ListTasks",
                    json!({ "cluster": CLUSTER, "serviceName": row.name }),
                    case,
                )
                .await;
                let described = ok(
                    &router,
                    "DescribeTasks",
                    json!({ "cluster": CLUSTER, "tasks": list(&listed, "taskArns", case) }),
                    case,
                )
                .await;
                assert!(
                    list(&described, "tasks", case)
                        .iter()
                        .any(|task| task["lastStatus"] == json!(RUNNING)),
                    "case {case:?}: expected one task of the service to be running, got \
                     {described}"
                );
            }
        }
    }
}
