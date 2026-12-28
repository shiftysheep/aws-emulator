// SPDX-License-Identifier: CC0-1.0

//! The ENVIRONMENT a container's program runs with, and what follows from it: the bytes a server
//! it starts serves for a document written from a variable the IMAGE carries.
//!
//! RULE under test: **a container starts with the environment its IMAGE declares — the
//! `config.Env` of the image's configuration, "entries are in the format of
//! `VARIABLENAME=VARIABLEVALUE`. These values act as defaults and are merged with any specified
//! when creating a container", which is what an `ENV` instruction of the document the image was
//! built from sets ("the environment variables set using `ENV` will persist ... in the resulting
//! image") — so a program of the container reads the value the build baked in, and a variable the
//! container's own definition states as well is the definition's value rather than the image's.
//! WHERE one such value ends is the document's own text: an `ENV` whose value comes from a build
//! argument sets the whole value, whitespace and all, rather than its first word.**
//!
//! Why it matters: baking a payload into an image at build time and reading it back in the
//! container is how a pipeline gets what it built into what it runs — the body a CI/CD chain's
//! image serves, a version string, a configuration path. A container that starts without those
//! variables serves an EMPTY document instead, so every reader downstream of it (a load
//! balancer's health check, a client of the address it published) is answered bytes no build
//! produced, and a client polling for the bytes it built waits for ever.
//!
//! Four crates have to agree for the rule to hold, which is why this suite lives here: CodeBuild
//! BUILDS the image (its `ENV` lines are the document's, resolved against the `--build-arg` the
//! command carried), Amazon ECR holds the configuration that carries them, Amazon ECS starts the
//! container with them, and Elastic Load Balancing v2 carries the request that reads what the
//! container's server then answers. Everything is driven through the real operations over ONE
//! shared engine, through the fixtures the suites that own this chain and this topology keep, so
//! nothing here is a second copy of the network, the registry or the build.
//!
//! The rows differ along what the rule generalises over: where a variable's value comes from (a
//! build argument the command carried, the document's own text), whether that value carries
//! whitespace or an `=` of its own, and whether the container's own definition states the same
//! name.
//!
//! Every clock-owed move — the build's settlement, the task's start, the server its program
//! starts — is POLLED for until it holds, never slept for, and the deadline is generous: what is
//! asserted is that the move HAPPENS, not how fast this host runs.

use std::time::Instant;

use serde_json::json;

// The chain's own fixtures ([`crate::cicd_chain_rollout_settles_on_its_built_image`], which owns
// them): the emulator carrying these services over one engine, the senders, the roles a build and
// a pull are made as, the buildspec that builds and pushes an image, and the service the revision
// is rolled out by.
use crate::cicd_chain_rollout_settles_on_its_built_image::{
    codebuild_ok, create_service, ecr_ok, emulator, role_allowing, rpc_ok, settled_build,
    BUILDSPEC, BUILD_ACTIONS, BUILD_LOG_GROUP, CODEBUILD_TRUST, DEADLINE, ECS_TASKS_TRUST, OK,
    POLL, PORT, PROJECT, PULL_ACTIONS, REPOSITORY, SUCCEEDED,
};
// And the topology's ([`crate::ecs_alb_serves_its_awsvpc_tasks_container`], which owns those): the
// network a task is placed in, the cluster it runs in and the front door a client reads through.
use crate::ecs_alb_serves_its_awsvpc_tasks_container::{
    ecs_ok, front_door, get, seed_network, CLUSTER, CONTAINER,
};

/// The directory the container's own program writes its document into and serves.
const DOCUMENT_ROOT: &str = "/srv/app";

/// The tag the one build of this suite pushes, and the family its revision is registered under.
const TAG: &str = "image-env";
const FAMILY: &str = "imageenv";

/// The service the revision is rolled out by.
const SERVICE: &str = "imageenvsvc";

/// The value the build's `--build-arg` carries, which the document's first `ENV` is written from:
/// several words, so the row that reads it fails unless the WHOLE value became one variable.
const ARGUMENT_BODY: &str = "ECS-IMAGE-ENV one two three";

/// What the container's own definition states for the name both it and the image declare.
const FROM_THE_REVISION: &str = "from-the-revision";

/// One row: the variable the container's program reads, where its value comes from, and the value
/// the program must therefore see.
struct Row {
    case: &'static str,
    /// The name the document's `ENV` and the program both spell.
    variable: &'static str,
    /// What the container's own definition states for it, for the row whose name it also sets.
    declared: Option<&'static str>,
    /// The value the container's program must read.
    expected: &'static str,
}

/// The rows, in the order the program writes them into the document it serves.
const ROWS: [Row; 4] = [
    Row {
        case: "a value the build argument carried, which carries whitespace",
        variable: "SERVED_BODY",
        declared: None,
        expected: ARGUMENT_BODY,
    },
    Row {
        case: "a variable the container's own definition states as well",
        variable: "OVERRIDDEN",
        declared: Some(FROM_THE_REVISION),
        expected: FROM_THE_REVISION,
    },
    Row {
        case: "a variable only the image declares",
        variable: "IMAGE_ONLY",
        declared: None,
        expected: "only-the-image",
    },
    Row {
        case: "a value carrying an = of its own",
        variable: "WITH_EQUALS",
        declared: None,
        expected: "left=right",
    },
];

/// The document the image is built from: the build argument becomes the first variable, and the
/// three beside it are the document's own text.
///
/// `FROM scratch` because what this suite reads is the configuration the build composed and not
/// anything a base image provides, and the container's program is the revision's own.
const DOCKERFILE: &str = "FROM scratch\nARG BODY\nENV SERVED_BODY=$BODY\nENV \
                          OVERRIDDEN=from-the-image\nENV IMAGE_ONLY=only-the-image\nENV \
                          WITH_EQUALS=left=right\nEXPOSE 80\n";

/// What separates one row's value from the next in the document the program writes, so one read
/// of the served body answers every row.
const SEPARATOR: char = '|';

/// The shell line the container runs: it writes what it read for every row into the directory it
/// serves, and then starts the interpreter's own static server over that directory.
fn container_command() -> String {
    let references: Vec<String> = ROWS
        .iter()
        .map(|row| format!("${{{}}}", row.variable))
        .collect();
    let line = references.join(&SEPARATOR.to_string());
    format!(
        "mkdir -p {DOCUMENT_ROOT} && printf '%s\\n' \"{line}\" > {DOCUMENT_ROOT}/index.html && \
         python3 -m http.server {PORT} --directory {DOCUMENT_ROOT}"
    )
}

/// Look again at the address the load balancer published until it answers a document holding one
/// field per row, and answer those fields.
///
/// The wait ends on the CONDITION — a body with every row's field in it — and the deadline is
/// here only so a container that never serves FAILS the suite instead of hanging it.
async fn served_fields(
    router: &::smithy_server_runtime::MultiServiceRouter,
    dns_name: &str,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = get(router, dns_name, "/").await;
        if answered.status == OK {
            let fields: Vec<String> = answered
                .body
                .trim()
                .split(SEPARATOR)
                .map(str::to_string)
                .collect();
            if fields.len() == ROWS.len() {
                return fields;
            }
        }
        assert!(
            Instant::now() < deadline,
            "expected the published address to answer {OK} with one field per variable, it last \
             answered {} with {:?}",
            answered.status,
            answered.body
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: a container starts with the environment its image declares, so its program reads the
/// values the build baked in — each whole, whatever whitespace or `=` they carry — and reads the
/// container definition's own value for a name that definition states as well.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_containers_program_reads_the_environment_its_image_declares() {
    let router = emulator();
    let setup = "the chain's own resources";
    let network = seed_network(&router).await;
    ecs_ok(&router, "CreateCluster", json!({ "clusterName": CLUSTER })).await;

    let created = ecr_ok(
        &router,
        setup,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    let repository_uri = created["repository"]["repositoryUri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: the create reports a repositoryUri, got {created}"))
        .to_string();
    let registry = repository_uri
        .split('/')
        .next()
        .unwrap_or(&repository_uri)
        .to_string();

    let build_role = role_allowing(&router, "image-env-build", CODEBUILD_TRUST, &BUILD_ACTIONS).await;
    let execution_role =
        role_allowing(&router, "image-env-task", ECS_TASKS_TRUST, &PULL_ACTIONS).await;
    rpc_ok(
        &router,
        setup,
        "logs",
        "Logs_20140328",
        "CreateLogGroup",
        &json!({ "logGroupName": BUILD_LOG_GROUP }),
    )
    .await;
    codebuild_ok(
        &router,
        setup,
        "CreateProject",
        &json!({
            "name": PROJECT,
            "serviceRole": build_role,
            "source": { "type": "NO_SOURCE", "buildspec": BUILDSPEC },
            "artifacts": { "type": "NO_ARTIFACTS" },
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/amazonlinux2-x86_64-standard:5.0",
                "computeType": "BUILD_GENERAL1_SMALL",
                "privilegedMode": true,
            },
            "logsConfig": { "cloudWatchLogs": {
                "status": "ENABLED",
                "groupName": BUILD_LOG_GROUP,
            }},
        }),
    )
    .await;
    let (group, dns_name) =
        front_door(&router, &network, setup, "image-env", "image-env-lb", PORT).await;

    // The build: its own commands write the document above into its working tree, build the image
    // with the body as a build argument and push it.
    let started = codebuild_ok(
        &router,
        setup,
        "StartBuild",
        &json!({
            "projectName": PROJECT,
            "environmentVariablesOverride": [
                { "name": "REGISTRY", "value": registry, "type": "PLAINTEXT" },
                { "name": "REPO_URI", "value": repository_uri, "type": "PLAINTEXT" },
                { "name": "IMAGE_TAG", "value": TAG, "type": "PLAINTEXT" },
                { "name": "BODY", "value": ARGUMENT_BODY, "type": "PLAINTEXT" },
                {
                    "name": "DOCKERFILE_B64",
                    "value": aws_smithy_types::base64::encode(DOCKERFILE),
                    "type": "PLAINTEXT",
                },
            ],
        }),
    )
    .await;
    let build_id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: the start reports a build id, got {started}"))
        .to_string();
    let build = settled_build(&router, setup, &build_id).await;
    assert_eq!(
        build["buildStatus"].as_str(),
        Some(SUCCEEDED),
        "case {setup:?}: every command of the build exited zero, so the build {SUCCEEDED}, got \
         {build}"
    );

    // The image the push stored, addressed by the digest the registry resolved the tag to: the
    // revision below pins THAT image, so what its container starts with is the configuration this
    // build composed.
    let described = ecr_ok(
        &router,
        setup,
        "DescribeImages",
        &json!({
            "repositoryName": REPOSITORY,
            "imageIds": [{ "imageTag": TAG }],
        }),
    )
    .await;
    let digest = described["imageDetails"][0]["imageDigest"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: the registry resolves the pushed tag, got {described}"))
        .to_string();

    let declared: Vec<serde_json::Value> = ROWS
        .iter()
        .filter_map(|row| {
            row.declared
                .map(|value| json!({ "name": row.variable, "value": value }))
        })
        .collect();
    let registered = ecs_ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": format!("{repository_uri}@{digest}"),
                "essential": true,
                "memory": 128,
                "portMappings": [{ "containerPort": PORT, "protocol": "tcp" }],
                "command": ["/bin/sh", "-c", container_command()],
                "environment": declared,
            }],
        }),
    )
    .await;
    let revision = registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: the registration answers an ARN, got {registered}"))
        .to_string();
    create_service(&router, &network, SERVICE, &revision, &group).await;

    // THE CONDITION: what the container's program read, as the bytes a client is served.
    let fields = served_fields(&router, &dns_name).await;
    for (row, found) in ROWS.iter().zip(fields.iter()) {
        assert_eq!(
            found, row.expected,
            "case {:?}: expected the program to read {:?} for {}, got {found:?} (the whole \
             document was {fields:?})",
            row.case, row.expected, row.variable
        );
    }
}
