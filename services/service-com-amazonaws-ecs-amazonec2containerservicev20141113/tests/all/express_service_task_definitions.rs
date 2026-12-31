// SPDX-License-Identifier: CC0-1.0

//! The TASK DEFINITION an Express service's configurations run, driven end to end over HTTP.
//!
//! The rules under test:
//!
//! 1. EVERY active configuration of an Express service names the task definition it runs —
//!    `ExpressGatewayServiceConfiguration$taskDefinitionArn`: "The ARN of the task definition
//!    used by this service revision. This is present for all Express services and reflects
//!    the task definition in use, whether managed by Amazon ECS or provided by the customer."
//!    The one Amazon ECS manages is a REGISTERED revision: `DescribeTaskDefinition` answers
//!    for it, with the container the Express API publishes the service port on, the task size
//!    and roles the configuration states, and the architecture it runs on over the one
//!    operating system an Express service uses.
//! 2. A caller-managed revision has to publish that port: "The task definition must have a
//!    container named Main with a single TCP port mapping that includes a container port and
//!    port name. The task definition must also have FARGATE compatibility." A revision that
//!    does not is refused and no service is created.
//! 3. A request that names no scaling metric tracks the documented default
//!    (`ExpressGatewayScalingTarget$autoScalingMetric`: "The default metric used for an
//!    Express service is CPUUtilization") at the documented target value ("The default value
//!    for an Express service is 60").
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so nothing reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, list, ok, refusal, service, string, ACCOUNT, SIGNED_REGION};
use crate::express_gateway_services::{create_express, infrastructure_role};

/// The cluster every case is created in.
const CLUSTER: &str = "expresstds";

/// A public image, so no row's generated revision needs a principal to fetch it.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The container name the Express API publishes the service port on
/// (`CreateExpressGatewayService$taskDefinitionArn`: "a container named Main").
const MAIN: &str = "Main";

/// The documented defaults a generated revision carries where the request named nothing:
/// `cpu` "256 (.25 vCPU)", `memory` "512 MiB", `cpuArchitecture` "the default is X86_64",
/// the container port "defaults to 80", and the operating system family, which "for an
/// Express service is always LINUX".
const DEFAULT_CPU: &str = "256";
const DEFAULT_MEMORY: &str = "512";
const DEFAULT_ARCHITECTURE: &str = "X86_64";
const DEFAULT_CONTAINER_PORT: i64 = 80;
const OS_FAMILY: &str = "LINUX";

/// The ARN a revision of `family` carries at `revision`
/// (`arn:aws:ecs:<region>:<account>:task-definition/<family>:<revision>`).
fn revision_arn(family: &str, revision: i64) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:task-definition/{family}:{revision}")
}

/// The single active configuration of `service`, asserting there is exactly one.
fn only_configuration(service: &Value, case: &str) -> Value {
    let configurations = list(service, "activeConfigurations", case);
    assert_eq!(
        configurations.len(),
        1,
        "case {case:?}: expected exactly one active configuration, got {configurations:?}"
    );
    configurations[0].clone()
}

/// The task definition `reference` names, read back through the operation a client reads one
/// with.
async fn describe_revision(router: &MultiServiceRouter, reference: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": reference }),
        case,
    )
    .await;
    body["taskDefinition"].clone()
}

/// One row of the generated-revision table: which members the request names, and what the
/// revision Amazon ECS registers for it has to carry.
struct GeneratedCase {
    case: &'static str,
    /// The `cpuArchitecture` the request names, or `None` for the row proving its default.
    architecture: Option<&'static str>,
    /// The `primaryContainer$containerPort` it names, or `None` for the default.
    container_port: Option<i64>,
    /// The task size it names, or `None` for the documented defaults.
    cpu: Option<&'static str>,
    memory: Option<&'static str>,
    /// Whether the container carries an `awsLogsConfiguration`.
    logs: bool,
    expected_architecture: &'static str,
    expected_port: i64,
    expected_cpu: &'static str,
    expected_memory: &'static str,
}

#[tokio::test]
async fn every_configuration_names_the_task_definition_amazon_ecs_registered_for_it() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;

    // The rows differ along what the rule generalises over: the architecture the tasks run
    // on, the port the load balancer sends traffic to, the task size, and whether the
    // container configures a log destination.
    let rows = [
        GeneratedCase {
            case: "every member left to its documented default",
            architecture: None,
            container_port: None,
            cpu: None,
            memory: None,
            logs: false,
            expected_architecture: DEFAULT_ARCHITECTURE,
            expected_port: DEFAULT_CONTAINER_PORT,
            expected_cpu: DEFAULT_CPU,
            expected_memory: DEFAULT_MEMORY,
        },
        GeneratedCase {
            case: "the 64-bit ARM architecture on a named port",
            architecture: Some("ARM64"),
            container_port: Some(8080),
            cpu: None,
            memory: None,
            logs: false,
            expected_architecture: "ARM64",
            expected_port: 8080,
            expected_cpu: DEFAULT_CPU,
            expected_memory: DEFAULT_MEMORY,
        },
        GeneratedCase {
            case: "a larger task size, the architecture named explicitly",
            architecture: Some("X86_64"),
            container_port: Some(3000),
            cpu: Some("1024"),
            memory: Some("2048"),
            logs: true,
            expected_architecture: "X86_64",
            expected_port: 3000,
            expected_cpu: "1024",
            expected_memory: "2048",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("generated{index}");
        let mut container = json!({ "image": IMAGE });
        if let Some(port) = row.container_port {
            container["containerPort"] = json!(port);
        }
        if row.logs {
            container["awsLogsConfiguration"] =
                json!({ "logGroup": "/ecs/express", "logStreamPrefix": "ecs" });
        }
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": name.clone(),
            "infrastructureRoleArn": infrastructure_role(),
            "primaryContainer": container,
        });
        if let Some(architecture) = row.architecture {
            request["cpuArchitecture"] = json!(architecture);
        }
        if let Some(cpu) = row.cpu {
            request["cpu"] = json!(cpu);
        }
        if let Some(memory) = row.memory {
            request["memory"] = json!(memory);
        }
        let created = create_express(&router, request, case).await;

        // The configuration the create reports names the revision it runs: the FIRST
        // revision of the family this service's revisions are registered under.
        let configuration = only_configuration(&created, case);
        let reported = string(&configuration, "taskDefinitionArn", case);
        assert_eq!(
            reported,
            revision_arn(&name, 1),
            "case {case:?}: expected the configuration to name the revision Amazon ECS \
             registered for it, got {configuration}"
        );

        // ROUND TRIP: the describe of the Express service reports the same ARN, so the value
        // is stored rather than minted per answer.
        let read = ok(
            &router,
            "DescribeExpressGatewayService",
            json!({ "serviceArn": string(&created, "serviceArn", case) }),
            case,
        )
        .await;
        assert_eq!(
            string(&only_configuration(&read["service"], case), "taskDefinitionArn", case),
            reported,
            "case {case:?}: the describe must report the same task definition, got {read}"
        );

        // And the ARN names a REGISTERED revision: the task-definition operations answer for
        // it, with the container the Express API routes traffic to.
        let definition = describe_revision(&router, &reported, case).await;
        assert_eq!(
            string(&definition, "status", case),
            "ACTIVE",
            "case {case:?}: the generated revision must be usable, got {definition}"
        );
        assert_eq!(
            string(&definition, "networkMode", case),
            "awsvpc",
            "case {case:?}: an Express task runs with its own interface, got {definition}"
        );
        assert_eq!(
            string(&definition, "cpu", case),
            row.expected_cpu,
            "case {case:?}: expected the configuration's cpu on the revision, got {definition}"
        );
        assert_eq!(
            string(&definition, "memory", case),
            row.expected_memory,
            "case {case:?}: expected the configuration's memory on the revision, got \
             {definition}"
        );
        assert_eq!(
            string(&definition["runtimePlatform"], "cpuArchitecture", case),
            row.expected_architecture,
            "case {case:?}: expected the configuration's architecture on the revision, got \
             {definition}"
        );
        assert_eq!(
            string(&definition["runtimePlatform"], "operatingSystemFamily", case),
            OS_FAMILY,
            "case {case:?}: an Express service always runs Linux, got {definition}"
        );
        let compatibilities: Vec<String> = list(&definition, "compatibilities", case)
            .iter()
            .map(|entry| entry.as_str().unwrap_or_default().to_string())
            .collect();
        assert!(
            compatibilities.iter().any(|entry| entry == "FARGATE"),
            "case {case:?}: an Express revision has FARGATE compatibility, got \
             {compatibilities:?} in {definition}"
        );
        let containers = list(&definition, "containerDefinitions", case);
        assert_eq!(
            containers.len(),
            1,
            "case {case:?}: expected the one container the configuration describes, got \
             {definition}"
        );
        assert_eq!(
            string(&containers[0], "name", case),
            MAIN,
            "case {case:?}: expected the Main container, got {definition}"
        );
        assert_eq!(
            string(&containers[0], "image", case),
            IMAGE,
            "case {case:?}: expected the configuration's image, got {definition}"
        );
        let mappings = list(&containers[0], "portMappings", case);
        assert_eq!(
            mappings.len(),
            1,
            "case {case:?}: expected a single port mapping, got {definition}"
        );
        assert_eq!(
            mappings[0]["containerPort"].as_i64(),
            Some(row.expected_port),
            "case {case:?}: expected the port the load balancer sends traffic to, got \
             {definition}"
        );
        assert_eq!(
            string(&mappings[0], "protocol", case),
            "tcp",
            "case {case:?}: the service port is a TCP port, got {definition}"
        );
        assert!(
            !string(&mappings[0], "name", case).is_empty(),
            "case {case:?}: the mapping carries a port name, got {definition}"
        );
        // The log destination the request named, as the driver's own options spell it.
        let logging = &containers[0]["logConfiguration"];
        if row.logs {
            assert_eq!(
                string(logging, "logDriver", case),
                "awslogs",
                "case {case:?}: expected the awslogs driver, got {definition}"
            );
            assert_eq!(
                logging["options"]["awslogs-group"].as_str(),
                Some("/ecs/express"),
                "case {case:?}: expected the named log group, got {definition}"
            );
        } else {
            assert!(
                logging.is_null(),
                "case {case:?}: a container naming no log destination carries no log \
                 configuration, got {definition}"
            );
        }
    }
}

#[tokio::test]
async fn each_update_rolls_out_the_next_revision_of_the_services_own_family() {
    let router = service();
    let case = "an update per revision";
    create_cluster(&router, CLUSTER, case).await;
    let name = "rollingexpress";
    let created = create_express(
        &router,
        json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "infrastructureRoleArn": infrastructure_role(),
            "primaryContainer": { "image": IMAGE },
        }),
        case,
    )
    .await;
    let service_arn = string(&created, "serviceArn", case);
    assert_eq!(
        string(&only_configuration(&created, case), "taskDefinitionArn", case),
        revision_arn(name, 1),
        "case {case:?}: the create registers the first revision, got {created}"
    );

    // Each update renders a new configuration, so each names the NEXT revision of the same
    // family — and the one it rolls out is reported as the target configuration.
    for revision in 2..=3 {
        let body = ok(
            &router,
            "UpdateExpressGatewayService",
            json!({ "serviceArn": service_arn.clone(), "memory": format!("{}", 512 * revision) }),
            case,
        )
        .await;
        let target = &body["service"]["targetConfiguration"];
        assert_eq!(
            string(target, "taskDefinitionArn", case),
            revision_arn(name, revision),
            "case {case:?}: update {revision} must roll out revision {revision}, got {body}"
        );
        let definition = describe_revision(&router, &revision_arn(name, revision), case).await;
        assert_eq!(
            string(&definition, "memory", case),
            format!("{}", 512 * revision),
            "case {case:?}: the revision carries the memory the update named, got {definition}"
        );
    }
}

/// One row of the refusal table: a revision shaped so that it cannot serve an Express
/// service, and the sentence the refusal carries.
struct RefusedCase {
    case: &'static str,
    /// The `containerDefinitions` the revision is registered with.
    containers: Value,
    /// The `networkMode` it declares, which decides its Fargate compatibility.
    network_mode: &'static str,
    /// The message the Express create is refused with.
    message: &'static str,
}

/// The sentence a revision that publishes no service port is refused with (the member's own
/// rule), and the one a revision Fargate could not run is refused with.
const NO_MAIN_CONTAINER: &str = "Task definition must have a container named Main";
const NO_FARGATE_COMPATIBILITY: &str = "The task definition must have FARGATE compatibility.";

#[tokio::test]
async fn a_task_definition_that_publishes_no_service_port_is_refused() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;

    let main_mapping = json!({ "containerPort": 80, "name": "main", "protocol": "tcp" });
    // The rows differ along WHICH part of the rule the revision misses: the container's
    // name, the mapping's presence, its count, its protocol, its port name — and the
    // compatibility the revision as a whole has.
    let rows = [
        RefusedCase {
            case: "the only container is not the main one and publishes nothing",
            containers: json!([{ "name": "app", "image": IMAGE, "essential": true }]),
            network_mode: "awsvpc",
            message: NO_MAIN_CONTAINER,
        },
        RefusedCase {
            case: "the main container publishes no port at all",
            containers: json!([{ "name": MAIN, "image": IMAGE, "essential": true }]),
            network_mode: "awsvpc",
            message: NO_MAIN_CONTAINER,
        },
        RefusedCase {
            case: "the main container publishes two ports",
            containers: json!([{
                "name": MAIN,
                "image": IMAGE,
                "essential": true,
                "portMappings": [
                    { "containerPort": 80, "name": "main", "protocol": "tcp" },
                    { "containerPort": 8080, "name": "admin", "protocol": "tcp" },
                ],
            }]),
            network_mode: "awsvpc",
            message: NO_MAIN_CONTAINER,
        },
        RefusedCase {
            case: "the main container's one mapping is not TCP",
            containers: json!([{
                "name": MAIN,
                "image": IMAGE,
                "essential": true,
                "portMappings": [{ "containerPort": 80, "name": "main", "protocol": "udp" }],
            }]),
            network_mode: "awsvpc",
            message: NO_MAIN_CONTAINER,
        },
        RefusedCase {
            case: "the main container's one mapping carries no port name",
            containers: json!([{
                "name": MAIN,
                "image": IMAGE,
                "essential": true,
                "portMappings": [{ "containerPort": 80, "protocol": "tcp" }],
            }]),
            network_mode: "awsvpc",
            message: NO_MAIN_CONTAINER,
        },
        RefusedCase {
            case: "a main container that publishes its port on a revision Fargate cannot run",
            containers: json!([{
                "name": MAIN,
                "image": IMAGE,
                "essential": true,
                "portMappings": [main_mapping.clone()],
            }]),
            network_mode: "bridge",
            message: NO_FARGATE_COMPATIBILITY,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let family = format!("refusedexpress{index}");
        let mut registration = json!({
            "family": family.clone(),
            "networkMode": row.network_mode,
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": row.containers.clone(),
        });
        // "Fargate only supports network mode 'awsvpc'", so the row whose revision Fargate
        // cannot run asks to be validated against no launch type at all.
        if row.network_mode == "awsvpc" {
            registration["requiresCompatibilities"] = json!(["FARGATE"]);
        }
        let registered = ok(&router, "RegisterTaskDefinition", registration, case).await;
        let reference = string(&registered["taskDefinition"], "taskDefinitionArn", case);

        let name = format!("refused{index}");
        let (code, message) = refusal(
            &router,
            "CreateExpressGatewayService",
            json!({
                "cluster": CLUSTER,
                "serviceName": name.clone(),
                "infrastructureRoleArn": infrastructure_role(),
                "taskDefinitionArn": reference.clone(),
            }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("InvalidParameterException", row.message),
            "case {case:?}: unexpected refusal for {reference}"
        );

        // AWS creates nothing when it refuses: the name is still free, so the describe of
        // the service that would have been created resolves to nothing.
        let (status, body) = crate::ecs_wire::answered(
            &router,
            "DescribeExpressGatewayService",
            json!({
                "serviceArn": format!(
                    "arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{CLUSTER}/{name}"
                ),
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused create leaves no service behind, got {status} {body}"
        );
    }
}

#[tokio::test]
async fn a_task_definition_that_publishes_the_service_port_is_accepted() {
    let router = service();
    let case = "a caller-managed revision publishing the service port";
    create_cluster(&router, CLUSTER, case).await;
    let registered = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": "ownedexpress",
            "networkMode": "awsvpc",
            "cpu": "512",
            "memory": "1024",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": MAIN,
                "image": IMAGE,
                "essential": true,
                "portMappings": [{ "containerPort": 8080, "name": "main", "protocol": "tcp" }],
            }],
        }),
        case,
    )
    .await;
    let reference = string(&registered["taskDefinition"], "taskDefinitionArn", case);

    let created = create_express(
        &router,
        json!({
            "cluster": CLUSTER,
            "serviceName": "ownedexpress",
            "infrastructureRoleArn": infrastructure_role(),
            "taskDefinitionArn": reference.clone(),
        }),
        case,
    )
    .await;
    // The configuration runs the revision the request named, not one Amazon ECS rendered:
    // "whether managed by Amazon ECS or provided by the customer".
    assert_eq!(
        string(&only_configuration(&created, case), "taskDefinitionArn", case),
        reference,
        "case {case:?}: expected the caller's own revision, got {created}"
    );
}

/// One row of the scaling-target table.
struct ScalingCase {
    case: &'static str,
    /// The `scalingTarget` the request names, or `None` for the row naming none at all.
    target: Option<Value>,
    expected_metric: &'static str,
    expected_value: i64,
}

#[tokio::test]
async fn the_scaling_target_takes_the_metric_and_value_amazon_ecs_documents() {
    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;

    // The rows differ along which members of the target the request names: none of it, the
    // counts only, the metric only, and the value only.
    let rows = [
        ScalingCase {
            case: "no scaling target at all",
            target: None,
            expected_metric: "AVERAGE_CPU",
            expected_value: 60,
        },
        ScalingCase {
            case: "a target naming only the task counts",
            target: Some(json!({ "minTaskCount": 1, "maxTaskCount": 4 })),
            expected_metric: "AVERAGE_CPU",
            expected_value: 60,
        },
        ScalingCase {
            case: "a target naming another metric",
            target: Some(json!({ "autoScalingMetric": "AVERAGE_MEMORY" })),
            expected_metric: "AVERAGE_MEMORY",
            expected_value: 60,
        },
        ScalingCase {
            case: "a target naming its own value",
            target: Some(json!({ "autoScalingTargetValue": 35 })),
            expected_metric: "AVERAGE_CPU",
            expected_value: 35,
        },
        ScalingCase {
            case: "a target naming the requests each task serves",
            target: Some(json!({
                "autoScalingMetric": "REQUEST_COUNT_PER_TARGET",
                "autoScalingTargetValue": 1000,
            })),
            expected_metric: "REQUEST_COUNT_PER_TARGET",
            expected_value: 1000,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": format!("scaling{index}"),
            "infrastructureRoleArn": infrastructure_role(),
            "primaryContainer": { "image": IMAGE },
        });
        if let Some(target) = row.target.clone() {
            request["scalingTarget"] = target;
        }
        let created = create_express(&router, request, case).await;
        let configuration = only_configuration(&created, case);
        let reported = &configuration["scalingTarget"];
        assert_eq!(
            string(reported, "autoScalingMetric", case),
            row.expected_metric,
            "case {case:?}: unexpected scaling metric in {configuration}"
        );
        assert_eq!(
            reported["autoScalingTargetValue"].as_i64(),
            Some(row.expected_value),
            "case {case:?}: unexpected scaling target value in {configuration}"
        );
    }
}
