// SPDX-License-Identifier: CC0-1.0

//! An address a `SubnetMapping` pins belongs to the SUBNET it pins it in, read END TO END over
//! the wire with Amazon EC2 — which holds the subnets — mounted beside this service.
//!
//! RULE: a load balancer's node in a subnet is reached at an address of that subnet, so the
//! private IPv4 address `PrivateIPv4Address` pins there has to lie inside that subnet's own
//! range: `CreateLoadBalancer` refuses one outside it with `ValidationError` (HTTP 400) and
//! creates nothing, and `SetSubnets` refuses it and leaves the load balancer where it was.
//!
//! The rows vary what the rule generalises over: where in the subnet's range the address sits
//! (inside it, its first and last address, one either side of them, and another private range
//! entirely) and which of two mappings carries it.
//!
//! Which range a subnet holds is EC2's to say, so every subnet below is one EC2 minted and
//! reports. The rule itself, tabled directly over what EC2 reports — including the cases that
//! are awkward to stand a VPC up for — is `all/mapped_address_in_subnet_range.rs`; this suite is
//! the end-to-end half, which needs both services on one engine and nothing else, so it runs on
//! the two-service emulator this crate's own test binary builds
//! (`target_security_group_health_check::emulator_with_ec2`) rather than on the whole assembled
//! router, whose one test target links every service crate of the workspace.
//!
//! The wire harness (`action`, `call`, `p`) comes from `provisioning_loop` and the EC2 front
//! door (`ec2_ok`, `reported`) from `target_security_group_health_check`; nothing here restates
//! them.

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, p, Reply};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};

/// The awsQuery code this service answers an input it cannot accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The VPC every row runs in, and the two subnets of it: the first is the range the rows are
/// judged against, and the second is where the replacement pins an address of the first.
const VPC_CIDR: &str = "10.106.0.0/16";
const FIRST_SUBNET: (&str, &str) = ("10.106.1.0/24", "us-west-2a");
const SECOND_SUBNET: (&str, &str) = ("10.106.2.0/24", "us-west-2b");

/// The sentence an address outside its subnet's range is refused with: fixed text naming the
/// address family and the address the request carried.
fn refusal(address: &str) -> String {
    format!("IPv4 address {address} does not belong to the cidr block associated with the subnet")
}

/// The text of every element named `tag`, in the order the body carries them.
///
/// A reported address sits inside the zone block of the load balancer that holds it, so the
/// pinned addresses are read by name across the whole body rather than through one container.
///
/// `pub(crate)` because the sibling suite that reads which SUBNETS a load balancer is placed in
/// (`all/subnet_vpc_membership_over_ec2.rs`) reads them out of the same blocks: one reader for
/// the crate, so the two cannot drift on how a zone block is walked.
pub(crate) fn every_text(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        let Some(end) = after.find(&close) else {
            break;
        };
        found.push(after[..end].to_string());
        rest = &after[end + close.len()..];
    }
    found
}

/// The private addresses `DescribeLoadBalancers` reports for the load balancer `arn` names,
/// sorted so a row compares sets rather than the order of the zone blocks.
async fn pinned_addresses(router: &MultiServiceRouter, arn: &str) -> Vec<String> {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call(router, &form).await;
    assert_eq!(
        read.status, 200,
        "the load balancer must be readable back, got {} with {}",
        read.status, read.body
    );
    let mut addresses = every_text(&read.body, "PrivateIPv4Address");
    addresses.sort();
    addresses
}

/// One row of the table: the case, the address the mapping pins, and whether it is accepted.
struct Row {
    case: &'static str,
    address: &'static str,
    accepted: bool,
}

/// Every row, judged against the first subnet's range: its first and last addresses belong to
/// it, and the addresses either side of them do not.
const ROWS: &[Row] = &[
    Row {
        case: "an address inside the subnet's range",
        address: "10.106.1.10",
        accepted: true,
    },
    Row {
        case: "the first address of the range",
        address: "10.106.1.0",
        accepted: true,
    },
    Row {
        case: "the last address of the range",
        address: "10.106.1.255",
        accepted: true,
    },
    Row {
        case: "one address below the range",
        address: "10.106.0.255",
        accepted: false,
    },
    Row {
        case: "one address above the range",
        address: "10.106.2.0",
        accepted: false,
    },
    Row {
        case: "an address of another private range entirely",
        address: "192.168.77.10",
        accepted: false,
    },
];

/// Ask for an internal network load balancer named `name`, pinning `address` in `subnet`.
async fn create_pinning(
    router: &MultiServiceRouter,
    name: &str,
    subnet: &str,
    address: &str,
) -> Reply {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", "network"));
    form.push(p("Scheme", "internal"));
    form.push(p("SubnetMappings.member.1.SubnetId", subnet));
    form.push(p("SubnetMappings.member.1.PrivateIPv4Address", address));
    call(router, &form).await
}

/// Replace the placement of `arn` with the two mappings `pins` names, each a subnet and the
/// address it pins.
async fn set_subnets(
    router: &MultiServiceRouter,
    arn: &str,
    pins: &[(&str, &str)],
) -> Reply {
    let mut form = action("SetSubnets");
    form.push(p("LoadBalancerArn", arn));
    for (index, (subnet, address)) in pins.iter().enumerate() {
        let at = index + 1;
        form.push(p(&format!("SubnetMappings.member.{at}.SubnetId"), subnet));
        form.push(p(
            &format!("SubnetMappings.member.{at}.PrivateIPv4Address"),
            address,
        ));
    }
    call(router, &form).await
}

#[tokio::test]
async fn an_address_pinned_outside_its_subnet_is_refused() {
    let router = emulator_with_ec2();

    // The network every row runs against, created through EC2 itself so every id and every
    // range below is one EC2 holds.
    let vpc = reported(
        "setup",
        &ec2_ok(&router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in [FIRST_SUBNET, SECOND_SUBNET] {
        let created = ec2_ok(
            &router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    let (first, second) = (subnets[0].clone(), subnets[1].clone());

    // A create pinning an address outside the subnet creates nothing.
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("pinned-create-{index}");
        let answer = create_pinning(&router, &name, &first, row.address).await;
        if row.accepted {
            assert_eq!(
                answer.status,
                200,
                "case {:?}: expected the create to be accepted, got {} with {}",
                row.case,
                answer.status,
                answer.body
            );
            continue;
        }
        assert_eq!(
            (
                answer.status,
                answer.error_code(),
                answer.text("Message").unwrap_or_default()
            ),
            (
                400,
                VALIDATION_ERROR.to_string(),
                refusal(row.address)
            ),
            "case {:?}: expected 400 {VALIDATION_ERROR} {:?}, got {}",
            row.case,
            refusal(row.address),
            answer.body
        );
        // A refused create stores nothing: the name is still free.
        let mut read = action("DescribeLoadBalancers");
        read.push(p("Names.member.1", &name));
        let described = call(&router, &read).await;
        assert_eq!(
            (described.status, described.error_code().as_str()),
            (400, "LoadBalancerNotFound"),
            "case {:?}: a refused create must store no load balancer, got {}",
            row.case,
            described.body
        );
    }

    // Nor does a replacement pin an address the new subnet does not hold.
    let created = create_pinning(&router, "pinned-replaced", &first, "10.106.1.20").await;
    assert_eq!(
        created.status, 200,
        "setup: the load balancer must be created, got {} with {}",
        created.status, created.body
    );
    let arn = created
        .text("LoadBalancerArn")
        .expect("the created load balancer reports its ARN");

    // The second mapping pins an address of the FIRST subnet's range in the SECOND subnet, so
    // the address is the only thing wrong with the placement.
    let before = pinned_addresses(&router, &arn).await;
    let replaced = set_subnets(
        &router,
        &arn,
        &[
            (first.as_str(), "10.106.1.21"),
            (second.as_str(), "10.106.1.22"),
        ],
    )
    .await;
    assert_eq!(
        (
            replaced.status,
            replaced.error_code(),
            replaced.text("Message").unwrap_or_default()
        ),
        (
            400,
            VALIDATION_ERROR.to_string(),
            refusal("10.106.1.22")
        ),
        "case \"a replacement pinning an address of another subnet\": expected 400 \
         {VALIDATION_ERROR}, got {}",
        replaced.body
    );
    let after = pinned_addresses(&router, &arn).await;
    assert_eq!(
        after, before,
        "case \"a replacement pinning an address of another subnet\": expected the load \
         balancer to keep {before:?}, got {after:?}"
    );

    // And the same replacement with each address inside its own subnet is served.
    let served = set_subnets(
        &router,
        &arn,
        &[
            (first.as_str(), "10.106.1.21"),
            (second.as_str(), "10.106.2.22"),
        ],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case \"a replacement inside both subnets\": expected it to be accepted, got {} with {}",
        served.status, served.body
    );
    let after = pinned_addresses(&router, &arn).await;
    assert_eq!(
        after,
        vec!["10.106.1.21".to_string(), "10.106.2.22".to_string()],
        "case \"a replacement inside both subnets\": expected the pinned addresses to be \
         stored, got {after:?}"
    );
}
