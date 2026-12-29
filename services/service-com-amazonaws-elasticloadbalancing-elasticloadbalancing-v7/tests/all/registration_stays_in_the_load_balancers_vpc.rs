// SPDX-License-Identifier: CC0-1.0

//! The NETWORK a registered backend of a Classic load balancer has to be on.
//!
//! RULE: **a Classic load balancer reaches its backends over the VPC it is placed in, so an
//! instance of ANOTHER VPC is an endpoint it can never reach:
//! `RegisterInstancesWithLoadBalancer` refuses it HTTP 400 `InvalidInstance` with the sentence
//! "EC2 instance " + the instance id the request named + " is not in the same VPC as ELB.",
//! nothing of the batch is registered, and the instance itself is untouched. Which VPC an
//! instance is in is Amazon EC2's to say, so it is read from EC2 — and a load balancer EC2
//! reports no VPC for is compared against nothing.**
//!
//! Amazon EC2 is mounted BESIDE this service on one engine ([`super::wire::emulator_with_ec2`],
//! as the production router mounts them), so every id below is one EC2 minted and every verdict
//! is grounded in what EC2 itself reports. The rows span what the rule generalises over: the
//! VPC the instance is in (the load balancer's own, and another one of the same account), the
//! size and the composition of the batch (one foreign instance, and a foreign instance beside
//! one of the load balancer's own VPC), and the placement of the load balancer itself (one
//! placed in a subnet, which is in a VPC, and one placed by Availability Zone alone, which is
//! in none — where no instance is refused).

use std::time::Duration;

use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

use super::wire::{
    call, ec2_call, emulator_with_ec2, error_message_bytes, find, kid_text, members, param, parse,
    Element, Wire, AMI,
};

/// The region every call below is signed for.
const REGION: &str = "us-west-2";

/// The modelled refusal a registration that names no endpoint this load balancer can carry is
/// answered with — `InvalidEndPointException`'s own `awsQueryError` code — and its status.
const INVALID_INSTANCE: &str = "InvalidInstance";
const REFUSAL_STATUS: u16 = 400;

/// How long a read of EC2 is given to report a launched instance `running`, and how often it
/// is asked again. The wait is for the CONDITION — EC2 reports the state its own launch owes —
/// with room to spare on a loaded host; nothing below sleeps for a fixed time.
const RUNNING_DEADLINE: Duration = Duration::from_secs(60);
const RUNNING_POLL: Duration = Duration::from_millis(50);

/// The state EC2 reports for an instance that is up, from `InstanceState$Name`'s own values.
const INSTANCE_RUNNING: &str = "running";

/// One id out of an EC2 answer: the first element named `tag`.
async fn ec2_id(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    tag: &str,
) -> String {
    let answer = ec2_call(router, REGION, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {action} must answer 200, got {}",
        answer.body
    );
    find(&parse(&answer.body), tag)
        .and_then(Element::text)
        .unwrap_or_else(|| panic!("case {case:?}: no {tag} in {}", answer.body))
        .to_string()
}

/// One VPC of the account: the VPC itself, its subnet and one instance launched into it.
struct Placement {
    vpc: String,
    subnet: String,
    instance: String,
}

/// Seed one VPC with one subnet and one instance in it, all through EC2's OWN API.
async fn ec2_placement(router: &MultiServiceRouter, case: &str, cidr_prefix: &str) -> Placement {
    let vpc = ec2_id(
        router,
        case,
        "CreateVpc",
        &[param("CidrBlock", &format!("{cidr_prefix}.0.0/16"))],
        "vpcId",
    )
    .await;
    let subnet = ec2_id(
        router,
        case,
        "CreateSubnet",
        &[
            param("VpcId", &vpc),
            param("CidrBlock", &format!("{cidr_prefix}.1.0/24")),
            param("AvailabilityZone", &format!("{REGION}a")),
        ],
        "subnetId",
    )
    .await;
    let instance = ec2_id(
        router,
        case,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", &subnet),
        ],
        "instanceId",
    )
    .await;
    Placement {
        vpc,
        subnet,
        instance,
    }
}

/// The state EC2 reports for `instance_id` right now.
async fn ec2_instance_state(router: &MultiServiceRouter, instance_id: &str) -> String {
    let described = ec2_call(
        router,
        REGION,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        described.status, 200,
        "DescribeInstances for {instance_id} must answer 200, got {}",
        described.body
    );
    let document = parse(&described.body);
    find(&document, "instanceState")
        .and_then(|state| kid_text(state, "name"))
        .unwrap_or_else(|| panic!("no instanceState for {instance_id} in {}", described.body))
}

/// Look again until EC2 reports `instance_id` running, or a generous deadline passes: a launch
/// comes up over a span EC2 owns, and the wait is for that state rather than for a duration.
async fn until_running(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let deadline = Instant::now() + RUNNING_DEADLINE;
    loop {
        let state = ec2_instance_state(router, instance_id).await;
        if state == INSTANCE_RUNNING {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected EC2 to report {instance_id} {INSTANCE_RUNNING:?}, last read \
             {state:?}"
        );
        tokio::time::sleep(RUNNING_POLL).await;
    }
}

/// Create a Classic load balancer named `name`, placed in `subnet` when one is given and by
/// Availability Zone alone when none is.
async fn create_load_balancer(router: &MultiServiceRouter, name: &str, subnet: Option<&str>) {
    let mut params = vec![
        param("LoadBalancerName", name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
    ];
    match subnet {
        // `Scheme` is "valid only for load balancers in a VPC", which is what a placement in a
        // subnet makes this one.
        Some(subnet) => {
            params.push(param("Subnets.member.1", subnet));
            params.push(param("Scheme", "internal"));
        }
        None => params.push(param(
            "AvailabilityZones.member.1",
            &format!("{REGION}a"),
        )),
    }
    let created = call(router, REGION, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateLoadBalancer must answer 200, got {}",
        created.body
    );
}

/// Register every id of `instances` with `name`.
async fn register(router: &MultiServiceRouter, name: &str, instances: &[&str]) -> Wire {
    let mut params = vec![param("LoadBalancerName", name)];
    for (index, instance) in instances.iter().enumerate() {
        params.push(param(
            &format!("Instances.member.{}.InstanceId", index + 1),
            instance,
        ));
    }
    call(router, REGION, "RegisterInstancesWithLoadBalancer", &params).await
}

/// The instances `DescribeLoadBalancers` reports as registered with `name`.
async fn registered(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", name)],
    )
    .await;
    assert_eq!(
        described.status, 200,
        "the load balancer {name} must be describable, got {}",
        described.body
    );
    let document = parse(&described.body);
    let result = described.result(&document);
    let descriptions = members(result, "LoadBalancerDescriptions");
    let description = descriptions
        .first()
        .unwrap_or_else(|| panic!("no description of {name} in {}", described.body));
    members(description, "Instances")
        .into_iter()
        .filter_map(|instance| kid_text(instance, "InstanceId"))
        .collect()
}

/// RULE: only an instance of the load balancer's own VPC is registered with it; one of another
/// VPC is refused, naming that instance, and nothing of the refused batch is stored.
#[tokio::test]
async fn a_registration_stays_inside_the_load_balancers_vpc() {
    const IN_A_VPC: &str = "vpc-bound-elb";
    const IN_NO_VPC: &str = "zone-bound-elb";

    let (router, _engine) = emulator_with_ec2();
    let home = ec2_placement(&router, "the load balancer's own VPC", "10.0").await;
    let away = ec2_placement(&router, "another VPC of the account", "10.1").await;
    assert_ne!(
        home.vpc, away.vpc,
        "the two placements must be two different VPCs, got {} twice",
        home.vpc
    );
    create_load_balancer(&router, IN_A_VPC, Some(&home.subnet)).await;

    // (what the row exercises, the instances it names, whether the registration is accepted)
    let rows: &[(&str, Vec<&str>, bool)] = &[
        (
            "one instance of another VPC",
            vec![away.instance.as_str()],
            false,
        ),
        (
            "an instance of another VPC beside one of the load balancer's own",
            vec![home.instance.as_str(), away.instance.as_str()],
            false,
        ),
        (
            "one instance of the load balancer's own VPC",
            vec![home.instance.as_str()],
            true,
        ),
        (
            "that same instance again, which is the same registration",
            vec![home.instance.as_str()],
            true,
        ),
    ];
    for (case, instances, accepted) in rows {
        let answer = register(&router, IN_A_VPC, instances).await;
        if *accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected 200, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                registered(&router, IN_A_VPC).await,
                vec![home.instance.clone()],
                "case {case:?}: the load balancer must carry the instance of its own VPC"
            );
            continue;
        }
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (REFUSAL_STATUS, INVALID_INSTANCE),
            "case {case:?}: expected {REFUSAL_STATUS} {INVALID_INSTANCE}, got {} with {}",
            answer.status,
            answer.body
        );
        assert_eq!(
            error_message_bytes(&answer),
            format!("EC2 instance {} is not in the same VPC as ELB.", away.instance),
            "case {case:?}: the refusal must name the instance the request carried, got {}",
            answer.body
        );
        // Nothing of a refused batch is registered — the instance of the load balancer's own
        // VPC in it least of all.
        assert!(
            registered(&router, IN_A_VPC).await.is_empty(),
            "case {case:?}: a refused registration must register nothing, got {:?}",
            registered(&router, IN_A_VPC).await
        );
    }

    // The refused instance is EC2's resource and this service touched none of it: EC2 reports
    // it running, the state its own launch owes it.
    until_running(&router, "the refused instance", &away.instance).await;

    // A load balancer placed by Availability Zone alone is in no VPC, so there is no network
    // for an instance to be outside of: either instance registers with it.
    create_load_balancer(&router, IN_NO_VPC, None).await;
    let accepted = register(
        &router,
        IN_NO_VPC,
        &[home.instance.as_str(), away.instance.as_str()],
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "a load balancer in no VPC must take an instance of any VPC, got {} with {}",
        accepted.status, accepted.body
    );
    let mut held = registered(&router, IN_NO_VPC).await;
    held.sort();
    let mut expected = vec![home.instance.clone(), away.instance.clone()];
    expected.sort();
    assert_eq!(
        held, expected,
        "a load balancer in no VPC must carry both instances, expected {expected:?}, got {held:?}"
    );
}
