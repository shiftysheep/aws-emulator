// SPDX-License-Identifier: CC0-1.0

//! WHICH values a task-definition registration's members admit, and what each member's own
//! refusal says — driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test, for `RegisterTaskDefinition`
//! (`smithy_query(query="operation",operation="RegisterTaskDefinition")`: `ClientException`
//! `httpError` 400 beside `InvalidParameterException` 400):
//!
//! > **A value a member of a task-definition registration cannot carry is answered as the CLIENT
//! > ERROR it is — the registration as a whole names something Amazon ECS runs no task from — in
//! > the sentence Amazon ECS publishes for THAT member, and no revision is stored.** The members
//! > whose value Amazon ECS does not hold the registration to are the other half of the same rule:
//! > a port mapping's `protocol` resolves to the transport the member documents as its default,
//! > a container's `versionConsistency` names its resolution in any case, and a `runtimePlatform`
//! > the revision requires no Amazon ECS-provisioned capacity for is stored as it was declared —
//! > each served with HTTP 200 and read back through `DescribeTaskDefinition`.
//!
//! The rows differ along what the rule generalises over: WHICH member carries the value (a
//! task-level one, a container's own, one of a nested configuration, and an element of a list),
//! WHERE in the request it sits, WHAT the value is (a published value in the wrong case, a
//! truncation, a value of a sibling shape's set and a value that is no member of any set), and
//! which of the three answers the member earns — a refusal, a resolution or a store.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct and a registration that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{answered, ok, refusal, service};

/// The class Amazon ECS answers a registration it will not serve at all with.
const CLIENT_EXCEPTION: &str = "ClientException";

/// One container the rows below start from: named, imaged and sized, so every row is refused or
/// served for the member under test rather than for a container that could not run.
fn container(name: &str) -> Value {
    json!({
        "name": name,
        "image": "public.ecr.aws/nginx/nginx:latest",
        "memory": 128,
    })
}

/// A registration of `family` carrying `members`, over one plain container.
fn registration(family: &str, members: Value) -> Value {
    let mut request = json!({
        "family": family,
        "containerDefinitions": [container("web")],
    });
    let object = request
        .as_object_mut()
        .expect("the registration is a JSON object");
    for (member, value) in members
        .as_object()
        .expect("the members are a JSON object")
        .clone()
    {
        object.insert(member, value);
    }
    request
}

/// The same registration with the container's own members set, so a row about a CONTAINER's
/// member carries nothing else of its own.
fn container_registration(family: &str, members: Value) -> Value {
    let mut definition = container("web");
    let object = definition
        .as_object_mut()
        .expect("the container is a JSON object");
    for (member, value) in members
        .as_object()
        .expect("the members are a JSON object")
        .clone()
    {
        object.insert(member, value);
    }
    json!({ "family": family, "containerDefinitions": [definition] })
}

/// A FARGATE registration: the launch type whose capacity Amazon ECS provisions itself, with the
/// network mode, the task size and the platform such a revision is held to.
fn fargate_registration(family: &str, runtime_platform: Value) -> Value {
    json!({
        "family": family,
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["FARGATE"],
        "cpu": "256",
        "memory": "512",
        "runtimePlatform": runtime_platform,
        "containerDefinitions": [container("web")],
    })
}

/// The sentence a member whose value Amazon ECS states in its own words earns: the member, the
/// value the request carried and the guidance this API points a caller at for the condition.
fn unsupported_value(member: &str, value: &str) -> String {
    format!(
        "An unsupported {member} '{value}' was specified. Check that you have specified a \
         supported {member}. If the problem persists, see \u{2018}Amazon ECS \
         Troubleshooting\u{2019} in the Amazon Elastic Container Service Developer Guide."
    )
}

#[tokio::test]
async fn a_value_a_registrations_member_cannot_carry_is_refused_in_that_members_own_sentence() {
    let router: MultiServiceRouter = service();

    // (case, the registration, the sentence the refusal carries)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a container's image resolution naming neither of the two",
            container_registration("valueset-version", json!({ "versionConsistency": "strict" })),
            unsupported_value("version consistency", "strict"),
        ),
        (
            "a launch type the revision cannot be validated against",
            registration(
                "valueset-compat",
                json!({ "requiresCompatibilities": ["SERVERLESS"] }),
            ),
            "Invalid parameter for Compatibilities".to_string(),
        ),
        (
            "a second element of that list outside the set",
            registration(
                "valueset-compat-second",
                json!({ "requiresCompatibilities": ["EC2", "serverless"] }),
            ),
            "Invalid parameter for Compatibilities".to_string(),
        ),
        (
            "the lifecycle of a Docker volume",
            registration(
                "valueset-scope",
                json!({
                    "volumes": [{
                        "name": "state",
                        "dockerVolumeConfiguration": { "scope": "global" },
                    }],
                }),
            ),
            "Supported values for 'scope' are 'task' and 'shared'.".to_string(),
        ),
        (
            "a placement constraint of a kind a task definition cannot state",
            registration(
                "valueset-constraint",
                json!({ "placementConstraints": [{ "type": "distinctInstance" }] }),
            ),
            "constraint.type 'distinctInstance' is not supported.".to_string(),
        ),
        (
            "the process namespace a task's containers share",
            registration("valueset-pid", json!({ "pidMode": "container" })),
            "container is not a valid value for pidMode. The value must be one of [task,host]"
                .to_string(),
        ),
        (
            "the IPC namespace, spelled in another case",
            registration("valueset-ipc", json!({ "ipcMode": "Task" })),
            "Task is not a valid value for ipcMode. The value must be one of [task,host,none]"
                .to_string(),
        ),
        (
            "the Docker networking mode, spelled in another case",
            registration("valueset-network", json!({ "networkMode": "AWSVPC" })),
            "Invalid parameter for NetworkMode. Must be one of [bridge,host,none,awsvpc]"
                .to_string(),
        ),
        (
            "the application protocol of a container's port mapping",
            container_registration(
                "valueset-appprotocol",
                json!({
                    "portMappings": [{ "containerPort": 8080, "appProtocol": "HTTP" }],
                }),
            ),
            "When networkMode=awsvpc, the application protocol must be one of [http, http2, grpc]"
                .to_string(),
        ),
        (
            "the kind of resource a container reserves",
            container_registration(
                "valueset-resource",
                json!({
                    "resourceRequirements": [{ "type": "gpu", "value": "1" }],
                }),
            ),
            "An unsupported resource type 'gpu' was specified.".to_string(),
        ),
        (
            "a startup dependency on a container the registration does not declare",
            container_registration(
                "valueset-dependson",
                json!({
                    "dependsOn": [{ "containerName": "ghost", "condition": "START" }],
                }),
            ),
            "Cannot depend on container + 'ghost' because it does not exist".to_string(),
        ),
        (
            "a link to a container the registration does not declare",
            container_registration("valueset-links", json!({ "links": ["ghost:peer"] })),
            "Linked container 'ghost:peer' doesn't exist.".to_string(),
        ),
        (
            "a processor architecture the capacity the revision requires presents none of",
            fargate_registration(
                "valueset-architecture",
                json!({ "cpuArchitecture": "ARM32" }),
            ),
            "Invalid CPU architecture".to_string(),
        ),
        (
            "an operating system that capacity runs no task on",
            fargate_registration(
                "valueset-osfamily",
                json!({ "operatingSystemFamily": "MACOS" }),
            ),
            "Tasks using the Fargate launch type are not supported on operating system family \
             MACOS"
                .to_string(),
        ),
    ];

    for (case, request, expected) in rows {
        let family = request["family"]
            .as_str()
            .expect("every row names its family")
            .to_string();
        let (code, message) = refusal(&router, "RegisterTaskDefinition", request, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, expected.as_str()),
            "case {case:?}: expected the member's own sentence, got {code} with {message:?}"
        );

        // A refused registration stores nothing: the family it named has no revision 1 to read,
        // so its revision counter advanced by nothing either.
        let (status, body) = answered(
            &router,
            "DescribeTaskDefinition",
            json!({ "taskDefinition": format!("{family}:1") }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the refused registration to have stored no revision, got \
             {status} with {body}"
        );
    }
}

#[tokio::test]
async fn a_member_the_registration_is_not_held_to_is_resolved_and_read_back() {
    let router = service();
    let case = "the members a registration resolves rather than refuses";

    // One registration carrying all three: a port mapping whose transport the member does not
    // publish, one that publishes it, one that names none at all, an image resolution spelled in
    // another case, and a platform the revision requires no Amazon ECS-provisioned capacity for.
    let family = "valueset-resolved";
    let registered = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "requiresCompatibilities": ["EC2"],
            "runtimePlatform": { "cpuArchitecture": "ARM32" },
            "containerDefinitions": [{
                "name": "web",
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": 128,
                "versionConsistency": "DISABLED",
                "portMappings": [
                    { "containerPort": 6100, "protocol": "sctp" },
                    { "containerPort": 6101 },
                    { "containerPort": 6102, "protocol": "udp" },
                    { "containerPort": 6103, "protocol": "TCP" },
                ],
            }],
        }),
        case,
    )
    .await;

    // The same revision read back through the describe, so the rows below hold of what was
    // STORED and not only of what the registration answered.
    let described = ok(
        &router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": format!("{family}:1") }),
        case,
    )
    .await;

    for (source, body) in [("the registration", &registered), ("the describe", &described)] {
        let definition = &body["taskDefinition"]["containerDefinitions"][0];
        // (the port the mapping declares, the transport the revision stores)
        let mappings: [(i64, &str); 4] = [
            // "Valid values are tcp and udp (case-sensitive). The default is tcp": a value naming
            // neither transport is stored as that default, as is a mapping that named none.
            (6100, "tcp"),
            (6101, "tcp"),
            (6102, "udp"),
            (6103, "tcp"),
        ];
        for (container_port, protocol) in mappings {
            let stored = definition["portMappings"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected {source} to carry the port mappings, got {body}"))
                .iter()
                .find(|mapping| mapping["containerPort"].as_i64() == Some(container_port))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected {source} to carry port {container_port}, got {body}")
                })
                .clone();
            assert_eq!(
                stored["protocol"].as_str(),
                Some(protocol),
                "case {case:?}: expected {source} to store {protocol:?} for port \
                 {container_port}, got {stored}"
            );
        }
        assert_eq!(
            definition["versionConsistency"].as_str(),
            Some("disabled"),
            "case {case:?}: expected {source} to store the resolution the member publishes, got \
             {definition}"
        );
        assert_eq!(
            body["taskDefinition"]["runtimePlatform"]["cpuArchitecture"].as_str(),
            Some("ARM32"),
            "case {case:?}: expected {source} to store the platform the registration declared, \
             got {body}"
        );
    }

    // And every spelling of a published image resolution is served, each stored as the one
    // spelling the member publishes — the other half of reading that member in any case.
    for (row, declared, stored) in [
        ("the published spelling", "enabled", "enabled"),
        ("that spelling upper-cased", "ENABLED", "enabled"),
        ("the other one in mixed case", "Disabled", "disabled"),
    ] {
        let family = format!("valueset-consistency-{declared}");
        let body = ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "containerDefinitions": [{
                    "name": "web",
                    "image": "public.ecr.aws/nginx/nginx:latest",
                    "memory": 128,
                    "versionConsistency": declared,
                }],
            }),
            row,
        )
        .await;
        assert_eq!(
            body["taskDefinition"]["containerDefinitions"][0]["versionConsistency"].as_str(),
            Some(stored),
            "case {row:?}: expected {declared:?} to be stored as {stored:?}, got {body}"
        );
    }
}
