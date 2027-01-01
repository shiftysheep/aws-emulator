// SPDX-License-Identifier: CC0-1.0

//! The TEMPLATES EC2 words its request-validation refusals in, driven over the wire the
//! service actually speaks (`ec2Query`, README.md / OPERATIONS.md "Wire protocol").
//!
//! A refusal is part of the contract a caller programs against: the code it branches on and
//! the sentence it reads the rule out of are as much the answer as a 200 body is. Each rule
//! below is one refusal CLASS, and each table's rows differ along what that class generalises
//! over — the value, the member, the address family, the operation — so the rule is asserted
//! rather than the one request that exposed it:
//!
//! * A PAGE SIZE OUTSIDE THE RANGE A READ OF THE INSTANCE-TYPE CATALOG PUBLISHES is refused
//!   with the whole permitted interval, whichever end the value fell outside, with each
//!   member's own `@range` bounds.
//! * AN ABSENT REQUIRED MEMBER OF THE KEY PAIR IMPORT is stated by EC2's core parameter
//!   validator, naming the parameter as the ec2Query wire spells it, whichever side of
//!   dispatch found it missing — absent altogether, or carried empty.
//! * A NETMASK LENGTH NO VPC BLOCK HAS is a bad value OF THE MEMBER THAT CARRIED IT, named on
//!   the parameter-value path, for either address family.
//! * A REQUEST THAT SAYS WHICH BLOCK A VPC COVERS TWICE names both wire members it may not
//!   combine.
//! * AN OVERLAPPING BLOCK GIVEN TO AN EXISTING SUBNET is refused in the address-family-neutral
//!   conflict sentence.
//! * SUBNET IDS FOR AN ENDPOINT TYPE THAT SERVES NONE, and every other member a VPC endpoint
//!   type cannot honour, are refused under EC2's parameter code, stating the types that DO
//!   accept them, by the create and by the modify alike.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, indexed};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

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

/// One `action` call that has to be refused 400, as the `(code, message)` it carries.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
) -> (String, String) {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    (error_code(&body), error_message(&body))
}

// ---------------------------------------------------------------------------
// A page size outside a published range: the whole interval
// ---------------------------------------------------------------------------

/// The sentence the reads of the instance-type catalog word for a page size outside the range
/// their `MaxResults` publishes, written out here rather than imported, so the suite pins the
/// WIRE text a client reads — including AWS's own spacing, which puts TWO spaces before the
/// group carrying the maximum.
fn interval_sentence(value: &str, minimum: i32, maximum: i32) -> String {
    format!(
        "Value ( {value} ) for parameter maxResults is invalid. \
         Expecting a value from ( {minimum} ) to  ( {maximum} )."
    )
}

/// THE RULE: a page size outside the published range earns EC2's own page-size code and the
/// sentence stating the WHOLE interval, with the bounds of the member that carried it.
///
/// The rows differ along what that generalises over: which end of the range the value fell
/// outside, how far outside it is (one past a bound, a page of none, a negative page), and
/// WHICH read is asked — the two publish different intervals (`DITOMaxResults` 5..1000 and
/// `DITMaxResults` 5..100,
/// `smithy_query(query="operation",operation="DescribeInstanceTypeOfferings")`), so the bounds
/// stated are read from each member's own `@range` rather than copied from the other.
#[tokio::test]
async fn a_page_size_outside_the_published_interval_states_the_whole_interval() {
    let (router, _engine) = super::ec2_query::emulator();
    let offerings = ec2::state::INSTANCE_TYPE_OFFERINGS_PAGE_SIZE_RANGE;
    let types = ec2::state::INSTANCE_TYPES_PAGE_SIZE_RANGE;

    // (case, action, the page size, the interval the sentence must state)
    let rows: [(&str, &str, &str, (i32, i32)); 8] = [
        (
            "one below the floor of the offerings read",
            "DescribeInstanceTypeOfferings",
            "4",
            offerings,
        ),
        (
            "one past the ceiling of the offerings read",
            "DescribeInstanceTypeOfferings",
            "1001",
            offerings,
        ),
        (
            "a page of none",
            "DescribeInstanceTypeOfferings",
            "0",
            offerings,
        ),
        (
            "a negative page",
            "DescribeInstanceTypeOfferings",
            "-1",
            offerings,
        ),
        (
            "far past the ceiling of the offerings read",
            "DescribeInstanceTypeOfferings",
            "100000",
            offerings,
        ),
        (
            "one below the floor of the instance-type read",
            "DescribeInstanceTypes",
            "4",
            types,
        ),
        (
            "one past the smaller ceiling of the instance-type read",
            "DescribeInstanceTypes",
            "101",
            types,
        ),
        (
            "a page of none asked of the instance-type read",
            "DescribeInstanceTypes",
            "0",
            types,
        ),
    ];

    for (case, action, page_size, (minimum, maximum)) in rows {
        let (code, message) = refused(case, &router, action, &[param("MaxResults", page_size)]).await;
        assert_eq!(
            code,
            ec2::state::INVALID_MAX_RESULTS,
            "case {case:?}: expected {} from {action}, got {code:?}",
            ec2::state::INVALID_MAX_RESULTS
        );
        let expected = interval_sentence(page_size, minimum, maximum);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // Each published bound itself is SERVED: the refusals above are about what lies outside
    // the interval, not about naming a page size at all.
    for (action, bounds) in [
        ("DescribeInstanceTypeOfferings", offerings),
        ("DescribeInstanceTypes", types),
    ] {
        for page_size in [bounds.0, bounds.1] {
            let case = format!("{action} at the published page size {page_size}");
            ok(
                &case,
                &router,
                action,
                &[param("MaxResults", &page_size.to_string())],
            )
            .await;
        }
    }
}

// ---------------------------------------------------------------------------
// An absent required member of the key pair import
// ---------------------------------------------------------------------------

/// A base64 blob the key pair import can READ as bytes: every row below is refused for the
/// member under test, so what the bytes say is never reached.
const SOME_MATERIAL: &str = "c3NoLXJzYQ==";

/// THE RULE: the key pair import is refused for a required member it was not given with EC2's
/// core parameter validator sentence, naming the parameter as the ec2Query wire spells it
/// (`ImportKeyPairRequest$KeyName` and `$PublicKeyMaterial` each declare that `ec2QueryName`).
///
/// The rows differ along which member is missing and HOW it is missing — left out of the
/// request altogether, so the boundary resolves it as absent, or carried EMPTY, which the
/// handler resolves. Both are the same mistake, so both read one sentence.
#[tokio::test]
async fn an_absent_required_member_of_the_key_pair_import_names_the_wire_parameter() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the members the request carries, the parameter the refusal must name)
    let rows: [(&str, Vec<Param>, &str); 4] = [
        (
            "no key name at all",
            vec![param("PublicKeyMaterial", SOME_MATERIAL)],
            ec2::state::KEY_PAIR_NAME_WIRE_PARAMETER,
        ),
        (
            "an empty key name",
            vec![
                param("KeyName", ""),
                param("PublicKeyMaterial", SOME_MATERIAL),
            ],
            ec2::state::KEY_PAIR_NAME_WIRE_PARAMETER,
        ),
        (
            "no public key material at all",
            vec![param("KeyName", "fixture-import")],
            ec2::state::PUBLIC_KEY_MATERIAL_PARAMETER,
        ),
        (
            "an empty public key material",
            vec![
                param("KeyName", "fixture-import"),
                param("PublicKeyMaterial", ""),
            ],
            ec2::state::PUBLIC_KEY_MATERIAL_PARAMETER,
        ),
    ];

    for (case, params, parameter) in rows {
        let (code, message) = refused(case, &router, "ImportKeyPair", &params).await;
        assert_eq!(
            code,
            ec2::state::MISSING_PARAMETER,
            "case {case:?}: expected {}, got {code:?}",
            ec2::state::MISSING_PARAMETER
        );
        let expected = format!("The request must contain the parameter {parameter}");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The VPC block: a size no block has, and a request that names the block twice
// ---------------------------------------------------------------------------

/// The IPv4 space provisioned to the pool the netmask-length rows allocate out of: wide
/// enough that a block of every size a VPC's IPv4 CIDR may be fits inside it beside the
/// others.
const IPV4_POOL_SPACE: &str = "10.208.0.0/12";

/// The IPv6 space provisioned to the pool the IPv6 rows allocate out of: a `/40`, so a block
/// of every size a VPC's IPv6 CIDR may be fits inside it.
const IPV6_POOL_SPACE: &str = "2001:db8:ae00::/40";

/// One IPAM pool of `family` with `space` provisioned to it, as its id.
///
/// "The locale is the Amazon Web Services Region where this IPAM pool is available for
/// allocations" (`AllocateIpamPoolCidr`), so the pool names the Region every call here is
/// signed for.
async fn pool_with_space(
    case: &str,
    router: &MultiServiceRouter,
    family: &str,
    space: &str,
) -> String {
    let ipam = ok(case, router, "CreateIpam", &[]).await;
    let scope_id = member(case, &ipam, "privateDefaultScopeId");
    let created = ok(
        case,
        router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &scope_id),
            param("AddressFamily", family),
            param("Locale", REGION),
        ],
    )
    .await;
    let pool_id = member(case, &created, "ipamPoolId");
    ok(
        case,
        router,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", space)],
    )
    .await;
    pool_id
}

/// THE RULE: a netmask length outside the block sizes a VPC's CIDR comes in is a bad VALUE of
/// the member that carried it — EC2's parameter-value code, naming that member and the length
/// the request sent — rather than a fault of a CIDR block nothing was asked to cut.
///
/// The rows differ along the address family, which bound the length fell outside, and (for
/// IPv6, whose sizes come in steps of four) a length inside the bounds but off the step. Each
/// family's accepted sizes are served out of the same pool, so the refusals are about the
/// length and not about the pool's space.
#[tokio::test]
async fn a_netmask_length_no_vpc_block_has_names_the_member_that_carried_it() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the netmask-length table";
    let ipv4_pool = pool_with_space(case, &router, ec2::state::ADDRESS_FAMILY_IPV4, IPV4_POOL_SPACE).await;
    let ipv6_pool = pool_with_space(case, &router, ec2::state::ADDRESS_FAMILY_IPV6, IPV6_POOL_SPACE).await;

    // (case, the member the length arrives under, the length, the pool it asks)
    let rows: [(&str, &str, &str, &str); 7] = [
        ("far below the smallest IPv4 VPC block", "Ipv4NetmaskLength", "8", &ipv4_pool),
        ("one below the smallest IPv4 VPC block", "Ipv4NetmaskLength", "15", &ipv4_pool),
        ("one past the largest IPv4 VPC block", "Ipv4NetmaskLength", "29", &ipv4_pool),
        ("a single IPv4 address", "Ipv4NetmaskLength", "32", &ipv4_pool),
        ("one below the smallest IPv6 VPC block", "Ipv6NetmaskLength", "40", &ipv6_pool),
        ("past the largest IPv6 VPC block", "Ipv6NetmaskLength", "64", &ipv6_pool),
        ("an IPv6 size off the published step", "Ipv6NetmaskLength", "58", &ipv6_pool),
    ];

    for (row, length_member, length, pool_id) in rows {
        let ipv6 = length_member.starts_with("Ipv6");
        let mut params = vec![param("CidrBlock", "10.211.0.0/16")];
        if ipv6 {
            params.push(param("Ipv6IpamPoolId", pool_id));
        } else {
            // The IPv4 block then comes OUT of the pool, so the request names no block of its
            // own.
            params.clear();
            params.push(param("Ipv4IpamPoolId", pool_id));
        }
        params.push(param(length_member, length));
        let (code, message) = refused(row, &router, "CreateVpc", &params).await;
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_VALUE,
            "case {row:?}: expected {}, got {code:?}",
            ec2::state::INVALID_PARAMETER_VALUE
        );
        // The member is named as the ec2Query wire carries it: lowerCamel.
        let parameter = format!(
            "{}{}",
            length_member[..1].to_lowercase(),
            &length_member[1..]
        );
        let expected = format!("Value ({length}) for parameter {parameter} is invalid");
        assert_eq!(
            message, expected,
            "case {row:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A size each family DOES come in is served, so the refusals above are about the length
    // alone. Each IPv4 size asks a pool of its own: a pool hands a block out ONCE, and what is
    // under test is the size rather than what another row already took.
    for (row, length) in [
        ("the largest IPv4 VPC block", "16"),
        ("a smaller IPv4 VPC block", "24"),
        ("the smallest IPv4 VPC block", "28"),
    ] {
        let pool = pool_with_space(row, &router, ec2::state::ADDRESS_FAMILY_IPV4, IPV4_POOL_SPACE)
            .await;
        ok(
            row,
            &router,
            "CreateVpc",
            &[
                param("Ipv4IpamPoolId", &pool),
                param("Ipv4NetmaskLength", length),
            ],
        )
        .await;
    }
    ok(
        "an IPv6 block on the published step",
        &router,
        "CreateVpc",
        &[
            param("CidrBlock", "10.212.0.0/16"),
            param("Ipv6IpamPoolId", &ipv6_pool),
            param("Ipv6NetmaskLength", "56"),
        ],
    )
    .await;
}

/// THE OTHER HALF OF THE SAME RULE: a size is the size of a block to be cut OUT OF A POOL, so
/// it means nothing without the pool — and EC2 states that dependency in the same fixed text
/// around the same two quoted wire members, differing in the one word that says the pair MUST
/// accompany each other.
///
/// The rows are the two address families, each with its own pair of members.
#[tokio::test]
async fn a_size_named_without_the_pool_to_cut_it_names_both_wire_members() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the members the request carries, the member named first, the one it needs)
    let rows: [(&str, Vec<Param>, &str, &str); 2] = [
        (
            "an IPv4 size with no pool to cut it",
            vec![param("Ipv4NetmaskLength", "24")],
            "ipv4NetmaskLength",
            "ipv4IpamPoolId",
        ),
        (
            "an IPv6 size with no pool to cut it",
            vec![
                param("CidrBlock", "10.217.0.0/16"),
                param("Ipv6NetmaskLength", "56"),
            ],
            "ipv6NetmaskLength",
            "ipv6IpamPoolId",
        ),
    ];

    for (case, params, parameter, other) in rows {
        let (code, message) = refused(case, &router, "CreateVpc", &params).await;
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_COMBINATION,
            "case {case:?}: expected {}, got {code:?}",
            ec2::state::INVALID_PARAMETER_COMBINATION
        );
        let expected =
            format!("The parameter '{parameter}' may only be used in combination with '{other}'.");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// THE RULE: a request that says which block a VPC covers TWICE — by naming the block and by
/// asking a pool for a size — is refused naming the two wire members that may not be combined,
/// so the caller can map the complaint back to what it sent.
///
/// The rows are the two address families: each pair is the same rule about that family's own
/// members.
#[tokio::test]
async fn naming_both_a_block_and_a_size_names_both_wire_members() {
    let (router, _engine) = super::ec2_query::emulator();
    // A pool id of the right shape: the pair is judged from the REQUEST alone, before any pool
    // is looked up, so the refusal cannot depend on what the account holds.
    const SOME_POOL: &str = "ipam-pool-0123456789abcdef0";

    // (case, the members the request carries, the member named first, the one it may not join)
    let rows: [(&str, Vec<Param>, &str, &str); 2] = [
        (
            "an IPv4 block beside a size for the pool to cut",
            vec![
                param("CidrBlock", "10.213.0.0/16"),
                param("Ipv4IpamPoolId", SOME_POOL),
                param("Ipv4NetmaskLength", "24"),
            ],
            "ipv4NetmaskLength",
            "cidrBlock",
        ),
        (
            "an IPv6 block beside a size for the pool to cut",
            vec![
                param("CidrBlock", "10.214.0.0/16"),
                param("Ipv6IpamPoolId", SOME_POOL),
                param("Ipv6CidrBlock", "2001:db8:af00::/56"),
                param("Ipv6NetmaskLength", "56"),
            ],
            "ipv6NetmaskLength",
            "ipv6CidrBlock",
        ),
    ];

    for (case, params, parameter, other) in rows {
        let (code, message) = refused(case, &router, "CreateVpc", &params).await;
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_COMBINATION,
            "case {case:?}: expected {}, got {code:?}",
            ec2::state::INVALID_PARAMETER_COMBINATION
        );
        let expected =
            format!("The parameter '{parameter}' may not be used in combination with '{other}'.");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// An overlapping block given to an existing subnet
// ---------------------------------------------------------------------------

/// The IPv6 block the fixture VPC of the conflict rows brings.
const VPC_IPV6_BLOCK: &str = "2001:db8:b000::/40";

/// The EC2 address pool that block is declared to come out of ("You must also specify
/// Ipv6Pool in the request", `CreateVpcRequest$Ipv6CidrBlock`).
const IPV6_POOL: &str = "ipv6pool-ec2-0123456789abcdef0";

/// THE RULE: a block that overlaps one a subnet of the VPC already holds is refused
/// `InvalidSubnet.Conflict` in the address-family-NEUTRAL sentence when the block is given to a
/// subnet that already exists — a call given ONE block has already said which family it means.
///
/// The rows differ along the shape of the overlap: the block the neighbour holds, a block that
/// contains it, and a block inside it.
#[tokio::test]
async fn an_overlapping_block_for_an_existing_subnet_states_no_address_family() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the conflict table";
    let vpc = ok(
        case,
        &router,
        "CreateVpc",
        &[
            param("CidrBlock", "10.215.0.0/16"),
            param("Ipv6CidrBlock", VPC_IPV6_BLOCK),
            param("Ipv6Pool", IPV6_POOL),
        ],
    )
    .await;
    let vpc_id = member(case, &vpc, "vpcId");
    let held = "2001:db8:b000:4::/64";
    ok(
        case,
        &router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", "10.215.1.0/24"),
            param("Ipv6CidrBlock", held),
        ],
    )
    .await;

    for (index, (row, block)) in [
        ("the block the neighbour holds", held),
        ("a block that contains it", "2001:db8:b000::/60"),
        ("a block inside it", "2001:db8:b000:4::/64"),
    ]
    .into_iter()
    .enumerate()
    {
        // Each row needs a subnet of its own: a subnet holds at most one IPv6 block, and the
        // limit is a different refusal from the overlap.
        let subnet = ok(
            row,
            &router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &format!("10.215.{}.0/24", index + 10)),
            ],
        )
        .await;
        let subnet_id = member(row, &subnet, "subnetId");
        let (code, message) = refused(
            row,
            &router,
            "AssociateSubnetCidrBlock",
            &[
                param("SubnetId", &subnet_id),
                param("Ipv6CidrBlock", block),
            ],
        )
        .await;
        assert_eq!(
            code, "InvalidSubnet.Conflict",
            "case {row:?}: expected InvalidSubnet.Conflict, got {code:?}"
        );
        let expected = format!("The CIDR '{block}' conflicts with another subnet");
        assert_eq!(
            message, expected,
            "case {row:?}: expected {expected:?}, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Subnet ids for a VPC endpoint type that serves none
// ---------------------------------------------------------------------------

/// The endpoint service every endpoint row below is created to.
const ENDPOINT_SERVICE: &str = "com.amazonaws.us-east-1.s3";

/// THE RULE: a member named for an endpoint type that cannot honour it — subnets for a type
/// that places no endpoint network interface, security groups for one that has no interface to
/// attach them to, route tables for one that is not reached through a route — is refused under
/// EC2's own parameter code, in the sentence that states which types DO accept that member, so
/// a caller learns where the member is legal rather than only that this type does not take it.
///
/// The rows differ along WHICH member is at fault, which type the request asks for, how many
/// ids it names, and which CALL carries it (the create of an endpoint and the modify that would
/// give one the member, on either side of the modify's add/remove pair). The contrast row
/// creates an endpoint of a type that DOES serve subnets with the same subnet, so the refusals
/// are about the type and not about the resources named.
#[tokio::test]
async fn a_member_an_endpoint_type_cannot_honour_names_the_supported_types() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the endpoint table";
    let vpc = ok(
        case,
        &router,
        "CreateVpc",
        &[param("CidrBlock", "10.216.0.0/16")],
    )
    .await;
    let vpc_id = member(case, &vpc, "vpcId");
    let mut subnets: Vec<String> = Vec::new();
    for (index, zone) in ["us-east-1a", "us-east-1b"].into_iter().enumerate() {
        let body = ok(
            case,
            &router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &format!("10.216.{}.0/24", index + 1)),
                param("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(member(case, &body, "subnetId"));
    }
    let route_table = {
        let body = ok(
            case,
            &router,
            "CreateRouteTable",
            &[param("VpcId", &vpc_id)],
        )
        .await;
        member(case, &body, "routeTableId")
    };
    let gateway = ok(
        case,
        &router,
        "CreateVpcEndpoint",
        &[
            param("VpcId", &vpc_id),
            param("ServiceName", ENDPOINT_SERVICE),
            param("VpcEndpointType", ec2::state::VPC_ENDPOINT_TYPE_GATEWAY),
        ],
    )
    .await;
    let gateway_id = member(case, &gateway, "vpcEndpointId");
    let interface = ok(
        case,
        &router,
        "CreateVpcEndpoint",
        &[
            param("VpcId", &vpc_id),
            param("ServiceName", ENDPOINT_SERVICE),
            param("VpcEndpointType", ec2::state::VPC_ENDPOINT_TYPE_INTERFACE),
            param("SubnetId.1", &subnets[0]),
            // "To use a private hosted zone, you must set the following VPC attributes to true"
            // (`PrivateDnsEnabled`), which this fixture VPC does not: every row here is about
            // another member, so no endpoint asks for a private hosted zone.
            param("PrivateDnsEnabled", "false"),
        ],
    )
    .await;
    let interface_id = member(case, &interface, "vpcEndpointId");

    /// The sentence EC2 words for `label`, listing `types` — written out here rather than
    /// imported, so the suite pins the wire text a client reads. The ROUTE TABLE member has a
    /// sentence of its own, worded below.
    fn unsupported(label: &str, types: &[&str]) -> String {
        format!(
            "{label} are only supported for {} type VPC Endpoints.",
            types.join(" and ")
        )
    }
    let subnet_sentence = unsupported(
        "Subnet IDs",
        &[
            ec2::state::VPC_ENDPOINT_TYPE_INTERFACE,
            ec2::state::VPC_ENDPOINT_TYPE_GATEWAY_LOAD_BALANCER,
        ],
    );
    let group_sentence = unsupported(
        "Security Group IDs",
        &[ec2::state::VPC_ENDPOINT_TYPE_INTERFACE],
    );
    let table_sentence = format!(
        "Route table IDs are only supported for {} type VPC Endpoint.",
        ec2::state::VPC_ENDPOINT_TYPE_GATEWAY
    );

    // (case, the action, the members the request carries, the sentence it must be refused with)
    let gateway_create = |members: Vec<Param>| -> Vec<Param> {
        let mut params = vec![
            param("VpcId", &vpc_id),
            param("ServiceName", ENDPOINT_SERVICE),
            param("VpcEndpointType", ec2::state::VPC_ENDPOINT_TYPE_GATEWAY),
        ];
        params.extend(members);
        params
    };
    let rows: Vec<(&str, &str, Vec<Param>, &String)> = vec![
        (
            "a gateway endpoint created in one subnet",
            "CreateVpcEndpoint",
            gateway_create(indexed("SubnetId", &[subnets[0].as_str()])),
            &subnet_sentence,
        ),
        (
            "a gateway endpoint created in two subnets",
            "CreateVpcEndpoint",
            gateway_create(indexed(
                "SubnetId",
                &[subnets[0].as_str(), subnets[1].as_str()],
            )),
            &subnet_sentence,
        ),
        (
            // The default type is Gateway, so a request that names no type at all is held to
            // the same rule.
            "an endpoint of the defaulted type created in a subnet",
            "CreateVpcEndpoint",
            {
                let mut params = vec![
                    param("VpcId", &vpc_id),
                    param("ServiceName", ENDPOINT_SERVICE),
                ];
                params.extend(indexed("SubnetId", &[subnets[0].as_str()]));
                params
            },
            &subnet_sentence,
        ),
        (
            "a gateway endpoint created with a security group",
            "CreateVpcEndpoint",
            gateway_create(indexed("SecurityGroupId", &["sg-0000000000000beef"])),
            &group_sentence,
        ),
        (
            "an interface endpoint created with a route table",
            "CreateVpcEndpoint",
            {
                let mut params = vec![
                    param("VpcId", &vpc_id),
                    param("ServiceName", ENDPOINT_SERVICE),
                    param("VpcEndpointType", ec2::state::VPC_ENDPOINT_TYPE_INTERFACE),
                    param("SubnetId.1", &subnets[0]),
                    param("PrivateDnsEnabled", "false"),
                ];
                params.extend(indexed("RouteTableId", &[route_table.as_str()]));
                params
            },
            &table_sentence,
        ),
        (
            "a subnet added to a gateway endpoint",
            "ModifyVpcEndpoint",
            {
                let mut params = vec![param("VpcEndpointId", &gateway_id)];
                params.extend(indexed("AddSubnetId", &[subnets[0].as_str()]));
                params
            },
            &subnet_sentence,
        ),
        (
            "a subnet removed from a gateway endpoint",
            "ModifyVpcEndpoint",
            {
                let mut params = vec![param("VpcEndpointId", &gateway_id)];
                params.extend(indexed("RemoveSubnetId", &[subnets[0].as_str()]));
                params
            },
            &subnet_sentence,
        ),
        (
            "a security group added to a gateway endpoint",
            "ModifyVpcEndpoint",
            {
                let mut params = vec![param("VpcEndpointId", &gateway_id)];
                params.extend(indexed("AddSecurityGroupId", &["sg-0000000000000beef"]));
                params
            },
            &group_sentence,
        ),
        (
            "a route table added to an interface endpoint",
            "ModifyVpcEndpoint",
            {
                let mut params = vec![param("VpcEndpointId", &interface_id)];
                params.extend(indexed("AddRouteTableId", &[route_table.as_str()]));
                params
            },
            &table_sentence,
        ),
    ];

    for (row, action, params, expected) in rows {
        let (code, message) = refused(row, &router, action, &params).await;
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER,
            "case {row:?}: expected {} from {action}, got {code:?}",
            ec2::state::INVALID_PARAMETER
        );
        assert_eq!(
            &message, expected,
            "case {row:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The same subnet serves an endpoint of a type that DOES place an interface in one: the
    // interface endpoint above was created with it, and a second one is served too, so the
    // refusals are about the TYPE and not about the subnet. Only the interface type is driven
    // here, because the other subnet-bearing type needs an endpoint service that offers it and
    // the catalogue publishes this one for Gateway and Interface.
    let mut params = vec![
        param("VpcId", &vpc_id),
        param("ServiceName", ENDPOINT_SERVICE),
        param("VpcEndpointType", ec2::state::VPC_ENDPOINT_TYPE_INTERFACE),
        param("PrivateDnsEnabled", "false"),
    ];
    params.extend(indexed("SubnetId", &[subnets[1].as_str()]));
    ok(
        "an interface endpoint in another of the subnets",
        &router,
        "CreateVpcEndpoint",
        &params,
    )
    .await;
}
