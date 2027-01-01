// SPDX-License-Identifier: CC0-1.0

//! A LIVE load-balanced service is held to the revisions it may be moved onto, and keeps serving
//! across the ones it refuses.
//!
//! RULE under test: **a service runs the infrastructure and the networking its placement was
//! validated for — "Amazon ECS validates the task definition parameters with those supported by the
//! launch type" (`TaskDefinition$compatibilities`), and a `loadBalancers` entry reaches its tasks
//! at the target type their network mode registers them as ("If your service's task definition uses
//! the `awsvpc` network mode, you must choose `ip` as the target type, not `instance`",
//! `LoadBalancer$targetGroupArn`) — so `UpdateService` onto a revision of the same family whose
//! `networkMode` is not the one the running service's placement and attachments were validated for
//! is refused `400 InvalidParameterException` and writes nothing of itself: the service stays on the
//! revision it was running, keeps the task it had registered, and keeps answering through its load
//! balancer. A revision whose `networkMode` IS that one is accepted, and the service rolls onto it.**
//!
//! `InvalidParameterException` is the error `UpdateService` models for a parameter that is not valid
//! for the state the request names, `client`, HTTP 400 (`smithy_query(query = "operation", operation
//! = "UpdateService")`).
//!
//! Why it is pinned here. The refusal itself is reachable only from a service that is ALREADY
//! serving: a create that never converges leaves every later call unreached, so what this suite
//! drives is the whole span — an `awsvpc` Fargate service behind an Application Load Balancer that
//! runs its task, is registered as the `ip` target of the group its binding names, is checked
//! healthy there and answers a client dialling the address that load balancer published, and only
//! then is asked to move onto another revision. Three stores have to agree for that to hold, so all
//! three services are mounted on one engine, the way the production router mounts them: Amazon EC2
//! owns the network and the security-group rule that lets the load balancer reach the task, this
//! service places the task and registers it, and Elastic Load Balancing v2 publishes the address,
//! checks the target and serves the request.
//!
//! The rows differ along what the rule generalises over: the `networkMode` the candidate revision
//! declares — every member of the model's `NetworkMode` enum this service's placement was not
//! validated for (`bridge`, `host`, `none`), and then the repaired `awsvpc` revision it was, which
//! is accepted. Each refused row is re-asked of the live service, so no row can pass because an
//! earlier one left the service broken. The other half of the same pairing is asked of that live
//! service too, from the attachment side: an update that would bind it to a target group of the
//! target type its running revision's mode does NOT register its tasks as is refused the same way,
//! and leaves it serving.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, and each deadline is
//! generous: what a row asserts is that the move HAPPENS, not how fast this host runs.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_published_address_dialled_by_a_client::{dialled, front_door, HEALTH_CHECK_PATH};
use crate::default_network_alb_service::{
    elb_ok, emulator, gatewayed_vpc, paired_security_groups, registrations, Network,
};
use crate::ecs_wire::{create_cluster, list, ok, poll_until_within, refusal, AWSVPC_START};
use crate::load_balancer_target_groups::first_text;

/// The cluster the service runs in, the container its revisions declare and the port that
/// container listens on — the `containerPort` the binding names and the target group's own.
const CLUSTER: &str = "liverevision";
const CONTAINER: &str = "app";
const PORT: i64 = 80;

/// An image whose own server serves a directory of its filesystem, so what a client dialling the
/// load balancer is answered is what the container's own program wrote there.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";
const DOCUMENT_ROOT: &str = "/usr/share/nginx/html";

/// The document that program writes at the root, which is how a dial tells the task answered.
const SERVED_BODY: &str = "LIVE-REVISION-DOCUMENT";

/// The status the serving target answers a client with.
const SERVED_STATUS: u16 = 200;

/// The family every revision below belongs to: the candidates are revisions of the SAME family as
/// the one the service is running, which is what makes `UpdateService` onto them a move of this
/// service rather than a move to another workload.
const FAMILY: &str = "liverevisionfamily";

/// The service, and the network it runs in.
const SERVICE: &str = "liverevisionsvc";
const LABEL: &str = "liverevision";
const VPC_CIDR: &str = "10.81.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.81.1.0/24", "10.81.2.0/24"];

/// Where this service's tasks run, stated in its `CreateService` and never changed by the updates
/// below.
const LAUNCH_TYPE: &str = "FARGATE";

/// The network mode a Fargate placement is validated for: "For Amazon ECS tasks on Fargate, the
/// awsvpc network mode is required" (`RegisterTaskDefinition$networkMode`).
const PLACED_NETWORK_MODE: &str = "awsvpc";

/// The `TargetHealthStateEnum` value a registration the checks passed reaches.
const HEALTHY: &str = "healthy";

/// How long one convergence is waited for: the whole start of an `awsvpc` task, the registration
/// that start owes and the checks the group then runs, with generous margin so a loaded machine
/// cannot fail a row the emulator would satisfy. The deadline is only here so a failure is a
/// failure rather than a hang.
///
/// Wider than `ecs_wire::POLL_BUDGET`, which waits on ONE surface of this service: a row here
/// waits on three stores in series — the task's interface and start, its registration in the
/// Elastic Load Balancing v2 group, and the consecutive checks that group's verdict takes — so its
/// deadline is stated from that span rather than from the shared one.
const CONVERGENCE_BUDGET: Duration = AWSVPC_START.saturating_add(Duration::from_secs(90));

/// One candidate revision the live service is asked to move onto, as the `networkMode` it declares.
struct Row {
    case: &'static str,
    network_mode: &'static str,
}

/// The candidate revisions this service may NOT be moved onto: every member of the model's
/// `NetworkMode` enum other than the one its Fargate placement and its `ip` target group were
/// validated for.
const REFUSED: [Row; 3] = [
    Row {
        case: "a bridge-mode revision of the same family",
        network_mode: "bridge",
    },
    Row {
        case: "a host-mode revision of the same family",
        network_mode: "host",
    },
    Row {
        case: "a none-mode revision of the same family",
        network_mode: "none",
    },
];

/// What Amazon ECS answers a placement naming a launch type the revision was never validated
/// against: the launch type the tasks would run with is the only value in it.
fn unsupported_launch_type_message(launch_type: &str) -> String {
    format!("Task definition does not support launch_type {launch_type}.")
}

/// What it answers an attachment whose target group carries a target type the service's revision
/// does not register its tasks as: the group the entry named, the type that group carries and the
/// mode the revision declares, and nothing else.
fn pairing_message(target_group: &str, target_type: &str, network_mode: &str) -> String {
    format!(
        "The provided target group {target_group} has target type {target_type}, which is \
         incompatible with the {network_mode} network mode specified in the task definition."
    )
}

/// A target group of `target_type` in the service's own VPC, as its ARN — the attachment half of
/// the pairing is about the type the GROUP carries, which is no value a request to this service
/// names, so it is created through the Elastic Load Balancing v2 API.
async fn target_group(
    router: &MultiServiceRouter,
    network: &Network,
    name: &str,
    target_type: &str,
    case: &str,
) -> String {
    let created = elb_ok(
        router,
        "CreateTargetGroup",
        &[
            ("Name", name),
            ("Protocol", "HTTP"),
            ("Port", &PORT.to_string()),
            ("TargetType", target_type),
            ("VpcId", &network.vpc),
        ],
        case,
    )
    .await;
    first_text(&created, "TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {created}"))
}

/// Register one revision of [`FAMILY`] in `network_mode`, answering its ARN.
///
/// Which port mappings its container declares follows the mode: a `host`-mode mapping reserves the
/// same port on the host ("the hostPort can either be left blank or set to the same value as the
/// containerPort"), and a `none`-mode container declares none at all ("If the network mode is set
/// to `none`, you cannot specify port mappings in your container definitions").
///
/// The container writes the document a dial reads back and the one the group's health check asks
/// for, then runs the image's own server in the foreground — which is what keeps the task up, what
/// the checks reach and what answers the client. A revision in a mode Fargate was never validated
/// for asks to be validated against the launch type that mode IS supported on, since a registration
/// asking for Fargate in any other mode is refused outright.
async fn register_revision(router: &MultiServiceRouter, network_mode: &str, case: &str) -> String {
    let program = format!(
        "mkdir -p {DOCUMENT_ROOT} && echo \"{SERVED_BODY}\" > {DOCUMENT_ROOT}/index.html && \
         echo ok > {DOCUMENT_ROOT}{HEALTH_CHECK_PATH} && nginx -g 'daemon off;'",
    );
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "memory": 128,
        "command": ["/bin/sh", "-c", program],
    });
    if network_mode == PLACED_NETWORK_MODE {
        container["portMappings"] = json!([{ "containerPort": PORT }]);
    } else if network_mode == "host" {
        container["portMappings"] = json!([{ "containerPort": PORT, "hostPort": PORT }]);
    }
    let compatibility = match network_mode {
        PLACED_NETWORK_MODE => LAUNCH_TYPE,
        _ => "EC2",
    };
    let registered = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": network_mode,
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": [compatibility],
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the registration answers an ARN, got {registered}"))
        .to_string()
}

/// The service as `DescribeServices` reports it now.
async fn described(router: &MultiServiceRouter, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [SERVICE] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the service must read back, got {body}"))
}

/// The service and what its target group holds, read together — the one reading every wait and
/// every assertion of this suite is made of, so no two of them judge the same state differently.
async fn reading(router: &MultiServiceRouter, group: &str, case: &str) -> Value {
    let targets: Vec<Value> = registrations(router, group, case)
        .await
        .into_iter()
        .map(|(id, port, state)| json!({ "id": id, "port": port, "state": state }))
        .collect();
    json!({ "service": described(router, case).await, "targets": targets })
}

/// Whether that reading shows the service RUNNING `revision` and one healthy target of its group:
/// the task it was asked for is up, its rollout is finished, and the checks have accepted the
/// registration the load balancer forwards to — on the container port the binding names, which is
/// the port a `ServiceLoadBalancer` entry registers its tasks at.
fn serving(reading: &Value, revision: &str) -> bool {
    let service = &reading["service"];
    let completed = service["deployments"].as_array().is_some_and(|deployments| {
        deployments.iter().any(|deployment| {
            deployment["status"] == json!("PRIMARY") && deployment["rolloutState"] == json!("COMPLETED")
        })
    });
    let on_the_bound_port = reading["targets"].as_array().is_some_and(|targets| {
        targets
            .iter()
            .filter(|target| target["state"] == json!(HEALTHY))
            .all(|target| target["port"] == json!(PORT.to_string()))
    });
    service["taskDefinition"] == json!(revision)
        && service["runningCount"] == json!(1)
        && completed
        && healthy_targets(reading).len() == 1
        && on_the_bound_port
}

/// The addresses the group reports a healthy registration for.
fn healthy_targets(reading: &Value) -> Vec<String> {
    reading["targets"]
        .as_array()
        .map(|targets| {
            targets
                .iter()
                .filter(|target| target["state"] == json!(HEALTHY))
                .filter_map(|target| target["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The ARN and the private IPv4 address of the one RUNNING task of the service.
async fn running_task(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
        case,
    )
    .await;
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": list(&listed, "taskArns", case) }),
        case,
    )
    .await;
    let task = list(&described, "tasks", case)
        .into_iter()
        .find(|task| task["lastStatus"] == json!("RUNNING"))
        .unwrap_or_else(|| panic!("case {case:?}: the service must run a task, got {described}"));
    let address = list(&task, "attachments", case)
        .iter()
        .flat_map(|attachment| list(attachment, "details", case))
        .find(|detail| detail["name"] == json!("privateIPv4Address"))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: the task carries its interface's address"));
    let arn = task["taskArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the task carries its own ARN, got {task}"))
        .to_string();
    (arn, address)
}

/// Dial the address the load balancer published and assert the TASK answered the client: its own
/// status for the root, carrying the document that container wrote there.
async fn still_answers_through_its_load_balancer(case: &str, published: &str) {
    let answered = dialled(case, published, "/").await;
    assert_eq!(
        answered.status, SERVED_STATUS,
        "case {case:?}: expected HTTP {SERVED_STATUS} from {published}, got {} in {:?}",
        answered.status, answered.raw
    );
    assert!(
        answered.raw.contains(SERVED_BODY),
        "case {case:?}: expected the document the registered task serves ({SERVED_BODY:?}), got \
         {:?}",
        answered.raw
    );
}

// ---------------------------------------------------------------------------
// RULE: a live load-balanced service refuses `UpdateService` onto a revision whose `networkMode`
// its placement and its attachments were not validated for, writes nothing of that request and
// keeps serving — and accepts one whose mode they were.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_serving_service_refuses_every_other_network_mode_and_accepts_its_own() {
    let setup = "the awsvpc Fargate service behind its load balancer";
    let router = emulator();
    create_cluster(&router, CLUSTER, setup).await;

    let (vpc, subnets) = gatewayed_vpc(&router, setup, VPC_CIDR, SUBNET_CIDRS).await;
    let (load_balancer_group, task_group) =
        paired_security_groups(&router, &vpc, LABEL, setup).await;
    let network = Network {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
    };
    let (group, published, _listener) = front_door(&router, &network, LABEL, setup).await;

    let running_revision = register_revision(&router, PLACED_NETWORK_MODE, setup).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": running_revision,
            "desiredCount": 1,
            "launchType": LAUNCH_TYPE,
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnets[0]],
                    "securityGroups": [network.task_group],
                    // The task's own public address, which is what makes the internet gateway its
                    // subnet routes through a path to the image's registry.
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [{
                "targetGroupArn": group,
                "containerName": CONTAINER,
                "containerPort": PORT,
            }],
        }),
        setup,
    )
    .await;

    // The service has to be SERVING before the refusal below means anything: its task runs, the
    // group holds it as a healthy `ip` target at the address the task's own interface carries, and
    // a client dialling the published address is answered by that container.
    let converged = poll_until_within(
        setup,
        "the service to run its task and its group to hold that task healthy",
        CONVERGENCE_BUDGET,
        || reading(&router, &group, setup),
        |reading| serving(reading, &running_revision),
    )
    .await;
    let (serving_task, serving_address) = running_task(&router, setup).await;
    assert_eq!(
        healthy_targets(&converged),
        vec![serving_address.clone()],
        "case {setup:?}: the healthy target is the task's own address, got {converged}"
    );
    still_answers_through_its_load_balancer(setup, &published).await;

    for row in &REFUSED {
        let case = row.case;
        let candidate = register_revision(&router, row.network_mode, case).await;
        let (code, message) = refusal(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": SERVICE,
                "taskDefinition": candidate,
            }),
            case,
        )
        .await;
        assert_eq!(
            code, "InvalidParameterException",
            "case {case:?}: expected the modelled InvalidParameterException, got {code:?} with \
             {message:?}"
        );
        let expected = unsupported_launch_type_message(LAUNCH_TYPE);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // Nothing of the refused request is written, and the service is still the one that was
        // serving: the same revision, the same task, the same healthy registration, and the same
        // answer to a client dialling the published address.
        let after = reading(&router, &group, case).await;
        assert!(
            serving(&after, &running_revision),
            "case {case:?}: a refused update leaves the service running {running_revision} with \
             its target healthy, got {after}"
        );
        let (task_now, address_now) = running_task(&router, case).await;
        assert_eq!(
            (task_now.as_str(), address_now.as_str()),
            (serving_task.as_str(), serving_address.as_str()),
            "case {case:?}: a refused update replaces no task, got {after}"
        );
        still_answers_through_its_load_balancer(case, &published).await;
    }

    // The attachment half of the same pairing, asked of the SAME live service: a group of the
    // target type its running revision's `awsvpc` mode does not register its tasks as is refused
    // for THAT, in the sentence that names the group, its type and the mode.
    let attaching = "attaching an instance target group to the live awsvpc service";
    let instance_group = target_group(
        &router,
        &network,
        &format!("{LABEL}-instance"),
        "instance",
        attaching,
    )
    .await;
    let (code, message) = refusal(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "loadBalancers": [{
                "targetGroupArn": instance_group,
                "containerName": CONTAINER,
                "containerPort": PORT,
            }],
        }),
        attaching,
    )
    .await;
    assert_eq!(
        code, "InvalidParameterException",
        "case {attaching:?}: expected the modelled InvalidParameterException, got {code:?} with \
         {message:?}"
    );
    let expected = pairing_message(&instance_group, "instance", PLACED_NETWORK_MODE);
    assert_eq!(
        message, expected,
        "case {attaching:?}: expected {expected:?}, got {message:?}"
    );
    let after = reading(&router, &group, attaching).await;
    assert!(
        serving(&after, &running_revision),
        "case {attaching:?}: a refused attachment leaves the service running {running_revision} \
         with its target healthy, got {after}"
    );
    still_answers_through_its_load_balancer(attaching, &published).await;

    // And the repaired candidate — a revision of the same family in the mode this service's
    // placement and its `ip` target group WERE validated for — is accepted, and the service rolls
    // onto it and keeps answering.
    let repaired = "the repaired awsvpc revision of the same family";
    let candidate = register_revision(&router, PLACED_NETWORK_MODE, repaired).await;
    assert_ne!(
        candidate, running_revision,
        "case {repaired:?}: the repaired candidate is another revision of the family"
    );
    let accepted = ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "taskDefinition": candidate,
        }),
        repaired,
    )
    .await;
    assert_eq!(
        accepted["service"]["taskDefinition"],
        json!(candidate),
        "case {repaired:?}: the accepted update answers the service on its new revision, got \
         {accepted}"
    );
    let rolled = poll_until_within(
        repaired,
        "the service to roll onto the repaired revision with a healthy target",
        CONVERGENCE_BUDGET,
        || reading(&router, &group, repaired),
        |reading| serving(reading, &candidate),
    )
    .await;
    let (_, address_now) = running_task(&router, repaired).await;
    assert_eq!(
        healthy_targets(&rolled),
        vec![address_now],
        "case {repaired:?}: the healthy target is the new task's own address, got {rolled}"
    );
    still_answers_through_its_load_balancer(repaired, &published).await;
}
