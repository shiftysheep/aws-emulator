// SPDX-License-Identifier: CC0-1.0

//! WHICH Region's registry a placement with no route off its VPC can fetch from — driven end to
//! end over the shared wire harness in [`crate::ecs_wire`], with Amazon EC2 and Amazon ECR
//! mounted beside this service on the same engine, so every subnet, VPC endpoint, repository and
//! image is created through the owning service's OWN API rather than written into a store by
//! hand.
//!
//! The rule under test: a VPC endpoint is created for ONE endpoint service, and an AWS endpoint
//! service is a Region's own (`VpcEndpoint$serviceName` is "the name of the service to which the
//! endpoint is associated", spelled `com.amazonaws.<region>.<service>`), so the Amazon ECR
//! endpoints of a VPC carry the pull of an image held in THAT Region's registry alone. A task
//! whose image reference names another Region's registry host has no endpoint for it and no
//! route to reach one, so its fetch reaches nothing: Amazon ECS stops the task with the
//! `TaskStopCode` member for a task that failed before its containers started and a
//! `Task$stoppedReason` ("The reason that the task was stopped") carrying the container
//! runtime's `CannotPullContainerError` for a connection that TIMED OUT, which classes the stop
//! as the task's own networking rather than as anything the registry answered.
//!
//! That distinction is the point of the table: a fetch the placement cannot carry and a fetch the
//! registry ANSWERED are two different failures, and the rows below differ along what decides
//! which of the two a task earns —
//!
//! * the Region of the registry the image reference names: the endpoints' own Region and three
//!   other Regions, each on another continent;
//! * the Region the VPC's endpoints were created for: the task's own, and another Region's —
//!   which an INTERFACE endpoint may name (`CreateVpcEndpointRequest$ServiceRegion`) while the
//!   Amazon S3 GATEWAY endpoint the image layers come through may not, so a placement with no
//!   route off the VPC reaches no other Region's registry either way;
//! * whether the placement has a route off the VPC at all, which reaches every Region's registry
//!   and leaves the fetch to the registry to answer.
//!
//! Nothing here reaches into either state struct: every value asserted is read back through
//! `DescribeTasks`, and the network and the registry are the other services' own.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ec2, ec2_element, emulator_with_ec2, list, string, ACCOUNT};
use crate::image_pull_placement::{
    ecr_image_in, network, push_ecr_image, register, run_in, settled, subnet, vpc_endpoint,
    vpc_endpoint_of_region, CLUSTER, RUNNING, STOPPED,
};

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of
/// (`smithy_query(query="shape",shape="TaskStopCode")`).
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The error class a container runtime reports a failed image fetch under, which is the fixed
/// part of every `stoppedReason` below.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// What the stop of a task whose fetch reached NOTHING names, and the stop of one whose fetch
/// the registry answered never does: the task's own networking, which is what an operator has to
/// look at when the attempt timed out. Matched without regard to case, as the classification
/// rather than one sentence's capitalisation is what the rule is about.
const NETWORK_CONFIGURATION: &str = "network configuration";

/// What the registry answers a reference it holds nothing for, which is the OTHER failure the
/// rows below separate from the one above: an answer about the image, not about the path to it.
const NOT_FOUND: &str = "not found";

/// The three endpoints Amazon ECR is reached through with no route off the VPC at all (Amazon
/// ECR User Guide, "Amazon ECR interface VPC endpoints"): interface endpoints for the ECR API
/// and its Docker registry, and a gateway endpoint for Amazon S3, which the image layers come
/// from.
const ECR_ENDPOINTS: [(&str, &str); 3] = [
    ("ecr.api", "Interface"),
    ("ecr.dkr", "Interface"),
    ("s3", "Gateway"),
];

/// A Region other than the signed one, in another continent — the Region whose endpoints the
/// second VPC below holds, and one the rows address a registry in.
const OTHER_REGION: &str = "us-east-1";

/// Two further Regions a row addresses a registry in, each on another continent again: what the
/// rule turns on is the Region the registry host names, so the rows span that value rather than
/// one neighbour of the signed Region.
const FAR_REGIONS: [&str; 2] = ["eu-central-1", "ap-southeast-2"];

/// What the fetch of one row's task reached, which is what its stop reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reached {
    /// The registry served the image: the task runs.
    TheImage,
    /// The path carried the fetch and the REGISTRY answered it — here with nothing for the
    /// reference, because the repository is held in the signed Region's registry alone. A
    /// failure about the image, so the stop names no network configuration.
    TheRegistry,
    /// Nothing answered: the placement has no endpoint for that registry and no route to reach
    /// one, so the attempt timed out and the stop names the task's network configuration.
    Nothing,
}

/// The network the rows place tasks into: the shared image-fetch estate
/// ([`crate::image_pull_placement::network`], whose subnet routed to an internet gateway is the
/// row with a path off the VPC), plus two VPCs with no route off them at all — one holding the
/// Amazon ECR endpoints of the SIGNED Region, one holding the endpoints of another Region.
struct Estate {
    /// A subnet whose route table sends `0.0.0.0/0` to an attached internet gateway.
    routed_by_gateway: String,
    /// A subnet of a VPC that holds the three Amazon ECR endpoints of the signed Region and has
    /// no route off the VPC.
    home_endpoints: String,
    /// The same, for a VPC whose Amazon ECR interface endpoints are those of [`OTHER_REGION`]
    /// instead — a service of another Region an interface endpoint may be created for
    /// (`CreateVpcEndpointRequest$ServiceRegion`, "the Region where the service is hosted").
    other_region_endpoints: String,
}

/// Build that estate through Amazon EC2's own API.
async fn estate(router: &MultiServiceRouter) -> Estate {
    let case = "estate";
    let shared = network(router).await;

    let home_endpoints = endpoint_vpc(router, "10.98.0.0/16", None, case).await;
    let other_region_endpoints =
        endpoint_vpc(router, "10.99.0.0/16", Some(OTHER_REGION), case).await;
    Estate {
        routed_by_gateway: shared.routed_by_gateway,
        home_endpoints,
        other_region_endpoints,
    }
}

/// One VPC of `cidr_block` with a subnet and the three Amazon ECR endpoints, and no route off
/// the VPC: the subnet is associated with no route table of its own, so the VPC's MAIN table
/// applies, which carries the local route alone.
///
/// `interface_region` is the Region the INTERFACE endpoints are created for — the signed Region
/// when it is `None`. The Amazon S3 endpoint is a GATEWAY endpoint and is always created for
/// this Region: a gateway endpoint reaches its service through that service's prefix list in the
/// route tables of the service's own Region, so Amazon EC2 admits no gateway endpoint to another
/// Region's service at all ([`crate::ecs_wire`]'s EC2 service refuses the create), which is
/// itself why no placement without a route off the VPC reaches another Region's registry: the
/// layers of an image come from Amazon S3 in the registry's own Region.
async fn endpoint_vpc(
    router: &MultiServiceRouter,
    cidr_block: &str,
    interface_region: Option<&str>,
    case: &str,
) -> String {
    let vpc = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", cidr_block)], case).await,
        "vpcId",
        case,
    );
    let placed_in = cidr_block.replace("0.0/16", "0.0/20");
    let subnet_id = subnet(router, &vpc, &placed_in, "a", case).await;
    for (service, endpoint_type) in ECR_ENDPOINTS {
        match interface_region.filter(|_| endpoint_type == "Interface") {
            None => vpc_endpoint(router, &vpc, &subnet_id, service, endpoint_type, case).await,
            Some(region) => {
                vpc_endpoint_of_region(
                    router,
                    &vpc,
                    &subnet_id,
                    region,
                    service,
                    endpoint_type,
                    case,
                )
                .await
            }
        }
    }
    subnet_id
}

/// The `stoppedReason` of `task`, read back through `DescribeTasks`.
fn stopped_reason(task: &Value, case: &str) -> String {
    string(task, "stoppedReason", case)
}

/// Assert that `task` is the terminal stop of a task that never ran, whichever of the two
/// failures it earned: a task Amazon ECS could not start has that stop code, carries the
/// runtime's error class for the reference it could not fetch, and — having never run — has no
/// `startedAt` and containers with no `exitCode`.
fn assert_failed_to_start(task: &Value, image: &str, case: &str) {
    assert_eq!(
        string(task, "lastStatus", case),
        STOPPED,
        "case {case:?}: expected a task that could not fetch {image} to be {STOPPED}, got {task}"
    );
    assert_eq!(
        string(task, "stopCode", case),
        TASK_FAILED_TO_START,
        "case {case:?}: expected stopCode {TASK_FAILED_TO_START}, got {task}"
    );
    let reason = stopped_reason(task, case);
    assert!(
        reason.contains(CANNOT_PULL) && reason.contains(image),
        "case {case:?}: expected the stoppedReason to report {CANNOT_PULL} for {image}, got \
         {reason:?}"
    );
    assert!(
        task["startedAt"].is_null(),
        "case {case:?}: expected no startedAt on a task that never ran, got {task}"
    );
    for reported in list(task, "containers", case) {
        assert!(
            reported["exitCode"].is_null(),
            "case {case:?}: expected no exitCode on a container that never ran, got {reported}"
        );
    }
}

/// The whole table: the Region of the registry the image names, the placement, and what the
/// fetch reached from there.
#[tokio::test]
async fn the_endpoints_region_decides_which_registry_a_placement_can_fetch_from() {
    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, "region").await;
    // The repository and its one image are held in the SIGNED Region's registry: the rows differ
    // in the Region their reference addresses, so every other Region's registry holds nothing
    // for it — which is exactly the answer a row whose path IS open gets back.
    push_ecr_image(&router, "region").await;
    let estate = estate(&router).await;

    // (case, the Region of the registry the image names, the subnet, the public address, what
    //  the fetch reached)
    let rows: [(&str, &str, &str, &str, Reached); 7] = [
        (
            "the endpoints' own Region, reached with no route off the VPC",
            crate::ecs_wire::SIGNED_REGION,
            &estate.home_endpoints,
            "DISABLED",
            Reached::TheImage,
        ),
        (
            "another Region's registry, endpoints of the task's own Region",
            OTHER_REGION,
            &estate.home_endpoints,
            "DISABLED",
            Reached::Nothing,
        ),
        (
            "another continent's Region, endpoints of the task's own Region",
            FAR_REGIONS[0],
            &estate.home_endpoints,
            "DISABLED",
            Reached::Nothing,
        ),
        (
            "a third continent's Region, endpoints of the task's own Region",
            FAR_REGIONS[1],
            &estate.home_endpoints,
            "DISABLED",
            Reached::Nothing,
        ),
        (
            "the task's own Region, endpoints of another Region only",
            crate::ecs_wire::SIGNED_REGION,
            &estate.other_region_endpoints,
            "DISABLED",
            Reached::Nothing,
        ),
        (
            "another Region's registry, the ECR interface endpoints of THAT Region",
            OTHER_REGION,
            &estate.other_region_endpoints,
            "DISABLED",
            Reached::Nothing,
        ),
        (
            "another Region's registry over a route to the internet",
            OTHER_REGION,
            &estate.routed_by_gateway,
            "ENABLED",
            Reached::TheRegistry,
        ),
    ];

    // Every revision is registered and every task launched first, and the tasks are read
    // afterwards: each settles on its own clock, so the whole table costs one fetch attempt
    // rather than one per row.
    let mut launched = Vec::new();
    for (ordinal, (case, region, subnet_id, assign_public_ip, reached)) in
        rows.into_iter().enumerate()
    {
        let image = ecr_image_in(region);
        let family = format!("regionrow{ordinal}");
        register(&router, &family, &image, case).await;
        let subnets = [subnet_id.to_string()];
        let task_arn = run_in(&router, &family, &subnets, assign_public_ip, case).await;
        launched.push((case, image, task_arn, reached));
    }
    // The rows whose fetch something ANSWERED are read first: a row that reached nothing is one
    // Amazon ECS waits the attempt out before it stops the task
    // (`state::FAILED_IMAGE_FETCH_TIMEOUT`), so reading those first would hold this loop past
    // the work the running task was placed to do and read it after it had finished it.
    launched.sort_by_key(|(_, _, _, reached)| *reached == Reached::Nothing);

    for (case, image, task_arn, reached) in launched {
        let task = settled(&router, &task_arn, case).await;
        match reached {
            Reached::TheImage => {
                assert_eq!(
                    string(&task, "lastStatus", case),
                    RUNNING,
                    "case {case:?}: expected a task that can fetch {image} to reach {RUNNING}, \
                     got {task}"
                );
                assert!(
                    task["stopCode"].is_null(),
                    "case {case:?}: expected no stopCode on a running task, got {task}"
                );
            }
            Reached::TheRegistry => {
                assert_failed_to_start(&task, &image, case);
                let reason = stopped_reason(&task, case);
                assert!(
                    reason.contains(NOT_FOUND),
                    "case {case:?}: expected the stoppedReason to report what the registry \
                     answered ({NOT_FOUND:?}) for {image}, got {reason:?}"
                );
                assert!(
                    !reason.to_lowercase().contains(NETWORK_CONFIGURATION),
                    "case {case:?}: expected a fetch the registry ANSWERED to name no \
                     {NETWORK_CONFIGURATION:?} for {image}, got {reason:?}"
                );
            }
            Reached::Nothing => {
                assert_failed_to_start(&task, &image, case);
                let reason = stopped_reason(&task, case);
                assert!(
                    reason.to_lowercase().contains(NETWORK_CONFIGURATION),
                    "case {case:?}: expected a fetch nothing answered to name the task's \
                     {NETWORK_CONFIGURATION:?} for {image}, got {reason:?}"
                );
                assert!(
                    !reason.contains(NOT_FOUND),
                    "case {case:?}: expected a fetch nothing answered to report no answer about \
                     the image itself for {image}, got {reason:?}"
                );
                // The registry host the reference names is what the attempt dialled, so the
                // reason names THAT host rather than the one of the Region the task runs in.
                let host = format!("{ACCOUNT}.dkr.ecr.");
                assert!(
                    reason.matches(host.as_str()).count() >= 2,
                    "case {case:?}: expected the stoppedReason to name the registry host the \
                     reference carries, got {reason:?}"
                );
            }
        }
    }
}
