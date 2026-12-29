// SPDX-License-Identifier: CC0-1.0

//! That a WAVE of Fargate tasks placed on different image references all come to rest, and
//! that the pull outcome of each is readable off the terminal record ONE `DescribeTasks` that
//! names them all answers — driven end to end over the shared wire harness in
//! [`crate::ecs_wire`], with Amazon ECR and IAM mounted beside this service on one engine so
//! every repository, image and role is created through the OWNING service's own API.
//!
//! # The rule under test
//!
//! > Every task a launch accepted reaches a terminal `Task$lastStatus` `STOPPED` whichever way
//! > the fetch of its containers' images went, and the outcome of that fetch is what the
//! > terminal record reports: a task whose containers Amazon ECS could not create at all stops
//! > with `Task$stopCode` `TaskFailedToStart`, with no `Task$startedAt` and no
//! > `Container$imageDigest` for a reference no registry resolved, while a task whose
//! > references all resolved runs — reporting the manifest digest the registry resolved for
//! > each container's own reference and a `startedAt` — and comes to rest on its containers'
//! > own exit. A read that names several tasks answers each of them from its own record, so a
//! > client polling one batch of tasks settles for every one of them.
//!
//! Which matters because this is how a broken image reference is diagnosed: the client places
//! the tasks it wants to compare, polls ONE `DescribeTasks` naming all of them until every one
//! is terminal, and reads the stop code and the per-container digest to tell "this tag was
//! never pushed" from "the container ran". A task that never leaves a coming-up status makes a
//! misconfigured reference indistinguishable from a slow launch, and a batch in which ONE task
//! never settles hangs the whole poll even where the others did.
//!
//! Sources: `smithy_query(query="shape",shape="Container")` for `imageDigest` ("the container
//! image manifest digest"); `smithy_query(query="operation",operation="DescribeTasks")` for
//! `Task$lastStatus`, `stopCode`, `stoppedReason` and `startedAt`;
//! `smithy_query(query="shape",shape="TaskStopCode")` for the stop codes
//! (`EssentialContainerExited`, `InfrastructureHealth`, `ServiceSchedulerInitiated`,
//! `SpotInterruption`, `TaskFailedToStart`, `TerminationNotice`, `UserInitiated`);
//! `smithy_query(query="shape",shape="AwsVpcConfiguration")` for `assignPublicIp`.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over — WHY the registry does or does not
//! serve the reference, which is what decides the outcome: a tag the push stored a manifest
//! under, a SECOND tag holding a second manifest (so two tasks of one wave report two
//! different digests), a tag nothing was ever pushed under, and a repository the registry does
//! not hold at all. The last step places the identical stored revision of the unpushed row a
//! second time, after a push stores that manifest under the tag the index did not hold, so the
//! reference that resolved nothing resolves.
//!
//! Every wait is a poll for the CONDITION the clock owes ([`crate::ecs_wire::poll_until`]),
//! never a sleep, and nothing here reaches into either state struct: every digest asserted is
//! the one Amazon ECR's own `PutImage` answered, and every task member is read back through
//! `DescribeTasks`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, container_of, ecr, emulator_with_ecr_and_iam, iam, list, ok, poll_until, string,
    ACCOUNT, AWSVPC_SUBNET, SIGNED_REGION,
};

/// The cluster every task below is placed in. It holds no container instance: a Fargate task
/// runs on capacity nobody registers.
const CLUSTER: &str = "fargatepullwave";

/// The repository of this account's registry the pushes below store their manifests in.
const REPOSITORY: &str = "fargatepullwave/service";

/// A repository path this account's registry holds NO repository under: the other reason a
/// reference into this registry resolves to nothing.
const ABSENT_REPOSITORY: &str = "fargatepullwave/never-created";

/// The tags the pushes store the two manifests under, and the tag nothing is pushed under
/// until the re-tag at the end.
const PUSHED_TAG: &str = "dev_build_service_main";
const OTHER_PUSHED_TAG: &str = "dev_build_service_other";
const UNPUSHED_TAG: &str = "dev_build_service_latest";

/// The execution role Amazon ECS makes every pull below as.
const EXECUTION_ROLE: &str = "fargatepullwaveexecution";

/// The one container name every revision below declares.
const CONTAINER: &str = "app";

/// `Task$lastStatus` of a task that has come to rest.
const STOPPED: &str = "STOPPED";

/// The `TaskStopCode` members for the two ways a task below comes to rest. Spelled out here
/// rather than imported, so a wrong constant in the implementation cannot make this pass.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// The error class a container runtime reports a failed image FETCH under, which is the fixed
/// leading part of such a `stoppedReason`.
const CANNOT_PULL_CLASS: &str = "CannotPullContainerError: ";

/// The argument vector every container below runs: a program that ends, so a container that
/// really was created runs to its end and its task stops for that exit.
const PROGRAM_THAT_ENDS: [&str; 3] = ["sh", "-c", "exit 0"];

/// Two Docker image manifests (V2, schema 2) differing in the annotation they carry, so the
/// registry stores them under two different content digests and a task reporting one image's
/// digest cannot pass by reporting the other's. Neither references a configuration blob:
/// what is under test is the RESOLUTION of a reference, not what the image declares.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}],"#,
    r#""annotations":{"org.opencontainers.image.title":"main"}}"#
);
const OTHER_MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}],"#,
    r#""annotations":{"org.opencontainers.image.title":"other"}}"#
);

/// An image reference naming `path` in this account's registry in the Region the requests are
/// signed for: `<account>.dkr.ecr.<region>.amazonaws.com/<path>` (Amazon ECR User Guide, the
/// registry URI a pull uses).
fn image(path: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{SIGNED_REGION}.amazonaws.com/{path}")
}

/// Create the execution role, trusted by Amazon ECS tasks and granted the two calls a pull of
/// a private image makes, through IAM's own API — and answer its ARN.
async fn execution_role(router: &MultiServiceRouter) -> String {
    let case = "the execution role";
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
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
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyName", "pull".to_string()),
            ("PolicyDocument", grant),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// Put `manifest` in [`REPOSITORY`] under `tag`, through Amazon ECR's own API, and answer the
/// digest that registry stored it under.
async fn push(router: &MultiServiceRouter, manifest: &str, tag: &str, case: &str) -> String {
    let pushed = ecr(
        router,
        "PutImage",
        json!({
            "repositoryName": REPOSITORY,
            "imageManifest": manifest,
            "imageTag": tag,
        }),
        case,
    )
    .await;
    string(&pushed["image"]["imageId"], "imageDigest", case)
}

/// Register one FARGATE `awsvpc` revision of `family` whose one container runs `reference`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    reference: &str,
    role: &str,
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
            "executionRoleArn": role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": reference,
                "memory": 128,
                "essential": true,
                "command": PROGRAM_THAT_ENDS,
            }],
        }),
        case,
    )
    .await;
}

/// `RunTask` one standalone Fargate task of `family` onto its own elastic network interface,
/// with the public address `AwsVpcConfiguration$assignPublicIp` `ENABLED` assigns, and answer
/// its ARN.
async fn run(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "count": 1,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [AWSVPC_SUBNET],
                    "securityGroups": ["sg-0123456789abcdef0"],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
        case,
    )
    .await;
    assert_no_failures(&body, case);
    let placed = list(&body, "tasks", case);
    assert_eq!(
        placed.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {body}"
    );
    string(&placed[0], "taskArn", case)
}

/// What ONE `DescribeTasks` naming every ARN in `task_arns` answers — the batch read a client
/// comparing several placements makes — with every ARN resolved to a task of its own.
async fn describe_all(router: &MultiServiceRouter, task_arns: &[String], case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": task_arns }),
        case,
    )
    .await;
    assert_no_failures(&body, case);
    assert_eq!(
        list(&body, "tasks", case).len(),
        task_arns.len(),
        "case {case:?}: expected every task named back, got {body}"
    );
    body
}

/// Assert that `body` reports no `failures` at all: a placement the launch accepted and a
/// read that resolved every ARN it was given both answer an empty failure list.
fn assert_no_failures(body: &Value, case: &str) {
    let failures = body
        .get("failures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        failures.is_empty(),
        "case {case:?}: expected no failures, got {body}"
    );
}

/// One task of such a batch, by ARN.
fn task_of(batch: &Value, task_arn: &str, case: &str) -> Value {
    list(batch, "tasks", case)
        .into_iter()
        .find(|task| task["taskArn"] == json!(task_arn))
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} in {batch}"))
}

/// Poll that ONE batch read until every task it names has reached its terminal `STOPPED`, and
/// answer the reading they came to rest in.
async fn settled(router: &MultiServiceRouter, task_arns: &[String], case: &str) -> Value {
    poll_until(
        case,
        "every task of the batch to reach its terminal STOPPED",
        || describe_all(router, task_arns, case),
        |body| {
            body["tasks"].as_array().is_some_and(|tasks| {
                tasks
                    .iter()
                    .all(|task| task["lastStatus"] == json!(STOPPED))
            })
        },
    )
    .await
}

/// How a row's task comes to rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settles {
    /// The reference resolved, so the container was created and ran the program it was given
    /// to its end.
    Ran,
    /// The reference resolved nothing, so no container was created: the task never started.
    FailedToStart,
}

/// One row: the revision placed, the reference its container runs, the digest the registry
/// resolves that reference to, and how the task settles.
struct Row {
    case: &'static str,
    family: &'static str,
    reference: String,
    digest: Option<String>,
    settles: Settles,
}

/// Assert everything the rule says of ONE settled task.
fn assert_settled(row: &Row, task: &Value) {
    let case = row.case;
    let expected_code = match row.settles {
        Settles::Ran => ESSENTIAL_CONTAINER_EXITED,
        Settles::FailedToStart => TASK_FAILED_TO_START,
    };
    assert_eq!(
        string(task, "stopCode", case),
        expected_code,
        "case {case:?}: expected the stop code {expected_code}, got {task}"
    );

    // "The Unix timestamp for the time when the task started (the task transitioned from the
    // PENDING state to the RUNNING state)" — a task whose container was never created has
    // none, and one that ran does.
    match row.settles {
        Settles::Ran => assert!(
            task.get("startedAt").is_some_and(|at| !at.is_null()),
            "case {case:?}: expected the start of a task that ran, got {task}"
        ),
        Settles::FailedToStart => assert_absent(task, "startedAt", case),
    }

    // The digest the container reports is the one the registry resolved for ITS OWN reference,
    // and nothing at all for a reference the registry resolved to no manifest.
    let container = container_of(task, CONTAINER, case);
    match &row.digest {
        Some(digest) => assert_eq!(
            container["imageDigest"].as_str(),
            Some(digest.as_str()),
            "case {case:?}: expected the container running {} to report the digest {digest} the \
             registry resolved, got {container}",
            row.reference
        ),
        None => assert_absent(&container, "imageDigest", case),
    }

    // And a task that failed to start reports the runtime's account of the fetch it could not
    // make, naming the reference it could not resolve, on the task and on the container whose
    // image that was.
    if row.settles == Settles::FailedToStart {
        let reason = string(task, "stoppedReason", case);
        assert!(
            reason.starts_with(CANNOT_PULL_CLASS) && reason.contains(&row.reference),
            "case {case:?}: expected a {CANNOT_PULL_CLASS} reason naming {}, got {reason:?} in \
             {task}",
            row.reference
        );
        assert_eq!(
            container["reason"].as_str(),
            Some(reason.as_str()),
            "case {case:?}: expected the failure on the container whose image it was, got \
             {container}"
        );
    }
}

/// RULE: every Fargate task a launch accepted settles at a terminal `STOPPED`, whichever way
/// the fetch of its image went, and one `DescribeTasks` naming the whole batch reports each
/// task's own outcome — `TaskFailedToStart` with no `startedAt` and no `imageDigest` for a
/// reference no registry resolved, the resolved manifest digest and a `startedAt` for one it
/// did.
#[tokio::test]
async fn a_wave_of_fargate_launches_settles_whichever_way_each_image_resolved() {
    let router = emulator_with_ecr_and_iam();
    let case = "the registry's records";
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        case,
    )
    .await;
    ecr(
        &router,
        "CreateRepository",
        json!({ "repositoryName": REPOSITORY }),
        case,
    )
    .await;
    let pushed = push(&router, MANIFEST, PUSHED_TAG, case).await;
    let other = push(&router, OTHER_MANIFEST, OTHER_PUSHED_TAG, case).await;
    assert_ne!(
        pushed, other,
        "case {case:?}: expected two manifests to be stored under two digests, got {pushed}"
    );
    let role = execution_role(&router).await;

    let rows = vec![
        Row {
            case: "a tag the push stored its manifest under",
            family: "fargatepullwavepushed",
            reference: image(&format!("{REPOSITORY}:{PUSHED_TAG}")),
            digest: Some(pushed.clone()),
            settles: Settles::Ran,
        },
        Row {
            case: "a second tag holding a second manifest",
            family: "fargatepullwaveother",
            reference: image(&format!("{REPOSITORY}:{OTHER_PUSHED_TAG}")),
            digest: Some(other.clone()),
            settles: Settles::Ran,
        },
        Row {
            case: "a tag nothing was ever pushed under",
            family: "fargatepullwaveunpushed",
            reference: image(&format!("{REPOSITORY}:{UNPUSHED_TAG}")),
            digest: None,
            settles: Settles::FailedToStart,
        },
        Row {
            case: "a repository this registry holds none of",
            family: "fargatepullwaveabsentrepository",
            reference: image(&format!("{ABSENT_REPOSITORY}:{PUSHED_TAG}")),
            digest: None,
            settles: Settles::FailedToStart,
        },
    ];

    // Every row's task is placed FIRST and the whole batch read afterwards, which is both the
    // client's own shape and what makes the rows wait out one another's clock-owed
    // transitions rather than each one's in turn.
    let mut placed: Vec<String> = Vec::new();
    for row in &rows {
        register(&router, row.family, &row.reference, &role, row.case).await;
        placed.push(run(&router, row.family, row.case).await);
    }
    let batch = settled(&router, &placed, "the batch of placements").await;
    for (row, task_arn) in rows.iter().zip(placed.iter()) {
        assert_settled(row, &task_of(&batch, task_arn, row.case));
    }

    // The reference is resolved at EACH launch: once the push stores that manifest under the
    // tag the index did not hold, the identical stored revision placed again resolves it — and
    // the task now runs.
    let retag = "the re-tag";
    let retagged = push(&router, MANIFEST, UNPUSHED_TAG, retag).await;
    assert_eq!(
        retagged, pushed,
        "case {retag:?}: expected the re-tag to store the same manifest under the same digest, \
         got {retagged}"
    );
    let rerun = Row {
        case: "the identical revision placed again once the tag holds that manifest",
        family: "fargatepullwaveunpushed",
        reference: image(&format!("{REPOSITORY}:{UNPUSHED_TAG}")),
        digest: Some(pushed.clone()),
        settles: Settles::Ran,
    };
    let task_arn = run(&router, rerun.family, rerun.case).await;
    let batch = settled(&router, std::slice::from_ref(&task_arn), rerun.case).await;
    assert_settled(&rerun, &task_of(&batch, &task_arn, rerun.case));
}
