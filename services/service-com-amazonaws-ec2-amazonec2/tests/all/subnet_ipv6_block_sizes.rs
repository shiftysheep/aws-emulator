// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the SIZES an IPv6 CIDR block of a subnet comes in, and for which of
//! two refusals a block that is already in use earns — driven over the wire the service
//! actually speaks, `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! Two rules are under test, both about the block a subnet's IPv6 association holds:
//!
//! * A SUBNET'S IPv6 CIDR BLOCK IS OF ONE OF THE PUBLISHED SUBNET BLOCK SIZES — the prefix
//!   lengths from /44 to /64 the four-bit step reaches ("The CIDR block size must be between
//!   /44 and /64", `CreateSecondarySubnetRequest$Ipv6CidrBlock`, the one sentence this model
//!   states a subnet-level IPv6 block size in) — so a block of any of those sizes, inside an
//!   IPv6 block its VPC holds, is served, and one of a size between two of them, or outside
//!   the bounds, is refused: `InvalidSubnet.Range` by the later association of a block — whose
//!   sentence ENUMERATES the sizes a subnet's block comes in — and
//!   `InvalidParameterValue` about the `ipv6CidrBlock` parameter by the create, each on its
//!   own recorded refusal. The rows span every size between the two bounds, each bound, one
//!   past each bound, a size between two of them and a single address, and they drive BOTH
//!   calls that give a subnet a block, `CreateSubnet` and `AssociateSubnetCidrBlock`.
//!
//! * A BLOCK A SUBNET OF THE VPC ALREADY HOLDS CONFLICTS, whichever subnet holds it: the
//!   refusal is `InvalidSubnet.Conflict` — "The CIDR '<block>' conflicts with another
//!   subnet", the family-neutral sentence this operation words (the create, which carries a
//!   block of each family at once, names the family of an IPv6 one)
//!   — and it is decided BEFORE the one-block-per-subnet limit, so only a FREE block is
//!   refused `CidrLimitExceeded`. The rows cover the requesting subnet's own block, another
//!   subnet's block, a block that contains one and a block inside one, beside the free blocks
//!   that earn the limit instead.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, indexed};
use super::wire::{ipv6_association, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The IPv6 block the fixture VPC brings from the account's own address space: a `/36`, wide
/// enough to give every row below a region of its own at the largest published subnet block
/// size, so no block in this suite is one the emulator minted.
const VPC_IPV6_BLOCK: &str = "2001:db8:4000::/36";

/// The IPv6 address pool that block is brought from.
const IPV6_POOL: &str = "ipv6pool-ec2-0123456789abcdef0";

/// EC2's code for a subnet CIDR block the range rules do not admit.
const INVALID_SUBNET_RANGE: &str = "InvalidSubnet.Range";

/// EC2's code for a subnet CIDR block that overlaps one already in the VPC.
const INVALID_SUBNET_CONFLICT: &str = "InvalidSubnet.Conflict";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn op(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// A dual-stack VPC carrying [`VPC_IPV6_BLOCK`], with `cidr_block` as its IPv4 range.
async fn dual_stack_vpc(case: &str, router: &MultiServiceRouter, cidr_block: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateVpc",
        &[
            param("CidrBlock", cidr_block),
            param("Ipv6CidrBlock", VPC_IPV6_BLOCK),
            param("Ipv6Pool", IPV6_POOL),
        ],
    )
    .await;
    member(case, &body, "vpcId")
}

/// A subnet of `vpc_id` with `cidr_block` and no IPv6 block, as its id.
async fn subnet(case: &str, router: &MultiServiceRouter, vpc_id: &str, cidr_block: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateSubnet",
        &[param("VpcId", vpc_id), param("CidrBlock", cidr_block)],
    )
    .await;
    member(case, &body, "subnetId")
}

/// The `region`-th region of [`VPC_IPV6_BLOCK`] that is wide enough for a block of ANY
/// published size, as a block of `prefix_length` at its base.
///
/// A block of the largest published size the rule admits
/// ([`ec2::state::MIN_SUBNET_IPV6_PREFIX`]) spans sixteen values of the third 16-bit group,
/// so the regions step by sixteen — which is what keeps the rows below from overlapping each
/// other and lets each one be read as being about its SIZE alone. The arithmetic is the
/// test's own, written from the published bounds rather than from the service's helpers.
fn block_in_region(region: u16, prefix_length: u8) -> String {
    let group = 0x4000 + (region * 16);
    format!("2001:db8:{group:04x}::/{prefix_length}")
}

/// Every prefix length between the two published bounds, inclusive of both, whether or not
/// the four-bit step reaches it — the whole span the rule generalises over.
fn every_prefix_length_in_range() -> Vec<u8> {
    (ec2::state::MIN_SUBNET_IPV6_PREFIX..=ec2::state::MAX_SUBNET_IPV6_PREFIX).collect()
}

/// The sentence the later association of a block answers for a block whose SIZE is none of the
/// published subnet block sizes: the block the request sent and then the sizes themselves, so a
/// caller reads what to ask for instead off the refusal.
///
/// Written from the published bounds rather than read off the crate's own list, so a drift in
/// either fails this suite.
fn expected_size_refusal_message(block: &str) -> String {
    let sizes: Vec<String> = (ec2::state::MIN_SUBNET_IPV6_PREFIX
        ..=ec2::state::MAX_SUBNET_IPV6_PREFIX)
        .step_by(4)
        .map(|prefix_length| format!("/{prefix_length}"))
        .collect();
    format!("The CIDR '{block}' must be one of {}", sizes.join(", "))
}

/// THE RULE, both halves, through `AssociateSubnetCidrBlock`: a block of a published size
/// inside the VPC's own block is associated and reads back, and a block of any other size in
/// the same span is refused `InvalidSubnet.Range` — with one subnet per row, since a subnet
/// holds a single IPv6 block.
#[tokio::test]
async fn a_subnet_block_takes_one_of_the_published_ipv6_sizes() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc_id = dual_stack_vpc("the fixtures", &router, "10.170.0.0/16").await;

    let mut served: Vec<u8> = Vec::new();
    let mut refused: Vec<u8> = Vec::new();
    for (index, prefix_length) in every_prefix_length_in_range().into_iter().enumerate() {
        let case = format!("a /{prefix_length} block");
        // A region of its own per row, so no row overlaps another and each one is about the
        // size it names.
        let block = block_in_region(u16::try_from(index).expect("a row index"), prefix_length);
        let subnet_id = subnet(&case, &router, &vpc_id, &format!("10.170.{index}.0/24")).await;
        let (status, body) = op(
            &router,
            "AssociateSubnetCidrBlock",
            &[
                param("SubnetId", &subnet_id),
                param("Ipv6CidrBlock", &block),
            ],
        )
        .await;
        if ec2::state::is_subnet_ipv6_prefix_length(prefix_length) {
            assert_eq!(
                status, 200,
                "case {case:?}: /{prefix_length} is a published subnet block size, \
                 got {status} with body {body}"
            );
            let reported = member(&case, &body, "ipv6CidrBlock");
            assert_eq!(
                reported, block,
                "case {case:?}: expected the block it asked for, got {reported:?}"
            );
            // And it reads back through the describe, so the size the call accepted is a
            // size the store holds.
            let described = ok(
                &case,
                &router,
                "DescribeSubnets",
                &indexed("SubnetId", &[subnet_id.as_str()]),
            )
            .await;
            let read_back = ipv6_association(&case, &described, "ipv6CidrBlock");
            assert_eq!(
                read_back, block,
                "case {case:?}: DescribeSubnets reported {read_back:?}, not {block:?}"
            );
            served.push(prefix_length);
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, INVALID_SUBNET_RANGE),
                "case {case:?}: /{prefix_length} is no published subnet block size, \
                 got {status} with body {body}"
            );
            assert_eq!(
                error_message(&body),
                expected_size_refusal_message(&block),
                "case {case:?}: expected the sentence EC2 words for a size no subnet block \
                 has, got {body}"
            );
            refused.push(prefix_length);
        }
    }
    assert_eq!(
        served,
        vec![44, 48, 52, 56, 60, 64],
        "the published sizes are the bounds' span in four-bit steps, got {served:?}"
    );
    assert_eq!(
        refused.len(),
        every_prefix_length_in_range().len() - served.len(),
        "every other size in the span must be refused, got {refused:?}"
    );
}

/// The bounds themselves: each published bound is served and one past it is refused, through
/// `CreateSubnet` as well, so neither call admits a size the other does not — each answering
/// the refusal class its own recorded refusal carries.
#[tokio::test]
async fn a_size_past_either_published_bound_is_refused_by_both_calls() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc_id = dual_stack_vpc("the fixtures", &router, "10.171.0.0/16").await;
    let holder = subnet("the holder", &router, &vpc_id, "10.171.9.0/24").await;

    let smallest = ec2::state::MIN_SUBNET_IPV6_PREFIX;
    let largest = ec2::state::MAX_SUBNET_IPV6_PREFIX;
    // (case, the block, whether the published sizes admit it)
    let rows: Vec<(&str, String, bool)> = vec![
        ("the smallest published size", block_in_region(0, smallest), true),
        (
            "one past the smallest published size",
            block_in_region(1, smallest - 1),
            false,
        ),
        ("the largest published size", block_in_region(2, largest), true),
        (
            "one past the largest published size",
            block_in_region(3, largest + 1),
            false,
        ),
        (
            "a size between two published sizes",
            block_in_region(4, largest - 1),
            false,
        ),
        ("a single address", "2001:db8:4040::1/128".to_string(), false),
    ];

    for (index, (case, block, admitted)) in rows.into_iter().enumerate() {
        let (status, body) = op(
            &router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &format!("10.171.{index}.0/24")),
                param("Ipv6CidrBlock", &block),
            ],
        )
        .await;
        let expected = if admitted { 200 } else { 400 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected} from CreateSubnet for {block}, \
             got {status} with body {body}"
        );
        if admitted {
            let reported = member(case, &body, "ipv6CidrBlock");
            assert_eq!(
                reported, block,
                "case {case:?}: expected the subnet to hold {block:?}, got {reported:?}"
            );
            continue;
        }
        // The create answers about the PARAMETER that carried the block, in its own recorded
        // class and sentence: a prefix length outside the published sizes is
        // `InvalidParameterValue` there, while the later association answers the subnet's
        // `InvalidSubnet.Range`. Which SIZES are admitted is the same for both calls, which is
        // what this row asserts.
        assert_eq!(
            (error_code(&body).as_str(), error_message(&body)),
            (
                "InvalidParameterValue",
                format!(
                    "invalid value for parameter {parameter}: {block}",
                    parameter = ec2::state::IPV6_CIDR_BLOCK_PARAMETER,
                )
            ),
            "case {case:?}: expected the parameter refusal the create words, got {body}"
        );
        // The same answer from the call that associates a block afterwards.
        let (status, body) = op(
            &router,
            "AssociateSubnetCidrBlock",
            &[param("SubnetId", &holder), param("Ipv6CidrBlock", &block)],
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_SUBNET_RANGE),
            "case {case:?}: the later association must refuse the same size, \
             got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            expected_size_refusal_message(&block),
            "case {case:?}: the association names the sizes a subnet's block comes in, \
             got {body}"
        );
    }
}

/// THE SECOND RULE: a block a subnet of the VPC already holds conflicts — the requesting
/// subnet's own included — while a FREE block asked for by a subnet that already holds one is
/// the one-block-per-subnet limit instead.
#[tokio::test]
async fn a_block_already_held_in_the_vpc_conflicts_before_the_single_block_limit() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc_id = dual_stack_vpc("the fixtures", &router, "10.172.0.0/16").await;
    let subject = subnet("the subject", &router, &vpc_id, "10.172.1.0/24").await;
    let neighbour = subnet("the neighbour", &router, &vpc_id, "10.172.2.0/24").await;

    let held = block_in_region(0, 56);
    ok(
        "the block the subject holds",
        &router,
        "AssociateSubnetCidrBlock",
        &[param("SubnetId", &subject), param("Ipv6CidrBlock", &held)],
    )
    .await;
    let neighbour_block = block_in_region(1, 60);
    ok(
        "the block the neighbour holds",
        &router,
        "AssociateSubnetCidrBlock",
        &[
            param("SubnetId", &neighbour),
            param("Ipv6CidrBlock", &neighbour_block),
        ],
    )
    .await;

    // (case, the subnet asking, the block it asks for, the code the answer carries)
    let rows: Vec<(&str, &String, String, &str)> = vec![
        (
            "the block the asking subnet itself holds",
            &subject,
            held.clone(),
            INVALID_SUBNET_CONFLICT,
        ),
        (
            "a block inside the one the asking subnet holds",
            &subject,
            block_in_region(0, 64),
            INVALID_SUBNET_CONFLICT,
        ),
        (
            "a block that contains the one the asking subnet holds",
            &subject,
            block_in_region(0, 48),
            INVALID_SUBNET_CONFLICT,
        ),
        (
            "the block another subnet of the VPC holds",
            &subject,
            neighbour_block.clone(),
            INVALID_SUBNET_CONFLICT,
        ),
        (
            "a block inside another subnet's",
            &subject,
            block_in_region(1, 64),
            INVALID_SUBNET_CONFLICT,
        ),
        (
            "a free block asked for by a subnet that already holds one",
            &subject,
            block_in_region(2, 56),
            "CidrLimitExceeded",
        ),
        (
            "another free block asked for by that subnet",
            &subject,
            block_in_region(3, 64),
            "CidrLimitExceeded",
        ),
        (
            "the block the neighbour holds, asked for by the neighbour",
            &neighbour,
            neighbour_block.clone(),
            INVALID_SUBNET_CONFLICT,
        ),
    ];

    for (case, subnet_id, block, expected_code) in rows {
        let (status, body) = op(
            &router,
            "AssociateSubnetCidrBlock",
            &[param("SubnetId", subnet_id), param("Ipv6CidrBlock", &block)],
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, expected_code),
            "case {case:?}: expected {expected_code} for {block}, got {status} with body {body}"
        );
        if expected_code == INVALID_SUBNET_CONFLICT {
            assert_eq!(
                error_message(&body),
                format!("The CIDR '{block}' conflicts with another subnet"),
                "case {case:?}: expected the sentence EC2 words for a conflict, got {body}"
            );
        }
    }

    // Nothing above moved what the two subnets hold.
    for (case, subnet_id, block) in [
        ("the subject", &subject, &held),
        ("the neighbour", &neighbour, &neighbour_block),
    ] {
        let described = ok(
            case,
            &router,
            "DescribeSubnets",
            &indexed("SubnetId", &[subnet_id.as_str()]),
        )
        .await;
        let read_back = ipv6_association(case, &described, "ipv6CidrBlock");
        assert_eq!(
            &read_back, block,
            "case {case:?}: the refusals must leave the held block alone, got {read_back:?}"
        );
    }
}
