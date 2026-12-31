// SPDX-License-Identifier: CC0-1.0

//! The features a task-definition revision declares against the two members Amazon ECS DERIVES
//! from them, read back through both projections of the stored revision.
//!
//! The rules under test, each stated once in the crate and read here end to end:
//!
//! 1. `TaskDefinition$compatibilities` ("Amazon ECS validates the task definition parameters
//!    with those supported by the launch type") reports a launch type only when the revision
//!    declares nothing that launch type's capacity provides nothing for. Three features narrow
//!    it here, each from its own member's documentation:
//!    * `ResourceRequirement$sharingStrategy` — "You can use GPU sharing with tasks that run on
//!      Amazon EC2 instances or Amazon ECS Managed Instances. Task definitions that require
//!      `EXTERNAL` compatibility don't support GPU sharing";
//!    * an `efsVolumeConfiguration` volume, which a task reaches over the file system's mount
//!      targets in the VPC its capacity runs in — not from the caller's own premises, where the
//!      external launch type places (RECORDED behaviour);
//!    * `proxyConfiguration`, the App Mesh proxy a plugin configures on the instance the task is
//!      created on, which the instances Amazon ECS provisions and operates are not validated
//!      against (RECORDED behaviour);
//!
//!    and one narrows the revision TO one launch type:
//!    `TaskDefinition$trustedExecutionConfiguration` — "Trusted execution is supported only for
//!    Amazon ECS Managed Instances."
//! 2. `TaskDefinition$requiresAttributes` ("The container instance attributes required by your
//!    task") carries one entry per feature the revision declares that only a container instance
//!    publishing a capability can serve: the Amazon EFS mount and the authorization it is made
//!    under, the shared GPU, and the App Mesh proxy.
//! 3. `EFSVolumeConfiguration$rootDirectory` — "If this parameter is omitted, the root of the
//!    Amazon EFS volume will be used. Specifying `/` will have the same effect as omitting this
//!    parameter" — so the stored revision carries the directory the mount is rooted at.
//! 4. `EFSAuthorizationConfig$iam` "determines whether to use the Amazon ECS task role defined in
//!    a task definition when mounting the Amazon EFS file system", so a revision that turns it on
//!    and defines no task role is refused.
//!
//! Every table spans what its rule generalises over — the network mode, whether a GPU is shared
//! or held exclusively, which authorization an Amazon EFS mount states, how many volumes mount
//! one, and every value of the isolation mode — and each row is asserted on BOTH projections, so
//! a member rendered off the request rather than off the stored record shows up as a difference
//! between them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal, service};
use crate::task_lifecycle::container;

/// A public image every container here starts from, which needs no principal to pull.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:latest";

/// A legal Fargate task size, from `RegisterTaskDefinition$memory`'s documented cpu/memory
/// pairs — what an `awsvpc` row needs before Fargate is one of its launch types at all.
const TASK_CPU: &str = "512";
const TASK_MEMORY: &str = "1024";

/// An IAM role this account holds no record of: the member has to NAME a role, which is the
/// whole of what the rule under test reads.
const TASK_ROLE: &str = "arn:aws:iam::000000000000:role/efsMount";

/// The capability attributes the features under test contribute, as the Amazon ECS container
/// agent publishes them.
const EFS: &str = "ecs.capability.efs";
const EFS_AUTH: &str = "ecs.capability.efsAuth";
const EFS_API: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.25";
const GPU_SHARING_MPS: &str = "ecs.capability.gpu-sharing-mps";
const APP_MESH: &str = "ecs.capability.aws-appmesh";
const PROXY_API: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.17";

/// The `compatibilities` of one projection, in the order it reports them.
fn compatibilities(definition: &Value, case: &str) -> Vec<String> {
    list(definition, "compatibilities", case)
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a string launch type, got {value}")
                })
                .to_string()
        })
        .collect()
}

/// The `name` of every attribute a projection's `requiresAttributes` carries, in the order it
/// reports them.
fn required_attributes(definition: &Value, case: &str) -> Vec<String> {
    list(definition, "requiresAttributes", case)
        .iter()
        .map(|attribute| {
            attribute["name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an attribute name, got {attribute}"))
                .to_string()
        })
        .collect()
}

/// Register `request` under `family` and read the revision back, answering what each projection
/// reported.
async fn register_and_describe(
    router: &MultiServiceRouter,
    family: &str,
    mut request: Value,
    case: &str,
) -> Vec<(&'static str, Value)> {
    request["family"] = json!(family);
    request["containerDefinitions"] = request
        .get("containerDefinitions")
        .cloned()
        .unwrap_or_else(|| json!([container("app", IMAGE)]));
    let registered = ok(router, "RegisterTaskDefinition", request, case).await;
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    vec![
        ("RegisterTaskDefinition", registered["taskDefinition"].clone()),
        ("DescribeTaskDefinition", described["taskDefinition"].clone()),
    ]
}

/// One `efsVolumeConfiguration` volume over `file_system_id`, carrying `authorization` where the
/// row states one. Transit encryption is left OUT: a mount that asks for it is one the agent sets
/// up with its own Amazon EFS utilities, which is what a row asking for that capability states.
fn efs_volume(file_system_id: &str, authorization: Option<Value>) -> Value {
    let mut configuration = json!({ "fileSystemId": file_system_id });
    if let Some(authorization) = authorization {
        configuration["authorizationConfig"] = authorization;
    }
    json!({ "name": "shared", "efsVolumeConfiguration": configuration })
}

/// The same volume with its data encrypted in transit.
fn encrypted_efs_volume(file_system_id: &str, authorization: Option<Value>) -> Value {
    let mut volume = efs_volume(file_system_id, authorization);
    volume["efsVolumeConfiguration"]["transitEncryption"] = json!("ENABLED");
    volume
}

/// One container reserving a GPU: shared through NVIDIA Multi-Process Service when `shared`,
/// else held exclusively.
fn gpu_container(shared: bool) -> Value {
    let requirement = if shared {
        json!({
            "type": "GPU",
            "sharingStrategy": { "nvidiaMps": { "memory": 1024, "maxComputePercent": 50 } },
        })
    } else {
        json!({ "type": "GPU", "value": "1" })
    };
    let mut definition = container("app", IMAGE);
    definition["resourceRequirements"] = json!([requirement]);
    definition
}

/// The App Mesh proxy configuration a revision declares, naming the container that serves as the
/// proxy.
fn proxy_configuration() -> Value {
    json!({
        "type": "APPMESH",
        "containerName": "app",
        "properties": [{ "name": "IgnoredUID", "value": "1337" }],
    })
}

/// RULE 1: the launch types a revision reports are the ones whose capacity serves every feature
/// it declares — and a revision asking for trusted execution reports the one launch type that
/// serves it.
#[tokio::test]
async fn the_reported_launch_types_drop_the_capacity_a_declared_feature_needs() {
    let router = service();

    // (case, the request beside the family and containers, the launch types it must report)
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a revision declaring none of the features",
            json!({ "networkMode": "bridge" }),
            vec!["EXTERNAL", "EC2"],
        ),
        (
            "a GPU held exclusively",
            json!({ "networkMode": "bridge", "containerDefinitions": [gpu_container(false)] }),
            vec!["EXTERNAL", "EC2"],
        ),
        (
            "a GPU shared between containers",
            json!({ "networkMode": "bridge", "containerDefinitions": [gpu_container(true)] }),
            vec!["EC2"],
        ),
        (
            "an Amazon EFS file system",
            json!({ "networkMode": "bridge", "volumes": [efs_volume("fs-00000000000000001", None)] }),
            vec!["EC2"],
        ),
        (
            "an Amazon EFS file system mounted as the task role",
            json!({
                "networkMode": "bridge",
                "taskRoleArn": TASK_ROLE,
                "volumes": [efs_volume(
                    "fs-00000000000000002",
                    Some(json!({ "accessPointId": "fsap-00000000000000002", "iam": "ENABLED" })),
                )],
            }),
            vec!["EC2"],
        ),
        (
            "an Amazon EFS file system on a task of its own interface",
            json!({
                "networkMode": "awsvpc",
                "cpu": TASK_CPU,
                "memory": TASK_MEMORY,
                "volumes": [efs_volume("fs-00000000000000003", None)],
            }),
            vec!["EC2", "FARGATE", "MANAGED_INSTANCES"],
        ),
        (
            "a task of its own interface declaring no narrowing feature",
            json!({ "networkMode": "awsvpc", "cpu": TASK_CPU, "memory": TASK_MEMORY }),
            vec!["EC2", "FARGATE", "MANAGED_INSTANCES"],
        ),
        (
            "an App Mesh proxy on a task of its own interface",
            json!({
                "networkMode": "awsvpc",
                "cpu": TASK_CPU,
                "memory": TASK_MEMORY,
                "proxyConfiguration": proxy_configuration(),
            }),
            vec!["EC2", "FARGATE"],
        ),
        (
            "an App Mesh proxy on a task sharing the host's network",
            json!({ "networkMode": "host", "proxyConfiguration": proxy_configuration() }),
            vec!["EXTERNAL", "EC2"],
        ),
        (
            "a task sharing the host's network, declaring no narrowing feature",
            json!({ "networkMode": "host" }),
            vec!["EXTERNAL", "EC2", "MANAGED_INSTANCES"],
        ),
    ];

    for (index, (case, request, expected)) in rows.into_iter().enumerate() {
        for (source, definition) in
            register_and_describe(&router, &format!("featurecap{index}"), request, case).await
        {
            let actual = compatibilities(&definition, case);
            assert_eq!(
                actual, expected,
                "case {case:?}: {source} expected compatibilities {expected:?}, got {actual:?} in \
                 {definition}"
            );
        }
    }
}

/// RULE 1, the launch type trusted execution narrows a revision TO: every value of
/// `IsolationMode` names HOW a task is isolated, so each of them is a revision Amazon ECS runs on
/// the instances it provisions and operates alone.
#[tokio::test]
async fn trusted_execution_narrows_a_revision_to_the_capacity_that_serves_it() {
    let router = service();

    // Every value of `IsolationMode` (`smithy_query(query="shape",
    // shape="com.amazonaws.ecs#IsolationMode")`: `SHARED`, `ISOLATED_SANDBOX`,
    // `CONFIDENTIAL_SANDBOX`), on a revision that would otherwise report three launch types,
    // and on one that would otherwise report two.
    for (index, isolation) in ["SHARED", "ISOLATED_SANDBOX", "CONFIDENTIAL_SANDBOX"]
        .into_iter()
        .enumerate()
    {
        for (mode, request) in [
            (
                "a task of its own interface",
                json!({
                    "networkMode": "awsvpc",
                    "cpu": TASK_CPU,
                    "memory": TASK_MEMORY,
                    "trustedExecutionConfiguration": { "isolationMode": isolation },
                }),
            ),
            (
                "a task sharing the host's network",
                json!({
                    "networkMode": "host",
                    "trustedExecutionConfiguration": { "isolationMode": isolation },
                }),
            ),
        ] {
            let case = &format!("{isolation} on {mode}");
            let family = format!("isolationcap{index}{}", mode.len());
            for (source, definition) in
                register_and_describe(&router, &family, request, case).await
            {
                let actual = compatibilities(&definition, case);
                assert_eq!(
                    actual,
                    vec!["MANAGED_INSTANCES".to_string()],
                    "case {case:?}: {source} expected the one launch type trusted execution is \
                     served by, got {actual:?} in {definition}"
                );
            }
        }
    }
}

/// RULE, the other half of every narrowing above: a registration whose members Amazon ECS will
/// not serve is REFUSED — as the client error it is, in the sentence that names the member at
/// fault — rather than stored as a revision no capacity could run.
///
/// The rows span the conditions the members under test publish: a value outside a closed set
/// (the Amazon EFS mount's transit encryption, the proxy kind, the isolation), a value outside a
/// bound (each member of the GPU sharing allocation, at each published bound and one past it),
/// the two ways of requesting a GPU stated together, and a revision no launch type supports at
/// all.
#[tokio::test]
async fn a_member_amazon_ecs_will_not_serve_is_refused_in_its_own_sentence() {
    let router = service();

    /// A container whose single GPU requirement is `requirement`.
    fn requesting(requirement: Value) -> Value {
        let mut definition = container("app", IMAGE);
        definition["resourceRequirements"] = json!([requirement]);
        definition
    }

    /// A GPU requirement sharing a device with `memory` MiB and `max_compute_percent`.
    fn shared(memory: i64, max_compute_percent: Option<i64>) -> Value {
        let mut allocation = json!({ "memory": memory });
        if let Some(percent) = max_compute_percent {
            allocation["maxComputePercent"] = json!(percent);
        }
        json!({ "type": "GPU", "sharingStrategy": { "nvidiaMps": allocation } })
    }

    // (case, the request beside the family, the refusal it earns — `None` for a row the
    // registration serves)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "transit encryption outside the set the member admits",
            json!({
                "networkMode": "bridge",
                "volumes": [{
                    "name": "shared",
                    "efsVolumeConfiguration": {
                        "fileSystemId": "fs-00000000000000001",
                        "transitEncryption": "ON",
                    },
                }],
            }),
            Some("The transitEncryption value is not valid. Supported values are ENABLED and DISABLED."),
        ),
        (
            "a proxy kind this API does not run",
            json!({
                "networkMode": "bridge",
                "proxyConfiguration": { "type": "ENVOY", "containerName": "app" },
            }),
            Some(
                "An unsupported resource type 'ENVOY' was specified. Specify one of the following \
                 supported resource types: ['APPMESH'].",
            ),
        ),
        (
            "an isolation this API does not serve",
            json!({
                "networkMode": "host",
                "trustedExecutionConfiguration": { "isolationMode": "PRIVATE_SANDBOX" },
            }),
            Some(
                "An unsupported isolationMode 'PRIVATE_SANDBOX' was specified. Supported values \
                 for isolationMode are: [SHARED, EXCLUSIVE, ISOLATED_PARTITION, \
                 CONFIDENTIAL_PARTITION, ISOLATED_SANDBOX, CONFIDENTIAL_SANDBOX].",
            ),
        ),
        (
            "a share of a GPU's compute capacity at the published floor",
            json!({ "networkMode": "bridge", "containerDefinitions": [requesting(shared(1024, Some(1)))] }),
            None,
        ),
        (
            "a share of a GPU's compute capacity at the published ceiling",
            json!({ "networkMode": "bridge", "containerDefinitions": [requesting(shared(1024, Some(100)))] }),
            None,
        ),
        (
            "a share of a GPU's compute capacity below the floor",
            json!({ "networkMode": "bridge", "containerDefinitions": [requesting(shared(1024, Some(0)))] }),
            Some("Invalid GPU sharing configuration. nvidiaMps.maxComputePercent must be between 1 and 100."),
        ),
        (
            "a share of a GPU's compute capacity above the ceiling",
            json!({ "networkMode": "bridge", "containerDefinitions": [requesting(shared(1024, Some(101)))] }),
            Some("Invalid GPU sharing configuration. nvidiaMps.maxComputePercent must be between 1 and 100."),
        ),
        (
            "the smallest share of a GPU's memory the member admits",
            json!({ "networkMode": "bridge", "containerDefinitions": [requesting(shared(1, None))] }),
            None,
        ),
        (
            "no share of a GPU's memory at all",
            json!({ "networkMode": "bridge", "containerDefinitions": [requesting(shared(0, None))] }),
            Some("Invalid GPU sharing configuration. nvidiaMps.memory must be a positive integer (MiB)."),
        ),
        (
            "a negative share of a GPU's memory",
            json!({ "networkMode": "bridge", "containerDefinitions": [requesting(shared(-1, None))] }),
            Some("Invalid GPU sharing configuration. nvidiaMps.memory must be a positive integer (MiB)."),
        ),
        (
            "one requirement asking for devices both ways",
            json!({
                "networkMode": "bridge",
                "containerDefinitions": [requesting(json!({
                    "type": "GPU",
                    "value": "1",
                    "sharingStrategy": { "nvidiaMps": { "memory": 1024 } },
                }))],
            }),
            Some(
                "Invalid GPU resource configuration. Only one of 'value' or 'sharingStrategy' can \
                 be specified.",
            ),
        ),
        (
            "two containers asking for devices different ways",
            json!({
                "networkMode": "bridge",
                "containerDefinitions": [
                    gpu_container(false),
                    {
                        "name": "sharer",
                        "image": IMAGE,
                        "memory": 128,
                        "essential": true,
                        "resourceRequirements": [shared(1024, None)],
                    },
                ],
            }),
            Some(
                "Invalid GPU resource configuration. A task cannot mix 'value' and \
                 'sharingStrategy' across containers.",
            ),
        ),
        (
            "a shared GPU on a revision validated against the external launch type",
            json!({
                "networkMode": "bridge",
                "requiresCompatibilities": ["EXTERNAL"],
                "containerDefinitions": [requesting(shared(1024, None))],
            }),
            Some("External compatible task definitions do not support sharingStrategy"),
        ),
        (
            // The same revision without that pin is served: the launch types its parameters
            // support are derived instead of being asked for.
            "the same shared GPU with no launch type pinned",
            json!({
                "networkMode": "bridge",
                "containerDefinitions": [requesting(shared(1024, None))],
            }),
            None,
        ),
        (
            "trusted execution on a task that no managed instance could run",
            json!({
                "networkMode": "bridge",
                "trustedExecutionConfiguration": { "isolationMode": "SHARED" },
            }),
            Some("Task definition is not compatible with any supported launch type."),
        ),
        (
            // The same configuration on a task that DOES run on the EC2 network stack is served,
            // and reports that one launch type.
            "trusted execution on a task sharing the host's network",
            json!({
                "networkMode": "host",
                "trustedExecutionConfiguration": { "isolationMode": "SHARED" },
            }),
            None,
        ),
    ];

    for (index, (case, mut request, refused)) in rows.into_iter().enumerate() {
        let family = format!("memberrefusal{index}");
        request["family"] = json!(family);
        if request.get("containerDefinitions").is_none() {
            request["containerDefinitions"] = json!([container("app", IMAGE)]);
        }
        match refused {
            Some(expected) => {
                let (code, message) =
                    refusal(&router, "RegisterTaskDefinition", request, case).await;
                assert_eq!(
                    code, "ClientException",
                    "case {case:?}: expected the client-error class, got {code:?} with {message:?}"
                );
                assert_eq!(
                    message, expected,
                    "case {case:?}: unexpected refusal wording, got {message:?}"
                );
            }
            None => {
                let registered = ok(&router, "RegisterTaskDefinition", request, case).await;
                assert_eq!(
                    registered["taskDefinition"]["revision"],
                    json!(1),
                    "case {case:?}: expected the served registration to mint revision 1, got \
                     {registered}"
                );
            }
        }
    }
}

/// RULE 2: every feature under test contributes its own capability attribute, once each, and a
/// revision that declares none of them requires none of those attributes.
#[tokio::test]
async fn each_declared_feature_contributes_its_capability_attribute() {
    let router = service();

    // (case, the request beside the family and containers, the attributes it must require, the
    // ones it must not)
    let rows: Vec<(&str, Value, Vec<&str>, Vec<&str>)> = vec![
        (
            "a revision declaring none of the features",
            json!({ "networkMode": "bridge" }),
            vec![],
            vec![EFS, EFS_AUTH, EFS_API, GPU_SHARING_MPS, APP_MESH, PROXY_API],
        ),
        (
            "an Amazon EFS file system mounted straight",
            json!({ "networkMode": "bridge", "volumes": [efs_volume("fs-00000000000000001", None)] }),
            vec![EFS, EFS_API],
            vec![EFS_AUTH, GPU_SHARING_MPS, APP_MESH],
        ),
        (
            "an Amazon EFS file system whose data is encrypted in transit",
            json!({
                "networkMode": "bridge",
                "volumes": [encrypted_efs_volume("fs-00000000000000008", None)],
            }),
            vec![EFS_AUTH, EFS, EFS_API],
            vec![GPU_SHARING_MPS, APP_MESH],
        ),
        (
            "an Amazon EFS mount through an access point",
            json!({
                "networkMode": "bridge",
                "volumes": [efs_volume(
                    "fs-00000000000000002",
                    Some(json!({ "accessPointId": "fsap-00000000000000002" })),
                )],
            }),
            vec![EFS_AUTH, EFS, EFS_API],
            vec![GPU_SHARING_MPS, APP_MESH],
        ),
        (
            "an Amazon EFS mount made as the task role",
            json!({
                "networkMode": "bridge",
                "taskRoleArn": TASK_ROLE,
                "volumes": [efs_volume(
                    "fs-00000000000000003",
                    Some(json!({ "iam": "ENABLED" })),
                )],
            }),
            vec![EFS_AUTH, EFS, EFS_API],
            vec![GPU_SHARING_MPS, APP_MESH],
        ),
        (
            "an Amazon EFS mount with IAM authorization turned off",
            json!({
                "networkMode": "bridge",
                "volumes": [efs_volume(
                    "fs-00000000000000004",
                    Some(json!({ "iam": "DISABLED" })),
                )],
            }),
            vec![EFS, EFS_API],
            vec![EFS_AUTH, GPU_SHARING_MPS, APP_MESH],
        ),        (
            "a GPU shared between containers",
            json!({ "networkMode": "bridge", "containerDefinitions": [gpu_container(true)] }),
            vec![GPU_SHARING_MPS],
            vec![EFS, EFS_AUTH, EFS_API, APP_MESH],
        ),
        (
            "a GPU held exclusively",
            json!({ "networkMode": "bridge", "containerDefinitions": [gpu_container(false)] }),
            vec![],
            vec![GPU_SHARING_MPS, EFS, EFS_AUTH, EFS_API, APP_MESH],
        ),
        (
            "an App Mesh proxy",
            json!({ "networkMode": "bridge", "proxyConfiguration": proxy_configuration() }),
            vec![PROXY_API, APP_MESH],
            vec![EFS, EFS_AUTH, EFS_API, GPU_SHARING_MPS],
        ),
        (
            "every feature at once",
            json!({
                "networkMode": "bridge",
                "taskRoleArn": TASK_ROLE,
                "proxyConfiguration": proxy_configuration(),
                "containerDefinitions": [gpu_container(true)],
                "volumes": [efs_volume(
                    "fs-00000000000000005",
                    Some(json!({ "accessPointId": "fsap-00000000000000005", "iam": "ENABLED" })),
                )],
            }),
            vec![EFS_AUTH, EFS, EFS_API, GPU_SHARING_MPS, APP_MESH, PROXY_API],
            vec![],
        ),
        (
            // Two volumes over two file systems need the same capabilities ONCE: an attribute
            // stands for what the instance can do, not for how often the revision asks for it.
            "two Amazon EFS file systems",
            json!({
                "networkMode": "bridge",
                "volumes": [
                    efs_volume("fs-00000000000000006", None),
                    json!({
                        "name": "other",
                        "efsVolumeConfiguration": { "fileSystemId": "fs-00000000000000007" },
                    }),
                ],
            }),
            vec![EFS, EFS_API],
            vec![EFS_AUTH],
        ),
    ];

    for (index, (case, request, required, absent)) in rows.into_iter().enumerate() {
        for (source, definition) in
            register_and_describe(&router, &format!("featureattr{index}"), request, case).await
        {
            let actual = required_attributes(&definition, case);
            for wanted in &required {
                assert_eq!(
                    actual.iter().filter(|name| name.as_str() == *wanted).count(),
                    1,
                    "case {case:?}: {source} expected exactly one {wanted:?}, got {actual:?}"
                );
            }
            for unwanted in &absent {
                assert!(
                    !actual.iter().any(|name| name.as_str() == *unwanted),
                    "case {case:?}: {source} must require no {unwanted:?}, got {actual:?}"
                );
            }
        }
    }
}

/// RULE 3: a stored Amazon EFS volume reports the directory the mount is rooted at — the one the
/// registration named, else the root of the file system, which the member documents as having
/// the same effect.
#[tokio::test]
async fn an_efs_volume_reports_the_root_directory_the_mount_is_rooted_at() {
    let router = service();

    // (case, the rootDirectory the registration declared, the one every projection reports)
    let rows: Vec<(&str, Option<&str>, &str)> = vec![
        ("no root directory at all", None, "/"),
        ("the root named as the member allows", Some("/"), "/"),
        ("a subtree of the file system", Some("/payloads"), "/payloads"),
        ("a nested subtree", Some("/payloads/in"), "/payloads/in"),
    ];

    for (index, (case, declared, expected)) in rows.into_iter().enumerate() {
        let mut volume = encrypted_efs_volume(&format!("fs-0000000000000001{index}"), None);
        if let Some(declared) = declared {
            volume["efsVolumeConfiguration"]["rootDirectory"] = json!(declared);
        }
        let request = json!({ "networkMode": "bridge", "volumes": [volume] });
        for (source, definition) in
            register_and_describe(&router, &format!("efsroot{index}"), request, case).await
        {
            let reported = definition["volumes"][0]["efsVolumeConfiguration"]["rootDirectory"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {source} reported no rootDirectory in {definition}")
                });
            assert_eq!(
                reported, expected,
                "case {case:?}: {source} expected rootDirectory {expected:?}, got {reported:?} in \
                 {definition}"
            );
            // Nothing else of the configuration moves: the file system and the transit
            // encryption are reported as they were declared.
            assert_eq!(
                definition["volumes"][0]["efsVolumeConfiguration"]["transitEncryption"],
                json!("ENABLED"),
                "case {case:?}: {source} must echo the transit encryption, got {definition}"
            );
        }
    }
}

/// RULE, the one condition a member of that configuration whose value is a closed SET earns: a
/// value outside it is refused as the client error it is, in the sentence that names the member
/// under the structure it sits in and states the values it supports.
#[tokio::test]
async fn a_value_outside_an_efs_volume_members_own_set_is_refused_by_that_member() {
    let router = service();

    // (case, the `iam` the volume's authorization configuration carries, accepted)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("the value that turns the authorization on", "ENABLED", true),
        ("the value that leaves it off", "DISABLED", true),
        ("a value the member never carries", "IAM", false),
        ("the accepted value in lower case", "enabled", false),
        ("the accepted value in mixed case", "Disabled", false),
        ("a value of another member's set", "TRUE", false),
    ];

    for (index, (case, iam, accepted)) in rows.into_iter().enumerate() {
        let request = json!({
            "family": format!("efsenum{index}"),
            "networkMode": "bridge",
            "taskRoleArn": TASK_ROLE,
            "containerDefinitions": [container("app", IMAGE)],
            "volumes": [encrypted_efs_volume(
                &format!("fs-0000000000000004{index}"),
                Some(json!({ "iam": iam })),
            )],
        });
        if accepted {
            ok(&router, "RegisterTaskDefinition", request, case).await;
        } else {
            let (code, message) = refusal(&router, "RegisterTaskDefinition", request, case).await;
            assert_eq!(
                code, "ClientException",
                "case {case:?}: expected the client-error class, got {code:?} with {message:?}"
            );
            assert_eq!(
                message,
                "The authorizationConfig.iam value is not valid. Supported values are ENABLED and \
                 DISABLED.",
                "case {case:?}: unexpected refusal wording, got {message:?}"
            );
        }
    }
}

/// RULE 4: a mount made AS the task role needs the revision to define one — the mount is made as
/// that role, so a revision naming none names no principal it could be made as. Every other
/// authorization a mount may state needs no role.
#[tokio::test]
async fn an_iam_authorized_efs_mount_is_refused_without_a_task_role() {
    let router = service();

    // (case, the authorizationConfig the volume states, the task role the revision declares,
    // refused)
    let rows: Vec<(&str, Option<Value>, Option<&str>, bool)> = vec![
        ("no authorization configuration at all", None, None, false),
        (
            "an access point with no IAM setting",
            Some(json!({ "accessPointId": "fsap-00000000000000001" })),
            None,
            false,
        ),
        (
            "IAM authorization turned off",
            Some(json!({ "iam": "DISABLED" })),
            None,
            false,
        ),
        (
            "IAM authorization turned on with no task role",
            Some(json!({ "iam": "ENABLED" })),
            None,
            true,
        ),
        (
            "IAM authorization turned on with a task role",
            Some(json!({ "iam": "ENABLED" })),
            Some(TASK_ROLE),
            false,
        ),
        (
            "IAM authorization through an access point with no task role",
            Some(json!({ "accessPointId": "fsap-00000000000000002", "iam": "ENABLED" })),
            None,
            true,
        ),
        (
            "IAM authorization through an access point with a task role",
            Some(json!({ "accessPointId": "fsap-00000000000000003", "iam": "ENABLED" })),
            Some(TASK_ROLE),
            false,
        ),
    ];

    for (index, (case, authorization, task_role, refused)) in rows.into_iter().enumerate() {
        let family = format!("efsauthrole{index}");
        let mut request = json!({
            "family": family,
            "networkMode": "bridge",
            "containerDefinitions": [container("app", IMAGE)],
            "volumes": [efs_volume(&format!("fs-0000000000000002{index}"), authorization)],
        });
        if let Some(task_role) = task_role {
            request["taskRoleArn"] = json!(task_role);
        }
        if refused {
            let (code, message) = refusal(&router, "RegisterTaskDefinition", request, case).await;
            assert_eq!(
                code, "ClientException",
                "case {case:?}: expected the modelled refusal, got {code:?} with {message:?}"
            );
            assert_eq!(
                message, "EFS IAM authorization requires a task role.",
                "case {case:?}: unexpected refusal wording, got {message:?}"
            );
            // And a refused registration starts no family: the revision counter it would have
            // advanced is untouched, so the next accepted registration is revision 1.
            let (code, message) = refusal(
                &router,
                "DescribeTaskDefinition",
                json!({ "taskDefinition": family }),
                case,
            )
            .await;
            assert_eq!(
                code, "ClientException",
                "case {case:?}: expected the refused family to be held by nothing, got {code:?} \
                 with {message:?}"
            );
        } else {
            let registered = ok(&router, "RegisterTaskDefinition", request, case).await;
            assert_eq!(
                registered["taskDefinition"]["revision"],
                json!(1),
                "case {case:?}: expected the accepted registration to mint revision 1, got \
                 {registered}"
            );
        }
    }
}

/// RULE 4, over the family's revision counter: a registration Amazon ECS refuses advances it by
/// nothing, so the revision the next accepted registration mints is the one after the last
/// ACCEPTED one.
#[tokio::test]
async fn a_refused_registration_advances_the_revision_counter_by_nothing() {
    let router = service();
    let case = "a refused registration between two accepted ones";
    let family = "efsrevisioncounter";

    let accepted = json!({
        "family": family,
        "networkMode": "bridge",
        "taskRoleArn": TASK_ROLE,
        "containerDefinitions": [container("app", IMAGE)],
        "volumes": [efs_volume("fs-00000000000000031", Some(json!({ "iam": "ENABLED" })))],
    });
    let first = ok(&router, "RegisterTaskDefinition", accepted.clone(), case).await;
    assert_eq!(
        first["taskDefinition"]["revision"],
        json!(1),
        "case {case:?}: expected the first registration of the family to be revision 1, got \
         {first}"
    );

    let refused = json!({
        "family": family,
        "networkMode": "bridge",
        "containerDefinitions": [container("app", IMAGE)],
        "volumes": [efs_volume("fs-00000000000000032", Some(json!({ "iam": "ENABLED" })))],
    });
    refusal(&router, "RegisterTaskDefinition", refused, case).await;

    let second = ok(&router, "RegisterTaskDefinition", accepted, case).await;
    assert_eq!(
        second["taskDefinition"]["revision"],
        json!(2),
        "case {case:?}: expected the second ACCEPTED registration to be revision 2, got {second}"
    );
    let arn = second["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an ARN, got {second}"));
    assert!(
        arn.ends_with(&format!("/{family}:2")),
        "case {case:?}: expected the ARN to name revision 2, got {arn:?}"
    );
}
