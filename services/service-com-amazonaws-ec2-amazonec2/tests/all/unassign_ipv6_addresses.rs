// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `UnassignIpv6Addresses`, driven over the wire the service actually
//! speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=UnassignIpv6Addresses`, answered with XML (README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! The rule under test is that AN UNASSIGNMENT TAKES THE IPv6 ADDRESSES AND IPv6 PREFIX
//! DELEGATION PREFIXES THE REQUEST NAMES OFF THE NAMED NETWORK INTERFACE: the call answers
//! what it took off, a later `DescribeNetworkInterfaces` reports only what the interface
//! still holds, and the space goes back to the subnet's block so another interface of the
//! account can be given it. A request naming a value the interface does not hold takes
//! nothing off at all.
//!
//! Every table row is a distinct input along what that generalises over — how many values are
//! named, how each was spelled, addresses against prefixes against both, a subset against all
//! of them, the same value named twice — so no single call is the specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message, indexed};
use super::wire::{child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The IPv6 block the fixture VPC brings from the account's own address space, so every block
/// in this suite is a known value rather than one the emulator minted.
const VPC_IPV6_BLOCK: &str = "2001:db8:f::/56";

/// The IPv6 address pool the fixture VPC's block is brought from.
const IPV6_POOL: &str = "ipv6pool-ec2-0123456789abcdef0";

/// The IPv6 block of the subnet every interface here sits in: a `/64` of [`VPC_IPV6_BLOCK`].
const SUBNET_IPV6_BLOCK: &str = "2001:db8:f:1::/64";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    super::ec2_query::element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The emulator, plus a subnet holding [`SUBNET_IPV6_BLOCK`] — every interface of a suite row
/// is created in it, so each row takes its space out of the one block.
async fn fixtures(case: &str) -> (MultiServiceRouter, String) {
    let (router, _engine) = super::ec2_query::emulator();
    let created = ok(
        case,
        &router,
        "CreateVpc",
        &[
            param("CidrBlock", "10.150.0.0/16"),
            param("Ipv6CidrBlock", VPC_IPV6_BLOCK),
            param("Ipv6Pool", IPV6_POOL),
        ],
    )
    .await;
    let vpc_id = member(case, &created, "vpcId");
    let body = ok(
        case,
        &router,
        "CreateSubnet",
        &[param("VpcId", &vpc_id), param("CidrBlock", "10.150.1.0/24")],
    )
    .await;
    let subnet_id = member(case, &body, "subnetId");
    let associated = ok(
        case,
        &router,
        "AssociateSubnetCidrBlock",
        &[
            param("SubnetId", &subnet_id),
            param("Ipv6CidrBlock", SUBNET_IPV6_BLOCK),
        ],
    )
    .await;
    let block = member(case, &associated, "ipv6CidrBlock");
    assert_eq!(
        block, SUBNET_IPV6_BLOCK,
        "case {case:?}: the fixture subnet must hold {SUBNET_IPV6_BLOCK}, got {block:?}"
    );
    (router, subnet_id)
}

/// A fresh network interface in `subnet_id`, as its id — so every row acts on an interface of
/// its own and no row depends on another's addresses.
async fn create_interface(case: &str, router: &MultiServiceRouter, subnet_id: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateNetworkInterface",
        &[param("SubnetId", subnet_id)],
    )
    .await;
    member(case, &body, "networkInterfaceId")
}

/// The form fields of one assignment or unassignment: the addresses it names and the prefixes
/// it names. `Ipv6Prefixes` carries no `@ec2QueryName`, so ec2Query spells it with its
/// `@xmlName`, `Ipv6Prefix.N`
/// (`smithy_query(query="operation",operation="UnassignIpv6Addresses")`).
fn ipv6_params(network_interface_id: &str, addresses: &[&str], prefixes: &[&str]) -> Vec<Param> {
    let mut params = vec![param("NetworkInterfaceId", network_interface_id)];
    params.extend(indexed("Ipv6Addresses", addresses));
    params.extend(indexed("Ipv6Prefix", prefixes));
    params
}

/// One `AssignIpv6Addresses` call that has to succeed.
async fn assign(
    case: &str,
    router: &MultiServiceRouter,
    network_interface_id: &str,
    addresses: &[&str],
    prefixes: &[&str],
) -> String {
    ok(
        case,
        router,
        "AssignIpv6Addresses",
        &ipv6_params(network_interface_id, addresses, prefixes),
    )
    .await
}

/// One `UnassignIpv6Addresses` call, as its HTTP status and body.
async fn unassign(
    router: &MultiServiceRouter,
    network_interface_id: &str,
    addresses: &[&str],
    prefixes: &[&str],
) -> (u16, String) {
    call(
        router,
        "UnassignIpv6Addresses",
        &ipv6_params(network_interface_id, addresses, prefixes),
    )
    .await
}

/// The text of every `<item>` of the response envelope's `set` member.
fn answered_set(case: &str, body: &str, set: &str) -> Vec<String> {
    let parsed = document(case, body);
    set_items(parsed.root_element(), set)
        .into_iter()
        .map(|item| item.text().unwrap_or_default().to_string())
        .collect()
}

/// One member of every entry of the `set` the describe reports for `network_interface_id` —
/// what a LATER CALLER sees, read through the one implemented reader of these records.
async fn described_set(
    router: &MultiServiceRouter,
    case: &str,
    network_interface_id: &str,
    set: &str,
    entry_member: &str,
) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &[network_interface_id]),
    )
    .await;
    let parsed = document(case, &body);
    let interface = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && child_text(*node, "networkInterfaceId").as_deref() == Some(network_interface_id)
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: no {network_interface_id} in the describe body {body}")
        });
    set_items(interface, set)
        .into_iter()
        .filter_map(|item| child_text(item, entry_member))
        .collect()
}

/// The IPv6 addresses `DescribeNetworkInterfaces` reports for one interface.
async fn described_addresses(
    router: &MultiServiceRouter,
    case: &str,
    network_interface_id: &str,
) -> Vec<String> {
    described_set(
        router,
        case,
        network_interface_id,
        "ipv6AddressesSet",
        "ipv6Address",
    )
    .await
}

/// The IPv6 prefixes `DescribeNetworkInterfaces` reports for one interface.
async fn described_prefixes(
    router: &MultiServiceRouter,
    case: &str,
    network_interface_id: &str,
) -> Vec<String> {
    described_set(
        router,
        case,
        network_interface_id,
        "ipv6PrefixSet",
        "ipv6Prefix",
    )
    .await
}

/// What one row of the round-trip table assigns, what it then unassigns, and what each of the
/// two sides has to answer.
struct Row {
    /// The case name every assertion of the row names.
    case: &'static str,
    /// The IPv6 addresses the row assigns first.
    assigned_addresses: &'static [&'static str],
    /// The IPv6 prefixes the row assigns first.
    assigned_prefixes: &'static [&'static str],
    /// The addresses the unassignment NAMES, in the spelling it names them by.
    named_addresses: &'static [&'static str],
    /// The prefixes the unassignment NAMES, in the spelling it names them by.
    named_prefixes: &'static [&'static str],
    /// The addresses the call has to answer, canonical and de-duplicated.
    unassigned_addresses: &'static [&'static str],
    /// The prefixes the call has to answer, on the same terms.
    unassigned_prefixes: &'static [&'static str],
    /// The addresses the interface still holds afterwards.
    remaining_addresses: &'static [&'static str],
    /// The prefixes it still holds afterwards.
    remaining_prefixes: &'static [&'static str],
}

/// One row of the hand-back table: the case, the addresses and prefixes the first interface is
/// given, and the addresses and prefixes the second one then asks for.
type FreedRow = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);

/// One row of the refusal table: the case, the interface the request names, the addresses and
/// the prefixes it names, and the error code it earns.
type RefusalRow<'a> = (&'a str, &'a str, Vec<&'a str>, Vec<&'a str>, &'a str);

// ---------------------------------------------------------------------------
// What an unassignment takes off
// ---------------------------------------------------------------------------

/// The rule: the addresses and prefixes a request names come off the interface, the call
/// answers exactly those in canonical form, and a later `DescribeNetworkInterfaces` reports
/// only what is left.
///
/// The rows differ along what the rule generalises over: how many values are named, how each
/// was spelled (compressed, upper case, fully expanded), addresses against prefixes against
/// both, a subset against every value the interface holds, and the same value named twice.
#[tokio::test]
async fn an_unassignment_takes_what_it_names_off_the_interface() {
    let case = "unassignment";
    let (router, subnet_id) = fixtures(case).await;
    let router = &router;

    // The prefixes the rows name are aligned sub-blocks of [`SUBNET_IPV6_BLOCK`] above the
    // one that holds the addresses AWS reserves at the bottom of a subnet, at the one length
    // Prefix Delegation hands out (`ec2::state::IPV6_PREFIX_DELEGATION_PREFIX_LENGTH`).
    let rows: &[Row] = &[
        Row {
            case: "the one address the interface holds",
            assigned_addresses: &["2001:db8:f:1::10"],
            assigned_prefixes: &[],
            named_addresses: &["2001:db8:f:1::10"],
            named_prefixes: &[],
            unassigned_addresses: &["2001:db8:f:1::10"],
            unassigned_prefixes: &[],
            remaining_addresses: &[],
            remaining_prefixes: &[],
        },
        Row {
            case: "one of three addresses",
            assigned_addresses: &["2001:db8:f:1::20", "2001:db8:f:1::21", "2001:db8:f:1::22"],
            assigned_prefixes: &[],
            named_addresses: &["2001:db8:f:1::21"],
            named_prefixes: &[],
            unassigned_addresses: &["2001:db8:f:1::21"],
            unassigned_prefixes: &[],
            remaining_addresses: &["2001:db8:f:1::20", "2001:db8:f:1::22"],
            remaining_prefixes: &[],
        },
        Row {
            case: "every address the interface holds",
            assigned_addresses: &["2001:db8:f:1::30", "2001:db8:f:1::31"],
            assigned_prefixes: &[],
            named_addresses: &["2001:db8:f:1::30", "2001:db8:f:1::31"],
            named_prefixes: &[],
            unassigned_addresses: &["2001:db8:f:1::30", "2001:db8:f:1::31"],
            unassigned_prefixes: &[],
            remaining_addresses: &[],
            remaining_prefixes: &[],
        },
        Row {
            case: "an address named in upper case",
            assigned_addresses: &["2001:db8:f:1::4a"],
            assigned_prefixes: &[],
            named_addresses: &["2001:DB8:F:1::4A"],
            named_prefixes: &[],
            unassigned_addresses: &["2001:db8:f:1::4a"],
            unassigned_prefixes: &[],
            remaining_addresses: &[],
            remaining_prefixes: &[],
        },
        Row {
            case: "an address named fully expanded",
            assigned_addresses: &["2001:db8:f:1::50"],
            assigned_prefixes: &[],
            named_addresses: &["2001:0db8:000f:0001:0000:0000:0000:0050"],
            named_prefixes: &[],
            unassigned_addresses: &["2001:db8:f:1::50"],
            unassigned_prefixes: &[],
            remaining_addresses: &[],
            remaining_prefixes: &[],
        },
        Row {
            case: "the same address named twice",
            assigned_addresses: &["2001:db8:f:1::60", "2001:db8:f:1::61"],
            assigned_prefixes: &[],
            named_addresses: &["2001:db8:f:1::60", "2001:DB8:F:1::60"],
            named_prefixes: &[],
            unassigned_addresses: &["2001:db8:f:1::60"],
            unassigned_prefixes: &[],
            remaining_addresses: &["2001:db8:f:1::61"],
            remaining_prefixes: &[],
        },
        Row {
            case: "one of two delegated prefixes",
            assigned_addresses: &[],
            assigned_prefixes: &["2001:db8:f:1:1::/80", "2001:db8:f:1:2::/80"],
            named_addresses: &[],
            named_prefixes: &["2001:db8:f:1:1::/80"],
            unassigned_addresses: &[],
            unassigned_prefixes: &["2001:db8:f:1:1::/80"],
            remaining_addresses: &[],
            remaining_prefixes: &["2001:db8:f:1:2::/80"],
        },
        Row {
            case: "a prefix named in upper case",
            assigned_addresses: &[],
            assigned_prefixes: &["2001:db8:f:1:a::/80"],
            named_addresses: &[],
            named_prefixes: &["2001:DB8:F:1:A::/80"],
            unassigned_addresses: &[],
            unassigned_prefixes: &["2001:db8:f:1:a::/80"],
            remaining_addresses: &[],
            remaining_prefixes: &[],
        },
        Row {
            case: "addresses and prefixes in one call",
            assigned_addresses: &["2001:db8:f:1::70", "2001:db8:f:1::71"],
            assigned_prefixes: &["2001:db8:f:1:b::/80", "2001:db8:f:1:c::/80"],
            named_addresses: &["2001:db8:f:1::70"],
            named_prefixes: &["2001:db8:f:1:c::/80"],
            unassigned_addresses: &["2001:db8:f:1::70"],
            unassigned_prefixes: &["2001:db8:f:1:c::/80"],
            remaining_addresses: &["2001:db8:f:1::71"],
            remaining_prefixes: &["2001:db8:f:1:b::/80"],
        },
    ];

    for row in rows {
        let interface = create_interface(row.case, router, &subnet_id).await;
        if !row.assigned_addresses.is_empty() {
            assign(
                row.case,
                router,
                &interface,
                row.assigned_addresses,
                &[],
            )
            .await;
        }
        if !row.assigned_prefixes.is_empty() {
            assign(row.case, router, &interface, &[], row.assigned_prefixes).await;
        }

        let (status, body) = unassign(router, &interface, row.named_addresses, row.named_prefixes)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}/{row:?}: expected HTTP 200, got {status} with body {body}",
            row = row.case
        );
        let answered_interface = member(row.case, &body, "networkInterfaceId");
        assert_eq!(
            answered_interface, interface,
            "case {row:?}: expected the unassignment on {interface:?}, got \
             {answered_interface:?}",
            row = row.case
        );
        let addresses = answered_set(row.case, &body, "unassignedIpv6Addresses");
        assert_eq!(
            addresses, row.unassigned_addresses,
            "case {row:?}: expected the unassigned addresses {expected:?}, got {addresses:?}",
            row = row.case,
            expected = row.unassigned_addresses,
        );
        let prefixes = answered_set(row.case, &body, "unassignedIpv6PrefixSet");
        assert_eq!(
            prefixes, row.unassigned_prefixes,
            "case {row:?}: expected the unassigned prefixes {expected:?}, got {prefixes:?}",
            row = row.case,
            expected = row.unassigned_prefixes,
        );

        // The round trip: what a later caller sees is what the interface still holds.
        let described = described_addresses(router, row.case, &interface).await;
        assert_eq!(
            described, row.remaining_addresses,
            "case {row:?}: DescribeNetworkInterfaces reported the addresses {described:?}, \
             expected {expected:?}",
            row = row.case,
            expected = row.remaining_addresses,
        );
        let described = described_prefixes(router, row.case, &interface).await;
        assert_eq!(
            described, row.remaining_prefixes,
            "case {row:?}: DescribeNetworkInterfaces reported the prefixes {described:?}, \
             expected {expected:?}",
            row = row.case,
            expected = row.remaining_prefixes,
        );
    }
}

/// The rule's other half: the space an unassignment takes off goes back to the subnet's block,
/// so another interface of the account can be given exactly it — which is what pins that the
/// interface records ARE the in-use pool rather than a report beside one.
///
/// The rows differ in what was handed back: a single address, every address of an interface,
/// and a delegated prefix (a whole range, so an ADDRESS inside it becomes free too).
#[tokio::test]
async fn what_an_unassignment_takes_off_can_be_assigned_again() {
    let case = "freed";
    let (router, subnet_id) = fixtures(case).await;
    let router = &router;

    // (case, the addresses assigned, the prefixes assigned, the addresses the second interface
    //  then asks for, the prefixes it then asks for)
    let rows: [FreedRow; 4] = [
        (
            "one address handed back",
            &["2001:db8:f:1::100"],
            &[],
            &["2001:db8:f:1::100"],
            &[],
        ),
        (
            "two addresses handed back",
            &["2001:db8:f:1::110", "2001:db8:f:1::111"],
            &[],
            &["2001:db8:f:1::110", "2001:db8:f:1::111"],
            &[],
        ),
        (
            "a delegated prefix handed back",
            &[],
            &["2001:db8:f:1:11::/80"],
            &[],
            &["2001:db8:f:1:11::/80"],
        ),
        (
            // A prefix is a RANGE, so handing it back frees every address it covered.
            "an address inside a prefix handed back",
            &[],
            &["2001:db8:f:1:12::/80"],
            &["2001:db8:f:1:12::5"],
            &[],
        ),
    ];

    for (row, addresses, prefixes, wanted_addresses, wanted_prefixes) in rows {
        let holder = create_interface(row, router, &subnet_id).await;
        assign(row, router, &holder, addresses, prefixes).await;
        let (status, body) = unassign(router, &holder, addresses, prefixes).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected HTTP 200 from the unassignment, got {status} with {body}"
        );

        // The second interface asks for exactly what came off the first: an address or range
        // something still held would be refused `InvalidIPAddress.InUse`.
        let taker = create_interface(row, router, &subnet_id).await;
        let (status, body) = call(
            router,
            "AssignIpv6Addresses",
            &ipv6_params(&taker, wanted_addresses, wanted_prefixes),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected the freed space to be assignable again, got {status} \
             with body {body}"
        );
        let described = described_addresses(router, row, &taker).await;
        assert_eq!(
            described, wanted_addresses,
            "case {row:?}: expected the second interface to hold {wanted_addresses:?}, got \
             {described:?}"
        );
        let described = described_prefixes(router, row, &taker).await;
        assert_eq!(
            described, wanted_prefixes,
            "case {row:?}: expected the second interface to hold {wanted_prefixes:?}, got \
             {described:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// What an unassignment refuses
// ---------------------------------------------------------------------------

/// The rule's refusals: a request that does not name a usable interface, names nothing to
/// unassign, or names a value the interface does not hold is refused with the code that says
/// why, and NOTHING comes off the interface.
///
/// The rows differ along the ways one request can fail: the form of the interface id (both
/// published lengths, a digit too few, another resource kind, text that is no id), the values
/// named (none at all, text that is no IPv6 address, text that is no CIDR block), and what the
/// interface holds (an address it never held, one another interface holds, a prefix it never
/// held, and a batch mixing one it holds with one it does not).
#[tokio::test]
async fn an_unassignment_it_cannot_make_is_refused_and_takes_nothing_off() {
    let case = "refusals";
    let (router, subnet_id) = fixtures(case).await;
    let router = &router;

    let subject = create_interface(case, router, &subnet_id).await;
    let held: &[&str] = &["2001:db8:f:1::200", "2001:db8:f:1::201"];
    let held_prefix = "2001:db8:f:1:21::/80";
    assign(case, router, &subject, held, &[]).await;
    assign(case, router, &subject, &[], &[held_prefix]).await;

    // Another interface holding an address of the same block: an address is held by one
    // interface at a time, so naming it on the subject is naming one the subject never held.
    let other = create_interface(case, router, &subnet_id).await;
    let other_address = "2001:db8:f:1::300";
    assign(case, router, &other, &[other_address], &[]).await;

    // (case, the interface the request names, the addresses it names, the prefixes it names,
    //  the error code it earns)
    let rows: Vec<RefusalRow<'_>> = vec![
        (
            "a long id no interface has",
            "eni-00000000000000000",
            vec![held[0]],
            vec![],
            "InvalidNetworkInterfaceID.NotFound",
        ),
        (
            "a short id no interface has",
            "eni-0123abcd",
            vec![held[0]],
            vec![],
            "InvalidNetworkInterfaceID.NotFound",
        ),
        (
            "an id a hexadecimal digit too short",
            "eni-0123456789abcdef",
            vec![held[0]],
            vec![],
            "InvalidNetworkInterfaceId.Malformed",
        ),
        (
            "another resource kind's id",
            "subnet-0123456789abcdef0",
            vec![held[0]],
            vec![],
            "InvalidNetworkInterfaceId.Malformed",
        ),
        (
            "text that is no id at all",
            "not-an-id",
            vec![held[0]],
            vec![],
            "InvalidNetworkInterfaceId.Malformed",
        ),
        (
            "no addresses and no prefixes",
            &subject,
            vec![],
            vec![],
            "MissingParameter",
        ),
        (
            "text that is no IPv6 address",
            &subject,
            vec!["10.150.1.5"],
            vec![],
            "InvalidParameterValue",
        ),
        (
            "an IPv6 address with no host part spelled",
            &subject,
            vec!["2001:db8:f:1::/64"],
            vec![],
            "InvalidParameterValue",
        ),
        (
            "text that is no IPv6 CIDR block",
            &subject,
            vec![],
            vec!["2001:db8:f:1:21::"],
            "InvalidParameterValue",
        ),
        (
            "an address the interface never held",
            &subject,
            vec!["2001:db8:f:1::999"],
            vec![],
            "InvalidParameterValue",
        ),
        (
            "an address another interface holds",
            &subject,
            vec![other_address],
            vec![],
            "InvalidParameterValue",
        ),
        (
            "a prefix the interface never held",
            &subject,
            vec![],
            vec!["2001:db8:f:1:99::/80"],
            "InvalidParameterValue",
        ),
        (
            "one address it holds beside one it does not",
            &subject,
            vec![held[0], "2001:db8:f:1::998"],
            vec![],
            "InvalidParameterValue",
        ),
        (
            "a prefix it holds beside one it does not",
            &subject,
            vec![],
            vec![held_prefix, "2001:db8:f:1:98::/80"],
            "InvalidParameterValue",
        ),
    ];

    for (row, network_interface_id, addresses, prefixes, expected_code) in rows {
        let (status, body) = unassign(router, network_interface_id, &addresses, &prefixes).await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, expected_code,
            "case {row:?}: expected error code {expected_code:?}, got {code:?} in {body}"
        );
    }

    // Nothing came off: a refused unassignment is refused WHOLE, including the batches that
    // named one value the interface does hold.
    let described = described_addresses(router, case, &subject).await;
    assert_eq!(
        described, held,
        "a refused unassignment takes nothing off, expected {held:?}, got {described:?}"
    );
    let described = described_prefixes(router, case, &subject).await;
    assert_eq!(
        described,
        vec![held_prefix.to_string()],
        "a refused unassignment takes no prefix off, got {described:?}"
    );
    let described = described_addresses(router, case, &other).await;
    assert_eq!(
        described,
        vec![other_address.to_string()],
        "a refused unassignment leaves another interface's address where it was, got \
         {described:?}"
    );
}

/// The PRIMARY IPv6 address is not one an unassignment takes off: "the first IPv6 GUA will be
/// made the primary IPv6 address until the instance is terminated or the network interface is
/// detached" (`ModifyNetworkInterfaceAttributeRequest$EnablePrimaryIpv6`), so the request is
/// refused and the address stays — while a SECONDARY address of the same interface comes off
/// exactly as it does anywhere else.
#[tokio::test]
async fn the_primary_ipv6_address_is_not_unassignable() {
    let case = "primary";
    let (router, subnet_id) = fixtures(case).await;
    let router = &router;

    let body = ok(
        case,
        router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", &subnet_id),
            param("Ipv6Addresses.1.Ipv6Address", "2001:db8:f:1::400"),
            param("EnablePrimaryIpv6", "true"),
        ],
    )
    .await;
    let interface = member(case, &body, "networkInterfaceId");
    assign(case, router, &interface, &["2001:db8:f:1::401"], &[]).await;

    let (status, body) = unassign(router, &interface, &["2001:db8:f:1::400"], &[]).await;
    assert_eq!(
        status, 400,
        "the primary IPv6 address cannot be unassigned, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValue",
        "the primary IPv6 address is refused as a value the member cannot take, got {body}"
    );

    // The secondary address of the same interface still comes off.
    let (status, body) = unassign(router, &interface, &["2001:db8:f:1::401"], &[]).await;
    assert_eq!(
        status, 200,
        "a secondary IPv6 address comes off as always, got {status} with body {body}"
    );
    let described = described_addresses(router, case, &interface).await;
    assert_eq!(
        described,
        vec!["2001:db8:f:1::400".to_string()],
        "the interface keeps its primary IPv6 address alone, got {described:?}"
    );
}

/// The sentences the refusals carry, which a caller reads to tell the two id classes apart and
/// to find which value of a batch was rejected.
///
/// The rows are the three sentences this operation words: the malformed id, the well-formed id
/// no interface has, and a value that is not an IPv6 address. Each names the value the REQUEST
/// sent and nothing of the store beside it.
#[tokio::test]
async fn the_refusal_sentences_name_the_value_the_request_sent() {
    let case = "sentences";
    let (router, subnet_id) = fixtures(case).await;
    let router = &router;
    let interface = create_interface(case, router, &subnet_id).await;

    // (case, the interface named, the addresses named, the sentence it earns)
    let rows: Vec<(&str, &str, Vec<&str>, String)> = vec![
        (
            "a malformed id",
            "not-an-id",
            vec!["2001:db8:f:1::500"],
            "The interface ID 'not-an-id' is malformed".to_string(),
        ),
        (
            "a well-formed id no interface has",
            "eni-00000000000000000",
            vec!["2001:db8:f:1::500"],
            "The interface ID 'eni-00000000000000000' does not exist".to_string(),
        ),
        (
            "a value that is no IPv6 address",
            &interface,
            vec!["10.150.1.5"],
            format!(
                "Value (10.150.1.5) for parameter {parameter} is invalid. This is not a valid \
                 IPv6 address.",
                parameter = ec2::state::IPV6_ADDRESSES_PARAMETER,
            ),
        ),
        (
            "an address the interface does not hold",
            &interface,
            vec!["2001:db8:f:1::501"],
            format!("Some of the specified addresses are not assigned to interface {interface}"),
        ),
    ];

    for (row, network_interface_id, addresses, expected_message) in rows {
        let (_, body) = unassign(router, network_interface_id, &addresses, &[]).await;
        let message = error_message(&body);
        assert_eq!(
            message, expected_message,
            "case {row:?}: expected the message {expected_message:?}, got {message:?}"
        );
    }
}
