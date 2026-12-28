// SPDX-License-Identifier: CC0-1.0

//! What the HOST a task is placed on decides about that task: who fetches the images its
//! containers run, and how many of its tasks can hold an elastic network interface of their own.
//!
//! Driven end to end over the shared wire harness in [`crate::ecs_wire`], with the Amazon EC2
//! service mounted beside this one on ONE engine — so the capacity every case places onto is an
//! instance LAUNCHED through EC2's own API into the cluster the documented way ("echo
//! ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config" in its user data), the network it sits in is
//! created through that API too, and every value asserted is read back through `RunTask` and
//! `DescribeTasks`.
//!
//! # The rules under test
//!
//! 1. > A container's image is fetched before the container starts, and the fetch is made by
//! >   whatever RUNS the container: for a task placed on a container instance of the cluster
//! >   that is the Amazon ECS container agent on that machine — "the EC2 launch type runs your
//! >   tasks on Amazon EC2 instances registered to your cluster" — which pulls over the
//! >   MACHINE's own network interface, while the interface an `awsvpc` task is allocated
//! >   carries the task's own traffic. So a task placed on a registered container instance
//! >   starts whatever path off the VPC the subnet its own interface sits in has, and a task on
//! >   capacity AWS owns — which runs on no machine of the account — is fetched over that
//! >   interface and is stopped with `Task$stopCode` `TaskFailedToStart` and the runtime's
//! >   `CannotPullContainerError` when it has no path to the registry.
//!
//! 2. > "If the network mode is `awsvpc`, the task is allocated an elastic network interface"
//! >   (`RegisterTaskDefinition$networkMode`), and that interface is one of the host's: an
//! >   instance offers its tasks one fewer interface than its instance type supports — the
//! >   machine's own primary interface is not one of them — so once that many such tasks are
//! >   running on it, a further one is placed nowhere and `RunTask` answers the `Failure` the
//! >   host earned, naming it by its id alone with the structured `RESOURCE:ENI` reason. A task
//! >   that shares its host's network holds no interface of its own and is placed all the same.
//!
//! # What the rows span
//!
//! Rule 1: the launch type the task runs under (`EC2`, whose host fetches, and `FARGATE`, which
//! has none), and the network mode its revision declares (`awsvpc`, which gives the task its own
//! interface, and `bridge`, which does not) — every row placed in the SAME subnet, which has no
//! route off the VPC at all, so what the rows differ in is who makes the fetch.
//!
//! Rule 2: the instance type the host is, whose supported interface count the expectation is
//! read from through Amazon EC2's own `DescribeInstanceTypes` rather than written here — two
//! types with different counts — beside the task that needs no interface of its own.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, list, ok, poll_until, string, ACCOUNT, SIGNED_REGION,
};

/// The AMI every launch boots. Well-formed, which is all a launch needs: which AMI carries the
/// container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The container every revision below runs, and the image it starts from: a release the one
/// public gallery this emulator serves holds, whose own program keeps running — so a task that
/// starts stays `RUNNING` to be read.
const CONTAINER: &str = "web";
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The memory that container is presented, small enough that every host below has room for
/// every task its interfaces admit.
const CONTAINER_MEMORY: i64 = 64;

/// `Task$lastStatus` of a task that has started, and of one that has stopped.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of at all
/// (`smithy_query(query="shape", shape="TaskStopCode")`).
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The class the container runtime words a fetch it could not make as, which the
/// `stoppedReason` of such a task carries.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// `Failure$reason` of a placement a host could not take for want of an elastic network
/// interface: the structured `RESOURCE:<name>` code over the interfaces' own resource name, and
/// the `Failure$detail` Amazon ECS states beside it. Spelled out here rather than imported, so a
/// wrong constant in the implementation cannot make this suite pass.
const RESOURCE_ENI: &str = "RESOURCE:ENI";
const INTERFACE_LIMIT_DETAIL: &str = "Instance network interface limit exceeded.";

/// A router carrying this service and Amazon EC2 over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// The host one launched instance gave a cluster, as the cluster REPORTS it.
struct Host {
    /// The container-instance ARN `ListContainerInstances` reports for it.
    arn: String,
    /// The subnet the machine was launched into, which an `awsvpc` placement names.
    subnet: String,
}

impl Host {
    /// The container-instance ARN a `Failure` about this host names it by: the id alone under
    /// the resource type, with no cluster segment.
    fn failure_arn(&self) -> String {
        let id = self.arn.rsplit('/').next().unwrap_or_default();
        format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:container-instance/{id}")
    }
}

/// Create the cluster and a VPC with ONE subnet whose route table carries no route off the VPC,
/// launch one instance of `instance_type` into the cluster the documented way, and wait until
/// the cluster reports the capacity its agent registered.
async fn host(
    router: &MultiServiceRouter,
    cluster: &str,
    cidr: &str,
    instance_type: &str,
    case: &str,
) -> Host {
    use ::base64::Engine as _;

    create_cluster(router, cluster, case).await;
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", cidr)], case).await,
        "vpcId",
        case,
    );
    let subnet_cidr = cidr.replace("/16", "/20");
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", subnet_cidr.as_str()),
                ("AvailabilityZone", format!("{SIGNED_REGION}a").as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
    ));
    ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", instance_type),
            ("SubnetId", subnet.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        case,
    )
    .await;
    // The agent on the instance registers it on its own clock, so the cluster is polled for the
    // capacity rather than waited on for a span.
    let listed = poll_until(
        case,
        "the launched instance to register as container-instance capacity",
        || {
            ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": cluster }),
                case,
            )
        },
        |body| {
            body["containerInstanceArns"]
                .as_array()
                .is_some_and(|arns| arns.len() == 1)
        },
    )
    .await;
    let arn = list(&listed, "containerInstanceArns", case)
        .into_iter()
        .next()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: expected the one host back, got {listed}"));
    Host { arn, subnet }
}

/// Register one revision of `family` in `network_mode` for `launch_type`, and answer its name.
async fn revision(
    router: &MultiServiceRouter,
    family: &str,
    network_mode: &str,
    fargate: bool,
    case: &str,
) -> String {
    let mut request = json!({
        "family": family,
        "networkMode": network_mode,
        "containerDefinitions": [{
            "name": CONTAINER,
            "image": IMAGE,
            "essential": true,
            "memory": CONTAINER_MEMORY,
        }],
    });
    if fargate {
        request["requiresCompatibilities"] = json!(["FARGATE"]);
        request["cpu"] = json!("256");
        request["memory"] = json!("512");
    }
    ok(router, "RegisterTaskDefinition", request, case).await;
    family.to_string()
}

/// Place `count` tasks of `family` into `cluster`, in `subnet` where the revision needs one, and
/// answer what `RunTask` said.
async fn run_tasks(
    router: &MultiServiceRouter,
    cluster: &str,
    family: &str,
    count: i64,
    placement: Option<&str>,
    fargate: bool,
    case: &str,
) -> Value {
    let mut request = json!({
        "cluster": cluster,
        "taskDefinition": family,
        "launchType": if fargate { "FARGATE" } else { "EC2" },
        "count": count,
    });
    if let Some(subnet) = placement {
        request["networkConfiguration"] = json!({
            "awsvpcConfiguration": { "subnets": [subnet] },
        });
    }
    ok(router, "RunTask", request, case).await
}

/// One task as `DescribeTasks` reports it, once `settled` holds of it.
async fn settled_task(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    what: &str,
    case: &str,
    settled: impl Fn(&Value) -> bool,
) -> Value {
    let read = poll_until(
        case,
        what,
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [task_arn] }),
                case,
            )
        },
        |body| settled(&body["tasks"][0]),
    )
    .await;
    list(&read, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one task back, got {read}"))
}

/// One row of rule 1's table.
struct FetchRow {
    case: &'static str,
    /// Whether the task runs on capacity AWS owns rather than on the cluster's own host.
    fargate: bool,
    /// The network mode its revision declares.
    network_mode: &'static str,
    /// Whether the task is expected to START — or to be stopped before its containers ran.
    starts: bool,
}

const FETCH_ROWS: &[FetchRow] = &[
    FetchRow {
        case: "an awsvpc task on the cluster's own host",
        fargate: false,
        network_mode: "awsvpc",
        starts: true,
    },
    FetchRow {
        case: "a task sharing its host's network on that same host",
        fargate: false,
        network_mode: "bridge",
        starts: true,
    },
    FetchRow {
        case: "a task on capacity AWS owns, fetched over its own interface",
        fargate: true,
        network_mode: "awsvpc",
        starts: false,
    },
];

/// RULE 1: the images of a task placed on a container instance are fetched by the agent on that
/// machine, so such a task starts out of a subnet with no path off the VPC — while a task on
/// capacity AWS owns is fetched over its own interface and is stopped for the path it has not
/// got.
#[tokio::test]
async fn a_hosted_tasks_images_are_fetched_by_the_agent_on_its_host() {
    let cluster = "hostfetch";
    let router = emulator();
    let host = host(&router, cluster, "10.91.0.0/16", "t3.micro", "fetch").await;

    for (index, row) in FETCH_ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("hostfetch-{index}");
        revision(&router, &family, row.network_mode, row.fargate, case).await;
        let placement = (row.network_mode == "awsvpc").then_some(host.subnet.as_str());
        let placed = run_tasks(
            &router,
            cluster,
            &family,
            1,
            placement,
            row.fargate,
            case,
        )
        .await;
        let tasks = list(&placed, "tasks", case);
        assert_eq!(
            tasks.len(),
            1,
            "case {case:?}: expected RunTask to place one task, got {placed}"
        );
        let task_arn = string(&tasks[0], "taskArn", case);

        if row.starts {
            let running = settled_task(
                &router,
                cluster,
                &task_arn,
                "the task to report lastStatus RUNNING",
                case,
                |task| task["lastStatus"] == json!(RUNNING),
            )
            .await;
            assert_eq!(
                string(&running, "containerInstanceArn", case),
                host.arn,
                "case {case:?}: expected the task to run on the cluster's own host, got {running}"
            );
            continue;
        }

        let stopped = settled_task(
            &router,
            cluster,
            &task_arn,
            "the task to report lastStatus STOPPED",
            case,
            |task| task["lastStatus"] == json!(STOPPED),
        )
        .await;
        assert_eq!(
            string(&stopped, "stopCode", case),
            TASK_FAILED_TO_START,
            "case {case:?}: expected the stop of a task whose containers never started, got \
             {stopped}"
        );
        let reason = string(&stopped, "stoppedReason", case);
        assert!(
            reason.contains(CANNOT_PULL) && reason.contains(IMAGE),
            "case {case:?}: expected the runtime's {CANNOT_PULL} for {IMAGE}, got {reason:?}"
        );
    }
}

/// How many network interfaces `instance_type` supports, read through Amazon EC2's OWN
/// `DescribeInstanceTypes`: `NetworkInfo$MaximumNetworkInterfaces` is "the maximum number of
/// network interfaces for the instance type", which is the figure a host's interface ceiling is
/// derived from — so the expectation below is that service's answer rather than a number written
/// here.
async fn supported_interfaces(router: &MultiServiceRouter, instance_type: &str, case: &str) -> i64 {
    let described = ec2_form(
        router,
        "DescribeInstanceTypes",
        &[("InstanceType.1", instance_type)],
        case,
    )
    .await;
    ec2_element(&described, "maximumNetworkInterfaces", case)
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a count, got {described}"))
}

/// The instance types rule 2 is read over: two with different published interface counts, so
/// the ceiling follows the TYPE rather than being one number for every host.
const HOST_TYPES: [&str; 2] = ["t3.micro", "m5ad.large"];

/// RULE 2: an `awsvpc` task holds one of its host's elastic network interfaces, so a host takes
/// as many of them as its type supports beside its own primary interface and no more — the next
/// such run is placed nowhere and reports that host short of its interfaces — while a task that
/// shares its host's network holds none and is placed all the same.
#[tokio::test]
async fn a_hosts_interfaces_bound_the_awsvpc_tasks_it_takes() {
    for (index, instance_type) in HOST_TYPES.iter().enumerate() {
        let case = *instance_type;
        let cluster = format!("hostenis-{index}");
        let router = emulator();
        let cidr = format!("10.{}.0.0/16", 100 + index);
        let host = host(&router, &cluster, &cidr, instance_type, case).await;
        let supported = supported_interfaces(&router, instance_type, case).await;
        let capacity = supported - 1;
        assert!(
            capacity >= 1,
            "case {case:?}: expected the type to support an interface for a task, got {supported}"
        );

        let family = revision(&router, &format!("hostenis-{index}"), "awsvpc", false, case).await;
        let placed = run_tasks(
            &router,
            &cluster,
            &family,
            capacity,
            Some(&host.subnet),
            false,
            case,
        )
        .await;
        let tasks = list(&placed, "tasks", case);
        assert_eq!(
            tasks.len() as i64,
            capacity,
            "case {case:?}: expected the host to take {capacity} task(s), got {placed}"
        );
        for task in &tasks {
            let task_arn = string(task, "taskArn", case);
            settled_task(
                &router,
                &cluster,
                &task_arn,
                "the task to report lastStatus RUNNING",
                case,
                |task| task["lastStatus"] == json!(RUNNING),
            )
            .await;
        }

        // The task PAST that ceiling: placed nowhere, with the host reported short of the
        // resource its interfaces are.
        let refused = run_tasks(
            &router,
            &cluster,
            &family,
            1,
            Some(&host.subnet),
            false,
            case,
        )
        .await;
        assert!(
            list(&refused, "tasks", case).is_empty(),
            "case {case:?}: expected no task placed past the host's interfaces, got {refused}"
        );
        let failures = list(&refused, "failures", case);
        let reasons: Vec<(String, String, String)> = failures
            .iter()
            .map(|failure| {
                (
                    string(failure, "arn", case),
                    string(failure, "reason", case),
                    string(failure, "detail", case),
                )
            })
            .collect();
        assert_eq!(
            reasons,
            vec![(
                host.failure_arn(),
                RESOURCE_ENI.to_string(),
                INTERFACE_LIMIT_DETAIL.to_string()
            )],
            "case {case:?}: expected the host reported short of its interfaces, got {refused}"
        );

        // And the task that needs none of them: the ceiling is about the interfaces a host
        // hands out, not about what it can run.
        let shared = revision(
            &router,
            &format!("hostshared-{index}"),
            "bridge",
            false,
            case,
        )
        .await;
        let placed = run_tasks(&router, &cluster, &shared, 1, None, false, case).await;
        let tasks = list(&placed, "tasks", case);
        assert_eq!(
            tasks.len(),
            1,
            "case {case:?}: expected a task needing no interface of its own to be placed, got \
             {placed}"
        );
        let task_arn = string(&tasks[0], "taskArn", case);
        settled_task(
            &router,
            &cluster,
            &task_arn,
            "the task to report lastStatus RUNNING",
            case,
            |task| task["lastStatus"] == json!(RUNNING),
        )
        .await;
    }
}
