// SPDX-License-Identifier: CC0-1.0

//! How this service ALLOTS the long resource ids it hands out, driven over the wire it
//! actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`] harness —
//! and at the mint itself.
//!
//! RULE: EC2 allots a long resource id out of a WIDE space — `<prefix>-` and 17 lowercase
//! hexadecimal digits — and the digits carry no ordinal, so an id a caller derives by
//! rewriting a digit of one it legitimately holds is an id the account does not hold. A
//! request naming such a derived id is answered with the resource kind's own
//! `Invalid<Kind>.NotFound`, naming the id the request sent, and never with a DIFFERENT live
//! resource. The ids two resources created one after the other carry are therefore not
//! adjacent integers.
//!
//! The mint is shared by every kind this store counts
//! (`ComAmazonawsEc2Amazonec2State::next_id`), so the rule is a fact of the mint rather than
//! of any one resource: the tables below span the resource KINDS it serves, the digit POSITION
//! a derived id rewrites, and the DIGIT it rewrites it to. No row is the specification — the
//! subnet pair the recorded check built its VPC with is one row of many.
//!
//! Nothing here asserts an id this suite wrote down: every id is the one the service answered
//! the create with, and every derived id is computed from it.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, LONG_RESOURCE_ID_DIGITS};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, emulator, error_code, error_message, indexed};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The hexadecimal alphabet a long resource id's digits are drawn from, which is also the set
/// a derived id rewrites a digit to.
const HEX_DIGITS: &str = "0123456789abcdef";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call, as its HTTP status and body.
async fn api(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The one element `action` reports, or a panic naming the case.
async fn created(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    reported: &str,
) -> String {
    let (status, body) = api(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    element(&body, reported)
        .unwrap_or_else(|| panic!("case {case:?}: no <{reported}> in {action}'s answer: {body}"))
}

/// The identifier a long-form id carries, or a panic naming the case: the 17 hexadecimal
/// digits after the prefix, read as the number they spell.
///
/// Read as a 128-bit value, because a derived id can rewrite the leading digit — the one the
/// 64-bit identifier always leaves `0` — onto a value no 64-bit identifier can hold.
fn identifier_of(case: &str, id: &str) -> u128 {
    let (_prefix, suffix) = id
        .rsplit_once('-')
        .unwrap_or_else(|| panic!("case {case:?}: {id:?} carries no `-`"));
    u128::from_str_radix(suffix, 16)
        .unwrap_or_else(|_| panic!("case {case:?}: {id:?} carries no hexadecimal identifier"))
}

/// Every id that differs from `id` in the digit at `position` of its identifier, counted from
/// the END (0 being the last digit, the one a typo lands on).
///
/// The ids a caller derives from one it holds: fifteen per position, one per other digit of
/// [`HEX_DIGITS`].
fn neighbours_at(case: &str, id: &str, position: usize) -> Vec<String> {
    let (prefix, suffix) = id
        .rsplit_once('-')
        .unwrap_or_else(|| panic!("case {case:?}: {id:?} carries no `-`"));
    assert_eq!(
        suffix.len(),
        LONG_RESOURCE_ID_DIGITS,
        "case {case:?}: expected a long-form id, got {id:?}"
    );
    let index = suffix.len() - 1 - position;
    let held = suffix.as_bytes()[index];
    HEX_DIGITS
        .bytes()
        .filter(|digit| *digit != held)
        .map(|digit| {
            let mut rewritten = suffix.as_bytes().to_vec();
            rewritten[index] = digit;
            format!(
                "{prefix}-{}",
                String::from_utf8(rewritten).expect("hexadecimal digits are ASCII")
            )
        })
        .collect()
}

/// RULE, over the wire, for the resource the recorded check derived its id from: every id
/// built by rewriting the LAST digit of a live subnet's id names no subnet of the account, so
/// `DescribeSubnets` refuses it rather than reporting another subnet.
#[tokio::test]
async fn a_subnet_id_one_digit_from_a_live_one_names_no_subnet() {
    let (router, _engine) = emulator();
    let vpc_id = created(
        &router,
        "the suite's VPC",
        "CreateVpc",
        &[p("CidrBlock", "10.181.0.0/16")],
        "vpcId",
    )
    .await;

    // Several subnets created one after the other, so the rule is asked of a RUN of the mint
    // rather than of one allotment: the recorded check created two.
    let mut subnet_ids = Vec::new();
    for (index, cidr_block) in ["10.181.0.0/24", "10.181.1.0/24", "10.181.2.0/24"]
        .iter()
        .enumerate()
    {
        let case = format!("the subnet {index} of the run");
        subnet_ids.push(
            created(
                &router,
                &case,
                "CreateSubnet",
                &[p("VpcId", &vpc_id), p("CidrBlock", *cidr_block)],
                "subnetId",
            )
            .await,
        );
    }

    // The ids a run hands out are not adjacent integers, so no id of one is a digit from the
    // id of another.
    for (left, right) in subnet_ids.iter().zip(subnet_ids.iter().skip(1)) {
        let case = format!("the pair ({left}, {right})");
        let (earlier, later) = (
            identifier_of(&case, left),
            identifier_of(&case, right),
        );
        assert!(
            later.saturating_sub(earlier) > 1,
            "case {case:?}: expected identifiers that are not adjacent integers, got \
             {earlier} and {later}"
        );
    }

    // Every rewrite of the last digit: the account holds no subnet under any of them, and the
    // refusal names the id the REQUEST sent.
    for subnet_id in &subnet_ids {
        for derived in neighbours_at("a derived subnet id", subnet_id, 0) {
            let case = format!("{derived} derived from the live {subnet_id}");
            let (status, body) = api(&router, "DescribeSubnets", &indexed("SubnetId", &[&derived]))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidSubnetID.NotFound",
                "case {case:?}: expected the subnet's not-found class, got body {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("The subnet ID '{derived}' does not exist"),
                "case {case:?}: the refusal must name the id the request sent, got body {body}"
            );
        }

        // The live id still resolves to its own subnet, so the refusals above are about the
        // derived ids rather than about a store that lost them.
        let (status, body) = api(
            &router,
            "DescribeSubnets",
            &indexed("SubnetId", &[subnet_id]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {subnet_id:?}: the live subnet must still resolve, got {status} with body \
             {body}"
        );
        assert_eq!(
            elements(&body, "subnetId"),
            vec![subnet_id.clone()],
            "case {subnet_id:?}: the live id must report its own subnet, got body {body}"
        );
    }
}

/// One resource kind the shared mint serves: how a create of it is written, and how the
/// account's report of it is asked for the id a caller derives.
struct Kind {
    /// What this row is, named in every assertion of it.
    case: &'static str,
    /// The create that mints the id.
    action: &'static str,
    /// The element the create reports the id under, which is also the member name of the id.
    reported: &'static str,
    /// Whether the create has to name the VPC the resource belongs to.
    in_vpc: bool,
    /// The describe a derived id is asked of, with the member it names ids by, and the code
    /// that describe is due for an id the account holds nothing under — `None` where this
    /// suite only asks the mint about this kind.
    described_by: Option<(&'static str, &'static str, &'static str)>,
}

/// The kinds the table below spans: resources created through this service's own operations,
/// each minted from the ONE shared mint.
fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            case: "a VPC",
            action: "CreateVpc",
            reported: "vpcId",
            in_vpc: false,
            described_by: Some(("DescribeVpcs", "VpcId", "InvalidVpcID.NotFound")),
        },
        Kind {
            case: "a security group",
            action: "CreateSecurityGroup",
            reported: "groupId",
            in_vpc: true,
            described_by: Some((
                "DescribeSecurityGroups",
                "GroupId",
                "InvalidGroup.NotFound",
            )),
        },
        Kind {
            case: "a route table",
            action: "CreateRouteTable",
            reported: "routeTableId",
            in_vpc: true,
            described_by: None,
        },
        Kind {
            case: "a network ACL",
            action: "CreateNetworkAcl",
            reported: "networkAclId",
            in_vpc: true,
            described_by: None,
        },
        Kind {
            case: "an internet gateway",
            action: "CreateInternetGateway",
            reported: "internetGatewayId",
            in_vpc: false,
            described_by: None,
        },
        Kind {
            case: "a DHCP options set",
            action: "CreateDhcpOptions",
            reported: "dhcpOptionsId",
            in_vpc: false,
            described_by: None,
        },
    ]
}

/// The parameters one create of `kind` carries, numbered by `index` so two creates of a kind
/// that needs a unique name do not collide.
fn create_params(kind: &Kind, vpc_id: &str, index: usize) -> Vec<(String, String)> {
    let mut params = Vec::new();
    if kind.in_vpc {
        params.push(p("VpcId", vpc_id));
    }
    match kind.action {
        "CreateVpc" => {
            params.push(p("CidrBlock", format!("10.{}.0.0/16", 190 + index)));
        }
        "CreateSecurityGroup" => {
            params.push(p("GroupName", format!("allotment-{index}")));
            params.push(p("GroupDescription", "a group the allotment suite created"));
        }
        "CreateDhcpOptions" => {
            params.push(p("DhcpConfiguration.1.Key", "domain-name-servers"));
            params.push(p("DhcpConfiguration.1.Value.1", "10.181.0.2"));
        }
        _ => {}
    }
    params
}

/// RULE, over the wire, across the resource KINDS the one mint serves: every id it answers a
/// create with is in the long form, no two of a run are adjacent integers, and where the kind's
/// own report takes ids, an id derived from a live one is refused rather than resolved.
#[tokio::test]
async fn every_kind_the_shared_mint_serves_is_allotted_a_non_ordinal_id() {
    let (router, _engine) = emulator();
    let vpc_id = created(
        &router,
        "the suite's VPC",
        "CreateVpc",
        &[p("CidrBlock", "10.182.0.0/16")],
        "vpcId",
    )
    .await;

    for kind in kinds() {
        let case = kind.case;
        let mut ids = Vec::new();
        for index in 0..2 {
            ids.push(
                created(
                    &router,
                    case,
                    kind.action,
                    &create_params(&kind, &vpc_id, index),
                    kind.reported,
                )
                .await,
            );
        }

        for id in &ids {
            let (_prefix, suffix) = id
                .rsplit_once('-')
                .unwrap_or_else(|| panic!("case {case:?}: {id:?} carries no `-`"));
            assert_eq!(
                suffix.len(),
                LONG_RESOURCE_ID_DIGITS,
                "case {case:?}: expected {LONG_RESOURCE_ID_DIGITS} digits, got {id:?}"
            );
            assert!(
                suffix.bytes().all(|digit| HEX_DIGITS.bytes().any(|hex| hex == digit)),
                "case {case:?}: expected lowercase hexadecimal digits, got {id:?}"
            );
            assert!(
                suffix.starts_with('0'),
                "case {case:?}: a long form carries 68 bits for a 64-bit identifier, so an \
                 issued id reads `<prefix>-0…`, got {id:?}"
            );
        }

        let (earlier, later) = (
            identifier_of(case, &ids[0]),
            identifier_of(case, &ids[1]),
        );
        assert!(
            later.saturating_sub(earlier) > 1,
            "case {case:?}: expected the second create's identifier to be no neighbour of the \
             first's, got {earlier} and {later}"
        );

        let Some((describe, member, not_found)) = kind.described_by else {
            continue;
        };
        for derived in neighbours_at(case, &ids[0], 0) {
            let row = format!("{case}: {derived} derived from the live {}", ids[0]);
            let (status, body) = api(&router, describe, &indexed(member, &[&derived])).await;
            assert_eq!(
                status, 400,
                "case {row:?}: expected HTTP 400 from {describe}, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                not_found,
                "case {row:?}: expected {not_found}, got body {body}"
            );
        }
    }
}

/// The prefixes the mint is driven with below: kinds whose ids this crate's own writers mint
/// from the shared mint, so the run spans more than one kind.
const MINTED_PREFIXES: [&str; 4] = ["subnet", "vpc", "sg", "eni"];

/// How many ids the mint is asked for below.
const MINTED_RUN: usize = 48;

/// RULE, at the mint: of every id it allots, the identifier is one the store reads back as
/// SPENT, while no id that differs from it in a single hexadecimal digit — at any position, to
/// any digit — is, so no request can be served another resource for a derived id. The same run
/// of calls allots the same ids, so nothing here is read off a clock or a random source.
#[test]
fn no_single_digit_neighbour_of_an_allotted_id_was_ever_allotted() {
    let engine = engine::InMemoryEngine::new();
    let state = engine.state::<Ec2State>();
    let mut store = state.lock();

    let minted: Vec<String> = (0..MINTED_RUN)
        .map(|index| store.next_id(MINTED_PREFIXES[index % MINTED_PREFIXES.len()]))
        .collect();

    let mut previous = 0_u128;
    for (index, id) in minted.iter().enumerate() {
        let case = format!("the id {index} of the run ({id})");
        let identifier = identifier_of(&case, id);
        assert!(
            store.allotted_long_identifier_was_spent(identifier),
            "case {case:?}: the mint must read back the identifier it allotted as spent, got \
             {identifier}"
        );
        assert!(
            identifier > previous.saturating_add(1),
            "case {case:?}: every allotment must climb clear of the one before it, got \
             {identifier} after {previous}"
        );
        previous = identifier;

        for position in 0..LONG_RESOURCE_ID_DIGITS {
            for derived in neighbours_at(&case, id, position) {
                let derived_identifier = identifier_of(&case, &derived);
                assert!(
                    !store.allotted_long_identifier_was_spent(derived_identifier),
                    "case {case:?}: the id {derived} differs from it in the digit at position \
                     {position} and must name no allotment, got one"
                );
            }
        }
    }

    // The same sequence of calls allots the same ids: the digits are derived from the store's
    // own position, never from a clock or a random source.
    let second_engine = engine::InMemoryEngine::new();
    let second_state = second_engine.state::<Ec2State>();
    let mut second_store = second_state.lock();
    let replayed: Vec<String> = (0..MINTED_RUN)
        .map(|index| second_store.next_id(MINTED_PREFIXES[index % MINTED_PREFIXES.len()]))
        .collect();
    assert_eq!(
        replayed, minted,
        "the same run of calls must allot the same ids, got {replayed:?} after {minted:?}"
    );
}
