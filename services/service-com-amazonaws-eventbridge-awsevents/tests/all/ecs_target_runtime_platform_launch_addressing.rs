// SPDX-License-Identifier: CC0-1.0

//! The task an Amazon ECS task target launches when the revision it runs declares a
//! `runtimePlatform` and the target pins a `PlatformVersion`: that it is launched and found at
//! all, that it runs on the platform the registration and the target named, and that the
//! address of the interface it runs on is governed by `AssignPublicIp` alone.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe in that cluster — "contains the Amazon ECS task definition and task
//! count to be used, if the event target is an Amazon ECS task" (`Target$EcsParameters`) — so
//! every such target of a matched rule launches a task that the cluster's own `ListTasks` and
//! `DescribeTasks` report, running under the overrides the target's `Input` carried
//! (`RunTask$overrides`). What that task runs ON is the platform its placement resolved:
//! `Task$platformFamily` is "the operating system that your tasks are running on" and
//! `Task$platformVersion` "the platform version where your task runs on ... If you didn't
//! specify one, the `LATEST` platform version is used", while the processor architecture is the
//! one `RuntimePlatform$cpuArchitecture` names ("the CPU architecture. ... The default is
//! `X86_64`"), reported as the task's own attribute. Neither of those decides the task's
//! ADDRESS: `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic network
//! interface receives a public IP address" and is the only member that governs it, so twin
//! targets differing in that member alone launch tasks on the same platform whose interfaces
//! differ in exactly one thing — the public address Amazon EC2 holds for them.
//!
//! What this suite adds over `tests/all/ecs_target_launched_interface_addressing.rs`, which
//! asserts the same addressing across twin targets, and over
//! `tests/all/ecs_target_multi_subnet_launch_addressing.rs`, which asserts it across the subnets
//! a target lists: those run a revision that declares no `runtimePlatform` from a target that
//! pins no `PlatformVersion`, so neither says what a target launches for a revision built for a
//! named architecture and operating system on a platform version the target asked for by name.
//! Every service the launch reaches — Amazon ECS, Amazon EC2 and IAM — is mounted beside
//! EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value asserted is
//! read back through the owning service's own API.
//!
//! The rows differ along what the rule generalises over: the architecture and operating-system
//! family the revision declares, the revision declaring none at all, and the platform version
//! the target pins — the `LATEST` alias, a published version by name, and the member left out.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    cpu_architecture_display, os_family_display, resolved_platform_version,
    ATTRIBUTE_CPU_ARCHITECTURE, DEFAULT_CPU_ARCHITECTURE, DEFAULT_OS_FAMILY,
    PLATFORM_VERSION_LATEST,
};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::{
    assert_globally_routable, association_public_ip, detail, ec2_interface, eni_attachment,
    given_routed_network,
};
use crate::target_dispatch::{
    described, ecs_ok, emulator, fargate_parameters, given_cluster, given_role, given_rule,
    invocations, publish, tasks_started_by, tasks_until, Emulator, ECS_IMAGE, POLL_INTERVAL,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The `Attachment$status` an attachment whose interface is IN PLACE reports, out of the
/// member's own list ("`PRECREATED`, `CREATED`, `ATTACHING`, `ATTACHED`, `DETACHING`,
/// `DETACHED`, `DELETED`, and `FAILED`"), and the ones that stand for a launch that ended
/// instead — where the wait below stops with whatever it found.
const ATTACHED: &str = "ATTACHED";
const SETTLED_OTHERWISE: [&str; 4] = ["FAILED", "DETACHING", "DETACHED", "DELETED"];

/// The `Attachment$details` key an attached interface reports its identity under.
const NETWORK_INTERFACE_ID: &str = "networkInterfaceId";

/// The container the revisions of this suite declare, which each target's overrides name, and
/// the environment pair those overrides carry to say WHICH target a launched task came from.
const CONTAINER_NAME: &str = "app";
const MARKER_NAME: &str = "MARKER";

/// The two values `AwsVpcConfiguration$assignPublicIp` takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`), one per twin target, and the
/// marker each twin is told apart by.
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";
const PUBLIC_MARKER: &str = "public";
const PRIVATE_MARKER: &str = "private";

/// `Task$desiredStatus` of a task that was launched and nothing has asked to stop, and the
/// status a caller polls beside it: `ListTasks$desiredStatus` is "the task desired status to use
/// when filtering the `ListTasks` results", whose values are `RUNNING`, `PENDING` and `STOPPED`.
const DESIRED_RUNNING: &str = "RUNNING";
const DESIRED_STOPPED: &str = "STOPPED";

/// How long one row's launches — the tasks placed, their interfaces created, attached and
/// reported — are given. Generous: what the assertions below depend on is each launch reaching
/// its documented end, never how fast the host runs.
const LAUNCH_BUDGET: Duration = Duration::from_secs(90);

/// One row: the platform the revision is built for and the platform version its targets pin.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What the row is about.
    case: &'static str,
    /// `RuntimePlatform$cpuArchitecture` the registration declares, or `None` for a revision
    /// declaring no `runtimePlatform` at all.
    cpu_architecture: Option<&'static str>,
    /// `RuntimePlatform$operatingSystemFamily` it declares beside it.
    os_family: Option<&'static str>,
    /// `EcsParameters$PlatformVersion` both targets pin, or `None` for the member left out.
    platform_version: Option<&'static str>,
}

/// Twin Fargate targets of one rule launch a task each, on the platform the revision and the
/// target named, and the interface of each task holds a public address exactly when that
/// target's `AssignPublicIp` asked for one.
#[tokio::test]
async fn twin_targets_launch_tasks_on_the_named_platform_addressed_as_each_asked() {
    let rows: [Row; 3] = [
        Row {
            case: "an ARM64 Linux revision on the LATEST platform version",
            cpu_architecture: Some("ARM64"),
            os_family: Some("LINUX"),
            platform_version: Some(PLATFORM_VERSION_LATEST),
        },
        Row {
            case: "an X86_64 Linux revision on a platform version pinned by name",
            cpu_architecture: Some("X86_64"),
            os_family: Some("LINUX"),
            // The current Linux platform version, which the service itself publishes.
            platform_version: Some(
                service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::LATEST_LINUX_PLATFORM_VERSION,
            ),
        },
        Row {
            case: "a revision declaring no runtime platform, the targets pinning no version",
            cpu_architecture: None,
            os_family: None,
            platform_version: None,
        },
    ];

    for row in rows {
        assert_row(row).await;
    }
}

/// Drive ONE row: deliver the event to its twin targets, and read each launched task back
/// through both services that hold a view of it.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = given_routed_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, "eb-runtime-platform").await;
    let revision = given_platform_revision(&emulator, row, "ebecs-runtime-platform").await;
    let role = given_role(
        &emulator,
        "events-run-task",
        SERVICE_PRINCIPAL,
        Some(RUN_TASK_ACTION),
    )
    .await;

    let rule = "to-the-platform-twins";
    let twins = [(PUBLIC_MARKER, ENABLED), (PRIVATE_MARKER, DISABLED)];
    let targets: Vec<Value> = twins
        .iter()
        .map(|(marker, assign)| {
            let mut parameters = fargate_parameters(&revision, &subnet);
            parameters["NetworkConfiguration"]["awsvpcConfiguration"]["AssignPublicIp"] =
                json!(assign);
            match row.platform_version {
                Some(version) => parameters["PlatformVersion"] = json!(version),
                None => {
                    parameters
                        .as_object_mut()
                        .unwrap_or_else(|| panic!("case {case:?}: the parameters are an object"))
                        .remove("PlatformVersion");
                }
            }
            json!({
                "Id": marker,
                "Arn": cluster,
                "RoleArn": role,
                "Input": marker_overrides(marker).to_string(),
                "EcsParameters": parameters,
            })
        })
        .collect();
    given_rule(&emulator, rule, Value::Array(targets)).await;

    publish(&emulator).await;

    let arns = tasks_until(&emulator, case, &cluster, twins.len()).await;
    assert_eq!(
        arns.len(),
        twins.len(),
        "case {case:?}: expected one task per target of the rule, got {arns:?} ({:?})",
        invocations(&emulator)
    );

    // The tasks a client finds are the ones the rule's own stamp narrows to, under the desired
    // status such a task is wanted at: nothing has asked these tasks to stop, so the status a
    // caller polls for a live task is where they are found and the other one holds none of them.
    let stamped = tasks_started_by(&emulator, case, &cluster, rule, None).await;
    assert_eq!(
        sorted(&stamped),
        sorted(&arns),
        "case {case:?}: expected the rule's stamp to narrow to exactly the tasks it launched, got \
         {stamped:?} for {arns:?}"
    );
    let wanted_running =
        tasks_started_by(&emulator, case, &cluster, rule, Some(DESIRED_RUNNING)).await;
    assert_eq!(
        sorted(&wanted_running),
        sorted(&arns),
        "case {case:?}: expected every launched task to be listed under {DESIRED_RUNNING}, got \
         {wanted_running:?} for {arns:?}"
    );
    let wanted_stopped =
        tasks_started_by(&emulator, case, &cluster, rule, Some(DESIRED_STOPPED)).await;
    assert!(
        wanted_stopped.is_empty(),
        "case {case:?}: expected no launched task to be wanted {DESIRED_STOPPED} while nothing \
         has asked one to stop, got {wanted_stopped:?}"
    );

    // What the row expects of every one of its tasks, whichever twin launched it: the platform
    // the registration and the target named.
    let os_family = row.os_family.unwrap_or(DEFAULT_OS_FAMILY);
    let expected_family = os_family_display(os_family);
    let expected_version = resolved_platform_version(
        row.platform_version.unwrap_or(PLATFORM_VERSION_LATEST),
        os_family,
    );
    let expected_architecture =
        cpu_architecture_display(row.cpu_architecture.unwrap_or(DEFAULT_CPU_ARCHITECTURE));

    let mut interfaces: Vec<String> = Vec::new();
    let mut addressed: Vec<String> = Vec::new();
    for arn in &arns {
        let launched = settled_task(&emulator, case, &cluster, arn).await;
        let marker = marker_of(&launched).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the launched task to run under the overrides its \
                 target's Input named, got {launched}"
            )
        });
        let (_, assign) = twins
            .iter()
            .find(|(twin, _)| *twin == marker)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no target of this row carries the marker {marker:?}")
            });

        assert_eq!(
            launched["platformFamily"].as_str(),
            Some(expected_family.as_str()),
            "case {case:?}: expected the {marker:?} target's task to report the operating system \
             its revision declares, got {launched}"
        );
        assert_eq!(
            launched["platformVersion"].as_str(),
            Some(expected_version.as_str()),
            "case {case:?}: expected the {marker:?} target's task to run on the platform version \
             the target pinned resolves to, got {launched}"
        );
        assert_eq!(
            architecture_of(&launched).as_deref(),
            Some(expected_architecture.as_str()),
            "case {case:?}: expected the {marker:?} target's task to report the architecture its \
             revision declares, got {launched}"
        );

        // The one thing that differs between the twins is the ADDRESS of the interface each
        // task runs on, which is Amazon EC2's own record of it.
        let attachment = eni_attachment(&launched);
        assert_eq!(
            attachment["status"].as_str(),
            Some(ATTACHED),
            "case {case:?}: expected the interface attachment of the {marker:?} target's task to \
             reach {ATTACHED}, got {attachment}"
        );
        let interface_id = detail(&attachment, NETWORK_INTERFACE_ID).unwrap_or_else(|| {
            panic!("case {case:?}: an attached interface reports its id, got {attachment}")
        });
        let interface = ec2_interface(&emulator, case, &interface_id).await;
        let public_ip = association_public_ip(&interface);
        let asked_for_one = *assign == ENABLED;
        assert_eq!(
            public_ip.is_some(),
            asked_for_one,
            "case {case:?}: expected the interface of the {marker:?} target's task to hold a \
             public address: {asked_for_one}, got {public_ip:?} in {interface}"
        );
        if let Some(public_ip) = public_ip.as_deref() {
            assert_globally_routable(case, &marker, public_ip);
            addressed.push(marker.clone());
        }
        interfaces.push(interface_id);
    }

    let held = interfaces.len();
    let mut unique = interfaces.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        held,
        "case {case:?}: expected each launched task its own interface, got {interfaces:?}"
    );
    assert_eq!(
        addressed,
        vec![PUBLIC_MARKER.to_string()],
        "case {case:?}: expected exactly the twin that asked for a public address to have got \
         one, got {addressed:?}"
    );
}

/// One `awsvpc`/Fargate revision of `family` declaring the row's `runtimePlatform`, or declaring
/// none where the row states none; answers the ARN it was registered under.
///
/// A revision of its own rather than [`crate::target_dispatch::given_revision`]'s, which declares
/// no `runtimePlatform`: the platform the registration names is what this suite varies.
async fn given_platform_revision(emulator: &Emulator, row: Row, family: &str) -> String {
    let case = row.case;
    let mut request = json!({
        "family": family,
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["FARGATE"],
        "cpu": "256",
        "memory": "512",
        "containerDefinitions": [{
            "name": CONTAINER_NAME,
            "image": ECS_IMAGE,
            "essential": true,
        }],
    });
    let mut platform = serde_json::Map::new();
    if let Some(cpu_architecture) = row.cpu_architecture {
        platform.insert("cpuArchitecture".to_string(), json!(cpu_architecture));
    }
    if let Some(os_family) = row.os_family {
        platform.insert("operatingSystemFamily".to_string(), json!(os_family));
    }
    if !platform.is_empty() {
        request["runtimePlatform"] = Value::Object(platform);
    }
    let registered = ecs_ok(emulator, case, "RegisterTaskDefinition", &request).await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no taskDefinitionArn in {registered}"))
        .to_string()
}

/// The `TaskOverride` document a target's `Input` carries: the marker that says which target a
/// run was made from, as an environment pair of the revision's one container.
fn marker_overrides(marker: &str) -> Value {
    json!({
        "containerOverrides": [{
            "name": CONTAINER_NAME,
            "environment": [{ "name": MARKER_NAME, "value": marker }],
        }],
    })
}

/// The marker the overrides `task` runs under carry, which says which target launched it.
fn marker_of(task: &Value) -> Option<String> {
    task["overrides"]["containerOverrides"]
        .as_array()?
        .iter()
        .flat_map(|container| container["environment"].as_array().into_iter().flatten())
        .find(|pair| pair["name"] == json!(MARKER_NAME))
        .and_then(|pair| pair["value"].as_str().map(str::to_string))
}

/// The processor architecture `task` reports for itself, read off the attribute Amazon ECS
/// records for every task it places.
fn architecture_of(task: &Value) -> Option<String> {
    task["attributes"]
        .as_array()?
        .iter()
        .find(|attribute| attribute["name"].as_str() == Some(ATTRIBUTE_CPU_ARCHITECTURE))
        .and_then(|attribute| attribute["value"].as_str().map(str::to_string))
}

/// What `DescribeTasks` reports for `arn`, read again until its interface attachment has
/// settled: `ATTACHED`, or one of the statuses of a launch that ended otherwise, which is where
/// the wait stops with whatever it found so the caller asserts on the launch that was made.
async fn settled_task(emulator: &Emulator, case: &str, cluster: &str, arn: &str) -> Value {
    let deadline = Instant::now() + LAUNCH_BUDGET;
    loop {
        let task = described(emulator, case, cluster, &[arn.to_string()])
            .await
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        let status = eni_attachment(&task)["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status == ATTACHED || SETTLED_OTHERWISE.contains(&status.as_str()) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the interface attachment of {arn} never settled, last {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ARNs of `arns`, sorted, so two listings are compared as the SETS they are: `ListTasks`
/// promises no order.
fn sorted(arns: &[String]) -> Vec<String> {
    let mut sorted = arns.to_vec();
    sorted.sort();
    sorted
}
