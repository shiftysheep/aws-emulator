// SPDX-License-Identifier: CC0-1.0

//! The ONE attribute a registered revision requires for being run on a CONTAINER INSTANCE at
//! all, as against the ones its own fields earn it — driven end to end over the shared wire
//! harness in [`crate::ecs_wire`] and read back through BOTH projections of the stored
//! revision (`RegisterTaskDefinition` and `DescribeTaskDefinition`), so a list rendered off
//! the request rather than off the record shows up as a difference between them.
//!
//! The rule under test:
//!
//! > `TaskDefinition$requiresAttributes` is "the container instance attributes required by
//! > your task ... used when determining task placement for tasks hosted on Amazon EC2
//! > instances", and "isn't supported for tasks run on Fargate". So every revision a container
//! > instance can run requires the Docker remote-API version that instance's agent makes the
//! > container-create call for a task's containers at — once, whatever the revision declares
//! > and whichever network mode its task runs in, reported after the capabilities its
//! > containers' own features need and before the ones the revision as a whole needs — while a
//! > revision the registration pinned to capacity Amazon Web Services operates itself, which
//! > registers no container instance to a cluster, requires only what its features need.
//!
//! Whether an instance can run the revision is read off `requiresCompatibilities`, "the task
//! launch type that Amazon ECS validates the task definition against": the rows span pinning
//! nothing, pinning each launch type that places on instances
//! (`smithy_query(query="shape", shape="com.amazonaws.ecs#Compatibility")` -> `EC2`,
//! `FARGATE`, `EXTERNAL`, `MANAGED_INSTANCES`), pinning Fargate alone, and pinning Fargate
//! BESIDE the caller's own capacity — crossed with the network mode the task runs in and with
//! the features its containers declare, so the POSITION the attribute is reported at is read
//! too.
//!
//! The capability names are spelled out here rather than imported, so a wrong name in the
//! implementation cannot make a test pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service};

/// An image Amazon ECR Public serves to anyone, so no row needs a pull capability.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them (Amazon ECS Developer Guide, the attributes a registered agent reports).
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_29: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.29";
const CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";
const PRIVILEGED_CONTAINER: &str = "com.amazonaws.ecs.capability.privileged-container";
const TASK_ENI: &str = "ecs.capability.task-eni";

/// A task size Fargate publishes, from `RegisterTaskDefinition$memory`'s documented cpu/memory
/// pairs, for the rows a Fargate compatibility is validated against.
const TASK_CPU: &str = "512";
/// See [`TASK_CPU`].
const TASK_MEMORY: &str = "1024";

/// One container: a name, the image and the hard memory limit every row carries, plus what the
/// row declares.
fn container(name: &str, declared: Value) -> Value {
    let mut definition = json!({ "name": name, "image": IMAGE, "memory": 128 });
    crate::ecs_wire::with_members(&mut definition, declared);
    definition
}

/// The `name` of every attribute a projection's `requiresAttributes` carries, in the order it
/// reports them, and the empty list where the member is ABSENT.
fn required_attributes(definition: &Value, case: &str) -> Vec<String> {
    list(definition, "requiresAttributes", case)
        .iter()
        .map(|attribute| {
            attribute["name"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a named attribute, got {attribute}")
                })
                .to_string()
        })
        .collect()
}

/// Register `request` under `family` and read the revision back, answering both projections of
/// the same stored revision.
async fn register_and_read(
    router: &MultiServiceRouter,
    family: &str,
    mut request: Value,
    case: &str,
) -> Vec<(&'static str, Value)> {
    request["family"] = json!(family);
    let registered = ok(router, "RegisterTaskDefinition", request, case).await;
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    vec![
        (
            "RegisterTaskDefinition",
            registered["taskDefinition"].clone(),
        ),
        ("DescribeTaskDefinition", described["taskDefinition"].clone()),
    ]
}

/// One row: what the registration declares beyond its family, and the WHOLE list of attributes
/// the revision it stores requires, in order.
struct Row {
    case: &'static str,
    /// The registration body, without `family`.
    request: fn() -> Value,
    expected: &'static [&'static str],
}

/// A registration that pins no launch type, in the documented default network mode ("If no
/// network mode is specified, the default is `bridge`"): the minimal revision an instance runs.
fn pinned_to_nothing() -> Value {
    json!({ "containerDefinitions": [container("app", json!({}))] })
}

/// The same, with the default mode spelled out and one container declaring a feature of its
/// own, so the create version's POSITION behind the container's capabilities is read.
fn bridge_with_a_feature() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container("app", json!({ "privileged": true }))],
    })
}

/// A revision pinned to the caller's own capacity, on the instance's own network stack, with a
/// probed container — the one feature whose API version is derived LAST.
fn pinned_to_ec2() -> Value {
    json!({
        "networkMode": "host",
        "requiresCompatibilities": ["EC2"],
        "containerDefinitions": [container(
            "app",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        )],
    })
}

/// One pinned to the on-premises instances the external launch type places on.
fn pinned_to_external() -> Value {
    json!({
        "networkMode": "bridge",
        "requiresCompatibilities": ["EXTERNAL"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// One pinned to the capacity Amazon ECS provisions and operates for a cluster, whose tasks run
/// on instances registered to it.
fn pinned_to_managed_instances() -> Value {
    json!({
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["MANAGED_INSTANCES"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// One pinned to the capacity Amazon Web Services operates itself, which registers no container
/// instance to the cluster.
fn pinned_to_fargate() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// The same pinned to that capacity AND to the caller's own, which an instance can still run.
fn pinned_to_fargate_and_ec2() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE", "EC2"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// A Fargate-pinned revision whose container declares a feature of its own, so the features and
/// the create version are read apart from each other.
fn pinned_to_fargate_with_a_feature() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({ "privileged": true }))],
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "no launch type pinned, in the documented default mode",
        request: pinned_to_nothing,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "no launch type pinned, with one privileged container",
        request: bridge_with_a_feature,
        expected: &[PRIVILEGED_CONTAINER, DOCKER_1_21],
    },
    Row {
        case: "pinned to the EC2 launch type, with a probed container on the host stack",
        request: pinned_to_ec2,
        expected: &[
            CONTAINER_HEALTH_CHECK,
            DOCKER_1_21,
            DOCKER_1_18,
            DOCKER_1_29,
        ],
    },
    Row {
        case: "pinned to the external launch type",
        request: pinned_to_external,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "pinned to the capacity Amazon ECS operates for a cluster",
        request: pinned_to_managed_instances,
        expected: &[DOCKER_1_21, DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "pinned to Fargate alone",
        request: pinned_to_fargate,
        expected: &[DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "pinned to Fargate beside the caller's own capacity",
        request: pinned_to_fargate_and_ec2,
        expected: &[DOCKER_1_21, DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "pinned to Fargate alone, with one privileged container",
        request: pinned_to_fargate_with_a_feature,
        expected: &[PRIVILEGED_CONTAINER, DOCKER_1_18, TASK_ENI],
    },
];

/// RULE: the API version a container instance's agent makes the container-create call at is
/// required by every revision such an instance can run — once, whatever the revision declares —
/// and by no revision pinned to capacity that registers no instance.
#[tokio::test]
async fn the_container_create_api_version_follows_the_capacity_the_revision_admits() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("instancefloor{index}");
        for (source, definition) in
            register_and_read(&router, &family, (row.request)(), case).await
        {
            let actual = required_attributes(&definition, case);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?} in \
                 {definition}",
                row.expected
            );
            let carried = actual.iter().filter(|name| *name == DOCKER_1_21).count();
            assert!(
                carried <= 1,
                "case {case:?}: {source} expected {DOCKER_1_21} at most once, got {carried} in \
                 {definition}"
            );
        }
    }
}
