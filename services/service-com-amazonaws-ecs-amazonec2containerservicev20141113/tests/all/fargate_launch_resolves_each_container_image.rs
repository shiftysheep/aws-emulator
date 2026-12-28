// SPDX-License-Identifier: CC0-1.0

//! What a FARGATE launch RESOLVES each of its containers' image references to, and the
//! terminal record the task settles with either way — driven end to end over the shared wire
//! harness in [`crate::ecs_wire`], with Amazon ECR and IAM mounted beside this service on one
//! engine so every repository, image and role is created through the OWNING service's own API.
//!
//! # The rule under test
//!
//! > Amazon ECS resolves the image reference of EACH container of a launched task against the
//! > registry that reference names, in the order the revision declares its containers, and
//! > stops at the first reference the registry resolves to nothing — so a container reports as
//! > `Container$imageDigest` only the manifest digest the registry resolved for ITS OWN
//! > reference, and reports none when its own reference resolved nothing or was never asked
//! > for; a task whose containers were therefore never created reaches `Task$lastStatus`
//! > `STOPPED` with `Task$stopCode` `TaskFailedToStart`, no `Task$startedAt` and the fetch
//! > failure reported on the container whose image it was, while one whose references all
//! > resolved runs and stops on its own containers' exit. The references are resolved at EACH
//! > launch, so the identical stored revision placed again once the registry's index carries a
//! > reference resolves it.
//!
//! Which matters because this is how a broken image reference is diagnosed: the client places
//! the task, polls for a terminal status and reads the stop code, the per-container reason and
//! the digest to tell "this tag was never pushed" from "the container ran and failed". A
//! placement that never settles makes a misconfigured reference indistinguishable from a
//! healthy one, and a digest reported for a manifest nothing resolved — or one container's
//! digest reported on another — hides the difference the other way round.
//!
//! Sources: `smithy_query(query="shape",shape="Container")` for `imageDigest` ("the container
//! image manifest digest") and `reason`; `smithy_query(query="operation",operation="RunTask")`
//! for `Task$lastStatus`, `stopCode`, `stoppedReason` and `startedAt`;
//! `smithy_query(query="shape",shape="TaskStopCode")` for the stop codes
//! (`EssentialContainerExited`, `InfrastructureHealth`, `ServiceSchedulerInitiated`,
//! `SpotInterruption`, `TaskFailedToStart`, `TerminationNotice`, `UserInitiated`);
//! `smithy_query(query="shape",shape="AwsVpcConfiguration")` for `assignPublicIp`.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: how many containers the revision
//! declares, WHICH of them names a reference the registry resolves, the ORDER the resolvable
//! and the unresolvable one are declared in (which is what decides whether the resolvable one
//! is reached at all), and the FORM the reference takes — a tag the push stored a manifest
//! under, a second tag holding a second manifest (so two containers of one task report two
//! different digests), a tag nothing was ever pushed under, and a well-formed digest the
//! repository holds no manifest under. The last step places the identical revision a second
//! time, after a push re-tags that same manifest with the reference it did not hold.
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
const CLUSTER: &str = "fargateresolve";

/// The repository of this account's registry every reference below names.
const REPOSITORY: &str = "fargateresolve/service";

/// The tags the pushes below store the two manifests under, and the tag nothing is pushed
/// under until the re-tag at the end.
const HELD_TAG: &str = "build_main";
const OTHER_TAG: &str = "build_other";
const UNHELD_TAG: &str = "build_latest";

/// A well-formed `sha256:<64 hexadecimal digits>` the repository holds no manifest under: the
/// other FORM a reference addresses an image by, and one no push below makes resolvable.
const ABSENT_DIGEST: &str =
    "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// The execution role Amazon ECS makes every pull below as.
const EXECUTION_ROLE: &str = "fargateresolveexecution";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// The `TaskStopCode` members for the two ways a task below comes to rest: one whose
/// containers Amazon ECS could not launch at all, and one whose essential container exited.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// The error class a container runtime reports a failed image fetch under, as the LEADING
/// token of the reason it earns.
const CANNOT_PULL_CLASS: &str = "CannotPullContainerError: ";

/// The argument vector every container below runs: a program that ends, so a container that
/// really was created runs to its end and the task stops for that exit.
const PROGRAM_THAT_ENDS: [&str; 3] = ["sh", "-c", "exit 0"];

/// Two Docker image manifests (V2, schema 2) differing in the annotation they carry, so the
/// registry stores them under two different content digests and a container reading one
/// container's digest cannot pass by reporting the other's. Neither references a blob: what
/// is under test is the RESOLUTION of a reference, not the blobs an image is built from.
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

/// An image reference naming this account's registry in the Region the requests are signed
/// for: `<account>.dkr.ecr.<region>.amazonaws.com/<repository><identifier>` (Amazon ECR User
/// Guide, the registry URI a pull uses), where `identifier` is `:<tag>` or `@<digest>`.
fn image(identifier: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{SIGNED_REGION}.amazonaws.com/{REPOSITORY}{identifier}")
}

/// Create the execution role, trusted by Amazon ECS tasks and granted the two calls a pull
/// makes, through IAM's own API — and answer its ARN.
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

/// The `networkConfiguration` every launch below carries: an `awsvpc` task gets its own
/// elastic network interface, and `AwsVpcConfiguration$assignPublicIp` `ENABLED` is the
/// placement a public address is assigned to.
fn placement() -> Value {
    json!({
        "awsvpcConfiguration": {
            "subnets": [AWSVPC_SUBNET],
            "securityGroups": ["sg-0123456789abcdef0"],
            "assignPublicIp": "ENABLED",
        }
    })
}

/// Register one FARGATE `awsvpc` revision of `family` whose containers are `containers`, in
/// that order, each running [`PROGRAM_THAT_ENDS`] as `role`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    containers: &[(&str, String, Option<String>)],
    role: &str,
    case: &str,
) {
    let definitions: Vec<Value> = containers
        .iter()
        .map(|(name, reference, _)| {
            json!({
                "name": name,
                "image": reference,
                "memory": 128,
                "essential": true,
                "command": PROGRAM_THAT_ENDS,
            })
        })
        .collect();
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
            "containerDefinitions": definitions,
        }),
        case,
    )
    .await;
}

/// `RunTask` one standalone Fargate task of `family`, and answer its ARN.
async fn run(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "count": 1,
            "launchType": "FARGATE",
            "networkConfiguration": placement(),
        }),
        case,
    )
    .await;
    let placed = list(&body, "tasks", case);
    assert_eq!(
        placed.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {body}"
    );
    string(&placed[0], "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task back, got {body}"))
}

/// Poll one task until the clock has taken it to its terminal `STOPPED`, and answer the
/// record it came to rest with.
async fn settled(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    poll_until(
        case,
        "the task to reach its terminal STOPPED",
        || describe(router, task_arn, case),
        |task| task["lastStatus"] == json!(STOPPED),
    )
    .await
}

/// How a row's task comes to rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settles {
    /// Every reference resolved, so the containers were created and the task ran to the end
    /// of the program they were given.
    Ran,
    /// One reference resolved nothing, so no container was created: the task never started,
    /// and the fetch failure is reported on the container named here, whose image it was.
    FailedToStart(&'static str),
}

/// One row: the revision's containers, in declaration order, each with the reference it runs
/// and the digest the registry resolves that reference to — and how the task settles.
struct Row {
    case: &'static str,
    family: &'static str,
    containers: Vec<(&'static str, String, Option<String>)>,
    settles: Settles,
}

/// Assert everything the rule says of ONE settled task.
fn assert_settled(row: &Row, task: &Value) {
    let case = row.case;
    let expected_code = match row.settles {
        Settles::Ran => ESSENTIAL_CONTAINER_EXITED,
        Settles::FailedToStart(_) => TASK_FAILED_TO_START,
    };
    assert_eq!(
        string(task, "stopCode", case),
        expected_code,
        "case {case:?}: expected the stop code {expected_code}, got {task}"
    );

    // A task whose containers were never created never ran, so it reports no start at all;
    // one that ran does.
    match row.settles {
        Settles::Ran => assert!(
            task.get("startedAt").is_some_and(|at| !at.is_null()),
            "case {case:?}: expected the start of a task that ran, got {task}"
        ),
        Settles::FailedToStart(_) => assert_absent(task, "startedAt", case),
    }

    // The digest each container reports is the one the registry resolved for ITS OWN
    // reference, and nothing for a reference that resolved nothing or was never asked for.
    for (name, reference, expected) in &row.containers {
        let container = container_of(task, name, case);
        match expected {
            Some(digest) => assert_eq!(
                container["imageDigest"].as_str(),
                Some(digest.as_str()),
                "case {case:?}: expected the container {name} running {reference} to report \
                 the digest {digest} the registry resolved, got {container}"
            ),
            None => assert_absent(&container, "imageDigest", case),
        }
    }

    // And the failure is the runtime's account of the fetch it could not make, naming the
    // reference it could not resolve, reported on the container whose image that was.
    if let Settles::FailedToStart(failing) = row.settles {
        let unresolved = row
            .containers
            .iter()
            .find(|(name, _, _)| *name == failing)
            .map(|(_, reference, _)| reference.clone())
            .unwrap_or_else(|| panic!("case {case:?}: the row names its failing container"));
        let reason = string(task, "stoppedReason", case);
        assert!(
            reason.starts_with(CANNOT_PULL_CLASS) && reason.contains(&unresolved),
            "case {case:?}: expected a {CANNOT_PULL_CLASS} reason naming {unresolved}, got \
             {reason:?} in {task}"
        );
        let container = container_of(task, failing, case);
        assert_eq!(
            container["reason"].as_str(),
            Some(reason.as_str()),
            "case {case:?}: expected the failure on the container whose image it was, got \
             {container}"
        );
        for (name, _, _) in row.containers.iter().filter(|(name, _, _)| *name != failing) {
            assert_absent(&container_of(task, name, case), "reason", case);
        }
    }
}

#[tokio::test]
async fn each_container_reports_the_digest_the_registry_resolved_its_own_image_to() {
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
    let held = push(&router, MANIFEST, HELD_TAG, case).await;
    let other = push(&router, OTHER_MANIFEST, OTHER_TAG, case).await;
    assert_ne!(
        held, other,
        "case {case:?}: expected two manifests to be stored under two digests, got {held}"
    );
    let role = execution_role(&router).await;

    let by_held_tag = image(&format!(":{HELD_TAG}"));
    let by_other_tag = image(&format!(":{OTHER_TAG}"));
    let by_unheld_tag = image(&format!(":{UNHELD_TAG}"));
    let by_absent_digest = image(&format!("@{ABSENT_DIGEST}"));
    let rows = vec![
        Row {
            case: "one container on the tag the push stored its manifest under",
            family: "fargateresolveheld",
            containers: vec![("app", by_held_tag.clone(), Some(held.clone()))],
            settles: Settles::Ran,
        },
        Row {
            case: "one container on a tag nothing was pushed under",
            family: "fargateresolveunheld",
            containers: vec![("app", by_unheld_tag.clone(), None)],
            settles: Settles::FailedToStart("app"),
        },
        Row {
            case: "one container on a digest the repository holds nothing under",
            family: "fargateresolveabsentdigest",
            containers: vec![("app", by_absent_digest.clone(), None)],
            settles: Settles::FailedToStart("app"),
        },
        Row {
            case: "two containers on two tags holding two manifests",
            family: "fargateresolvetwoheld",
            containers: vec![
                ("first", by_held_tag.clone(), Some(held.clone())),
                ("second", by_other_tag.clone(), Some(other.clone())),
            ],
            settles: Settles::Ran,
        },
        Row {
            case: "two containers, the resolvable one declared first",
            family: "fargateresolveheldthenunheld",
            containers: vec![
                ("first", by_held_tag.clone(), Some(held.clone())),
                ("second", by_unheld_tag.clone(), None),
            ],
            settles: Settles::FailedToStart("second"),
        },
        Row {
            // The reference after the one that resolved nothing is never asked for — the
            // task's containers are not started — so neither container reports a digest.
            case: "two containers, the unresolvable one declared first",
            family: "fargateresolveunheldthenheld",
            containers: vec![
                ("first", by_unheld_tag.clone(), None),
                ("second", by_other_tag.clone(), None),
            ],
            settles: Settles::FailedToStart("first"),
        },
    ];

    // Every row's task is placed FIRST and read afterwards, so the rows wait out one
    // another's clock-owed transitions rather than each one's in turn.
    let mut placed: Vec<String> = Vec::new();
    for row in &rows {
        register(&router, row.family, &row.containers, &role, row.case).await;
        placed.push(run(&router, row.family, row.case).await);
    }
    for (row, task_arn) in rows.iter().zip(placed.iter()) {
        let task = settled(&router, task_arn, row.case).await;
        assert_settled(row, &task);
    }

    // The references are resolved at EACH launch: once the push re-tags that same manifest
    // with the reference the index did not hold, the identical stored revision placed again
    // resolves it — and the task now runs.
    let retagged = push(&router, MANIFEST, UNHELD_TAG, "the re-tag").await;
    assert_eq!(
        retagged, held,
        "case {case:?}: expected the re-tag to store the same manifest under the same digest, \
         got {retagged}"
    );
    let rerun = Row {
        case: "the identical revision placed again once the tag holds that manifest",
        family: "fargateresolveunheld",
        containers: vec![("app", by_unheld_tag.clone(), Some(held.clone()))],
        settles: Settles::Ran,
    };
    let task_arn = run(&router, rerun.family, rerun.case).await;
    let task = settled(&router, &task_arn, rerun.case).await;
    assert_settled(&rerun, &task);
}
