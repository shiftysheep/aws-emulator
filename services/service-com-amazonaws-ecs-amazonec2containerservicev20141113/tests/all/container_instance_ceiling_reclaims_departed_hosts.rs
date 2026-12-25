// SPDX-License-Identifier: CC0-1.0

//! What a cluster reports as capacity once this emulator already holds as many
//! container-instance registrations as it holds at once, driven over the shared wire harness in
//! [`crate::ecs_wire`] with the Amazon EC2 service mounted beside this one on the same engine.
//!
//! # The rule under test
//!
//! > **A cluster reports the capacity its machines really give it.** A registration is the agent
//! > on a machine that is THERE reporting in — `RegisterContainerInstance` "registers an EC2
//! > instance into the specified cluster" and is "only used by the Amazon ECS agent" — while
//! > `ContainerInstance$status` documents `INACTIVE` as what a deregistration leaves ("the
//! > instance then transitions to an `INACTIVE` status"), which is capacity of no cluster:
//! > "the `ACTIVE` status indicates that the container instance can accept tasks", and
//! > `ContainerInstance$agentConnected` that "only instances connected to an agent can accept
//! > task placement requests". So how many registrations this emulator HOLDS is a bound on the
//! > store and never a rule about which machine gets to be capacity: the room for a machine that
//! > has just reported in is RECLAIMED from the registrations of hosts that are GONE, and only
//! > from those — a store holding that many LIVE registrations still refuses a further one
//! > exactly as it did.
//!
//! That is the reading [`crate::container_run_ceiling`] holds this crate's other ceiling to. A
//! bound charged to the NEWEST arrival instead would leave a cluster whose Auto Scaling group has
//! really brought a machine up reporting no capacity at all, with nothing refused anywhere: a
//! client polling `ListContainerInstances` for the host its capacity provider launched would wait
//! for a registration that is never written, and `RunTask` through that provider's own strategy
//! would have nothing to place on.
//!
//! The rows differ along what the rule generalises over: HOW the registration arrives — the
//! agent's own call, and the machine the account LAUNCHED into the cluster, whose registration no
//! call of anybody's makes — and the state of the records already held (the ceiling's worth of
//! live hosts, and a ceiling holding a host that is gone).
//!
//! Nothing here reaches into a state struct: the cluster, the registrations and the
//! deregistrations go through the Amazon ECS front door, the machine through Amazon EC2's own
//! `RunInstances`, and every value asserted is read back through `ListContainerInstances` and
//! `DescribeContainerInstances`. The one wait polls for its CONDITION until a generous deadline
//! passes and asserts nothing about how long it took.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::MAX_CONTAINER_INSTANCES;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, emulator_with_ec2, identity_document,
    identity_document_signature, list, ok, poll_until, refusal, register_instance, string,
    SIGNED_REGION,
};

/// The cluster every machine of this suite joins.
const CLUSTER: &str = "ceilingcapacity";

/// `ContainerInstance$status` of a registered instance.
const ACTIVE: &str = "ACTIVE";

/// The modelled error Amazon ECS refuses a request it will not serve at all with.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The AMI the launched machine boots. Well-formed, which is all a launch needs: which AMI
/// carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The network the launched machine comes up in.
const VPC_CIDR: &str = "10.84.0.0/16";
const SUBNET_CIDR: &str = "10.84.0.0/20";

/// The EC2 instance id the `index`th host reports in under: `i-` and 17 hexadecimal digits, the
/// form an instance identity document names a machine by.
fn host_id(index: usize) -> String {
    format!("i-{index:017x}")
}

/// The most container instances one `ListContainerInstances` page carries and one
/// `DescribeContainerInstances` request names (`ListContainerInstances$maxResults`: "This value
/// can be between 1 and 100").
const PAGE: usize = 100;

/// How many pages a walk of the cluster reads before it gives up, so a listing that kept handing
/// out a token could never loop here: the ceiling's worth of records fit in a handful of pages.
const MAX_PAGES: usize = 4 * MAX_CONTAINER_INSTANCES / PAGE;

/// Every `ACTIVE` container instance ARN of the cluster, read page by page through
/// `ListContainerInstances`' own `nextToken`.
async fn active_arns(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut request = json!({ "cluster": CLUSTER, "status": ACTIVE, "maxResults": PAGE });
        if let Some(next) = &token {
            request["nextToken"] = json!(next);
        }
        let body = ok(router, "ListContainerInstances", request, case).await;
        arns.extend(
            list(&body, "containerInstanceArns", case)
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string)),
        );
        token = body["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    arns
}

/// The container instance `CLUSTER` holds for the machine `ec2_instance_id`, as
/// `DescribeContainerInstances` reports it — found by walking what the cluster lists, so the
/// lookup is the one a client makes.
async fn reported_for_machine(
    router: &MultiServiceRouter,
    ec2_instance_id: &str,
    case: &str,
) -> Option<Value> {
    for chunk in active_arns(router, case).await.chunks(PAGE) {
        let described = ok(
            router,
            "DescribeContainerInstances",
            json!({ "cluster": CLUSTER, "containerInstances": chunk }),
            case,
        )
        .await;
        let found = list(&described, "containerInstances", case)
            .into_iter()
            .find(|held| held["ec2InstanceId"].as_str() == Some(ec2_instance_id));
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Whether the cluster reports `ec2_instance_id` as an `ACTIVE`, agent-connected container
/// instance — the two members a client reads to know a machine can take tasks.
async fn reports_machine(router: &MultiServiceRouter, ec2_instance_id: &str, case: &str) -> bool {
    reported_for_machine(router, ec2_instance_id, case)
        .await
        .is_some_and(|instance| {
            instance["status"].as_str() == Some(ACTIVE)
                && instance["agentConnected"].as_bool() == Some(true)
        })
}

/// Deregister one container instance of the cluster, which leaves the `INACTIVE` record a
/// deregistration leaves behind.
async fn deregister(router: &MultiServiceRouter, arn: &str, case: &str) {
    let body = ok(
        router,
        "DeregisterContainerInstance",
        json!({ "cluster": CLUSTER, "containerInstance": arn }),
        case,
    )
    .await;
    assert_eq!(
        body["containerInstance"]["containerInstanceArn"].as_str(),
        Some(arn),
        "case {case:?}: expected the deregistration to answer with {arn}, got {body}"
    );
}

/// What `DescribeContainerInstances` answers for ONE ARN: the instances it reports, beside the
/// failures it reports for an ARN it holds nothing for.
async fn described_arn(
    router: &MultiServiceRouter,
    arn: &str,
    case: &str,
) -> (Vec<Value>, Vec<Value>) {
    let body = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": [arn] }),
        case,
    )
    .await;
    (
        list(&body, "containerInstances", case),
        body["failures"].as_array().cloned().unwrap_or_default(),
    )
}

/// One agent registration, answered as it was: the status and the parsed body.
async fn register(router: &MultiServiceRouter, ec2_instance_id: &str, case: &str) -> Value {
    ok(
        router,
        "RegisterContainerInstance",
        json!({
            "cluster": CLUSTER,
            "instanceIdentityDocument": identity_document(ec2_instance_id),
            "instanceIdentityDocumentSignature": identity_document_signature(),
        }),
        case,
    )
    .await
}

#[tokio::test]
async fn a_full_store_makes_room_for_a_host_that_is_there_by_releasing_the_ones_that_are_gone() {
    let router = emulator_with_ec2();
    let setup = "setup";
    create_cluster(&router, CLUSTER, setup).await;

    // The ceiling's worth of registrations, every one of them a host that is THERE.
    let mut held: Vec<String> = Vec::with_capacity(MAX_CONTAINER_INSTANCES);
    for index in 0..MAX_CONTAINER_INSTANCES {
        held.push(register_instance(&router, CLUSTER, &host_id(index), setup).await);
    }
    let live_host = host_id(7);

    // The bound is real: with every record a live registration, one more agent call is refused,
    // and the cluster keeps the capacity it held.
    let live = "the ceiling's worth of registrations, every host still there";
    let (code, message) = refusal(
        &router,
        "RegisterContainerInstance",
        json!({
            "cluster": CLUSTER,
            "instanceIdentityDocument": identity_document(&host_id(MAX_CONTAINER_INSTANCES)),
            "instanceIdentityDocumentSignature": identity_document_signature(),
        }),
        live,
    )
    .await;
    assert_eq!(
        code, CLIENT_EXCEPTION,
        "case {live:?}: expected the registration past the ceiling to be refused \
         {CLIENT_EXCEPTION}, got {code} with {message:?}"
    );
    assert!(
        message.contains(&MAX_CONTAINER_INSTANCES.to_string()),
        "case {live:?}: expected the refusal to name the ceiling {MAX_CONTAINER_INSTANCES}, got \
         {message:?}"
    );
    assert!(
        !reports_machine(&router, &host_id(MAX_CONTAINER_INSTANCES), live).await,
        "case {live:?}: expected the refused machine to be no capacity of {CLUSTER}"
    );
    assert!(
        reports_machine(&router, &live_host, live).await,
        "case {live:?}: expected {CLUSTER} to still report the live host {live_host}"
    );

    // A host that is GONE holds no capacity, so the next agent to report in takes its place.
    let gone = "an agent reporting in while the store holds a host that is gone";
    let released = held[0].clone();
    deregister(&router, &released, gone).await;
    let joining = host_id(MAX_CONTAINER_INSTANCES + 1);
    let registered = register(&router, &joining, gone).await;
    let instance = &registered["containerInstance"];
    assert_eq!(
        (
            instance["status"].as_str(),
            instance["agentConnected"].as_bool(),
            instance["ec2InstanceId"].as_str(),
        ),
        (Some(ACTIVE), Some(true), Some(joining.as_str())),
        "case {gone:?}: expected the machine that reported in to be ACTIVE, agent-connected \
         capacity of {CLUSTER}, got {registered}"
    );
    let joined_arn = string(instance, "containerInstanceArn", gone);
    let read_back = reported_for_machine(&router, &joining, gone).await;
    assert_eq!(
        read_back
            .as_ref()
            .and_then(|held| held["containerInstanceArn"].as_str()),
        Some(joined_arn.as_str()),
        "case {gone:?}: expected {CLUSTER} to report {joining} as {joined_arn}, got {read_back:?}"
    );

    // The room came from the host that is gone, and from nothing else: that registration is
    // released, while a live one is still the cluster's capacity.
    let (records, failures) = described_arn(&router, &released, gone).await;
    assert!(
        records.is_empty() && !failures.is_empty(),
        "case {gone:?}: expected the released registration {released} to be gone, got {records:?} \
         and {failures:?}"
    );
    assert!(
        reports_machine(&router, &live_host, gone).await,
        "case {gone:?}: expected {CLUSTER} to keep reporting the live host {live_host}"
    );

    // And the same holds for the registration NO call makes: a machine the account launched into
    // the cluster the documented way, whose agent reports in on the clock.
    let launched_case = "a machine launched into the cluster while the store holds a host gone";
    let next_released = held[1].clone();
    deregister(&router, &next_released, launched_case).await;
    let launched = launch_into_cluster(&router, launched_case).await;
    poll_until(
        launched_case,
        "the cluster to report the launched machine as capacity",
        || async { json!(reports_machine(&router, &launched, launched_case).await) },
        |reported| reported == &json!(true),
    )
    .await;
    let (records, failures) = described_arn(&router, &next_released, launched_case).await;
    assert!(
        records.is_empty() && !failures.is_empty(),
        "case {launched_case:?}: expected the released registration {next_released} to be gone, \
         got {records:?} and {failures:?}"
    );
}

/// Launch ONE machine into [`CLUSTER`] through Amazon EC2's own API, configured for that cluster
/// the documented way ("echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config" in its user data,
/// base64 as a launch carries it), and answer the instance id Amazon EC2 minted.
async fn launch_into_cluster(router: &MultiServiceRouter, case: &str) -> String {
    use ::base64::Engine as _;

    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)], case).await,
        "vpcId",
        case,
    );
    let zone = format!("{SIGNED_REGION}a");
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", zone.as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    let launched = ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", "t3.micro"),
            ("SubnetId", subnet.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&launched, "instanceId", case)
}
