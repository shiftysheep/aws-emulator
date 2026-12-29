// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH port range a security group rule carries, and how a range that
//! is not one is refused, driven over `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! Three rules are under test, all of them facts of the PROTOCOL a rule is on
//! (`IpPermission$IpProtocol`, `$FromPort`, `$ToPort`):
//!
//! 1. A port range is ONE range, so a rule that has one names both of its ends or neither:
//!    "for `tcp`, `udp`, and `icmp`, you must specify a port range. For `icmpv6`, the port
//!    range is optional" — optional being the pair. Half a range, and none at all where the
//!    protocol requires one, are refused `InvalidParameterValue`, `Invalid value for
//!    portRange. Must specify both from and to ports with <protocol>.`, which names the two
//!    port protocols together and each ICMP protocol on its own.
//! 2. A protocol whose rules carry NO range — `-1` or any other protocol number — is on every
//!    port "regardless of any port range you specify" (the same member), so whatever range the
//!    request named is no part of the rule and nothing about it is judged: the rule is stored
//!    on every port and its aggregate permission carries neither port member.
//! 3. For `icmpv6` the pair is an ICMP type and code, and whether a rule may name one follows
//!    the ADDRESS FAMILY of the range it names: "if you specify protocol 58 (ICMPv6) and
//!    specify an IPv4 CIDR block, traffic for all ICMP types and codes allowed … if you
//!    specify protocol 58 (ICMPv6) and specify an IPv6 CIDR block, you must specify an ICMP
//!    type and code" (`CreateNetworkAclEntryRequest$Protocol`, the rule this service states
//!    for protocol 58). A type and code over an IPv6 range is the rule's own and reads back;
//!    over an IPv4 range only the pair that stands for all of them is taken. And "if the start
//!    port is -1 (all ICMP types), then the end port must be -1 (all ICMP codes)"
//!    (`IpPermission$ToPort`) holds for both ICMP protocols, each refused naming itself.
//!
//! The rows differ along what those generalise over: the protocol (both port protocols, both
//! ICMP protocols, every protocol at once and a protocol number), which end of the range the
//! request named, the values it gave them, and the address family of the range the rule grants.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, emulator, error_code, error_message};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The operation under test, and the read that proves what it stored.
const AUTHORIZE: &str = "AuthorizeSecurityGroupIngress";

/// One call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// A security group of the account's default VPC, by its minted id.
async fn create_group(case: &str, router: &MultiServiceRouter, group_name: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateSecurityGroup",
        &[
            param("GroupName", group_name),
            param("GroupDescription", "the group whose rules carry ranges"),
        ],
    )
    .await;
    element(&body, "groupId").unwrap_or_else(|| panic!("case {case:?}: no <groupId> in {body}"))
}

/// What a rule's one source names: the two ADDRESS RANGE forms, which are the two address
/// families rule 3 is about.
#[derive(Debug, Clone, Copy)]
enum Peer {
    Ipv4,
    Ipv6,
}

impl Peer {
    /// The form fields naming a source of this family, distinct per `host` so two rows never
    /// collide as duplicates of one another.
    fn params(self, base: &str, host: usize) -> Vec<Param> {
        match self {
            Self::Ipv4 => vec![param(
                &format!("{base}.IpRanges.1.CidrIp"),
                &format!("10.{host}.0.0/16"),
            )],
            Self::Ipv6 => vec![param(
                &format!("{base}.Ipv6Ranges.1.CidrIpv6"),
                &format!("2001:db8:{host:x}::/48"),
            )],
        }
    }
}

/// The form fields of one permission: the protocol, each end of the range the request names,
/// and the source.
fn permission_params(
    protocol: &str,
    from_port: Option<i32>,
    to_port: Option<i32>,
    peer: Peer,
    host: usize,
) -> Vec<Param> {
    let base = "IpPermissions.1".to_string();
    let mut params = vec![param(&format!("{base}.IpProtocol"), protocol)];
    if let Some(from_port) = from_port {
        params.push(param(&format!("{base}.FromPort"), &from_port.to_string()));
    }
    if let Some(to_port) = to_port {
        params.push(param(&format!("{base}.ToPort"), &to_port.to_string()));
    }
    params.extend(peer.params(&base, host));
    params
}

/// `(ipProtocol, fromPort, toPort)` of every rule `DescribeSecurityGroupRules` reports for
/// `group_id` on the inbound side.
async fn described_rules(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
) -> Vec<(String, Option<String>, Option<String>)> {
    let body = ok(
        case,
        router,
        "DescribeSecurityGroupRules",
        &[
            param("Filter.1.Name", "group-id"),
            param("Filter.1.Value.1", group_id),
        ],
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child(*node, "securityGroupRuleId").is_some())
        .filter(|node| child_text(*node, "isEgress").as_deref() == Some("false"))
        .map(|node| {
            (
                child_text(node, "ipProtocol").unwrap_or_default(),
                child_text(node, "fromPort"),
                child_text(node, "toPort"),
            )
        })
        .collect()
}

/// `(ipProtocol, fromPort, toPort)` of every inbound permission `DescribeSecurityGroups`
/// reports for `group_id`.
async fn described_permissions(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
) -> Vec<(String, Option<String>, Option<String>)> {
    let body = ok(
        case,
        router,
        "DescribeSecurityGroups",
        &[param("GroupId.1", group_id)],
    )
    .await;
    let parsed = document(case, &body);
    let group = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && child(*node, "groupDescription").is_some()
                && child_text(*node, "groupId").as_deref() == Some(group_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no group {group_id} in {body}"));
    set_items(group, "ipPermissions")
        .into_iter()
        .map(|item| {
            (
                child_text(item, "ipProtocol").unwrap_or_default(),
                child_text(item, "fromPort"),
                child_text(item, "toPort"),
            )
        })
        .collect()
}

/// Assert a refusal's status, code and whole message.
fn assert_refusal(case: &str, status: u16, body: &str, code: &str, message: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    let actual_code = error_code(body);
    assert_eq!(
        actual_code, code,
        "case {case:?}: expected the code {code:?}, got {actual_code:?} in {body}"
    );
    let actual_message = error_message(body);
    assert_eq!(
        actual_message, message,
        "case {case:?}: expected the message {message:?}, got {actual_message:?}"
    );
}

/// The sentence EC2 answers a rule that named one end of the range its protocol takes.
fn needs_both_ends(protocol_label: &str) -> String {
    format!(
        "Invalid value for portRange. Must specify both from and to ports with \
         {protocol_label}."
    )
}

/// One row of the both-ends table: the protocol as the request spells it, the two ends it
/// names, the family of its source, and the protocol as the refusal names it — `None` where
/// such a rule is served.
#[derive(Debug, Clone)]
struct BothEndsRow {
    case: &'static str,
    protocol: &'static str,
    from_port: Option<i32>,
    to_port: Option<i32>,
    peer: Peer,
    refused_as: Option<&'static str>,
}

/// RULE 1: a rule whose protocol HAS a port range names both of its ends or neither, and half
/// a range (or none at all, where the protocol requires one) is refused in EC2's one sentence
/// for that class, which names the protocol the range belongs to.
#[tokio::test]
async fn a_port_range_is_named_at_both_ends_or_not_at_all() {
    let (router, _engine) = emulator();

    let rows: Vec<BothEndsRow> = vec![
        BothEndsRow {
            case: "tcp with no port range at all",
            protocol: "tcp",
            from_port: None,
            to_port: None,
            peer: Peer::Ipv4,
            refused_as: Some("TCP/UDP"),
        },
        BothEndsRow {
            case: "tcp with only a from port",
            protocol: "tcp",
            from_port: Some(443),
            to_port: None,
            peer: Peer::Ipv4,
            refused_as: Some("TCP/UDP"),
        },
        BothEndsRow {
            case: "udp with only a to port",
            protocol: "udp",
            from_port: None,
            to_port: Some(53),
            peer: Peer::Ipv4,
            refused_as: Some("TCP/UDP"),
        },
        BothEndsRow {
            case: "icmp with no type and code at all",
            protocol: "icmp",
            from_port: None,
            to_port: None,
            peer: Peer::Ipv4,
            refused_as: Some("ICMP"),
        },
        BothEndsRow {
            case: "icmp with a type and no code",
            protocol: "icmp",
            from_port: Some(8),
            to_port: None,
            peer: Peer::Ipv4,
            refused_as: Some("ICMP"),
        },
        BothEndsRow {
            case: "icmpv6 with a type and no code",
            protocol: "icmpv6",
            from_port: Some(128),
            to_port: None,
            peer: Peer::Ipv6,
            refused_as: Some("ICMPv6"),
        },
        BothEndsRow {
            case: "icmpv6 with a code and no type",
            protocol: "ICMPv6",
            from_port: None,
            to_port: Some(0),
            peer: Peer::Ipv6,
            refused_as: Some("ICMPv6"),
        },
        BothEndsRow {
            case: "icmpv6 named by its number, with a type and no code",
            protocol: "58",
            from_port: Some(128),
            to_port: None,
            peer: Peer::Ipv6,
            refused_as: Some("ICMPv6"),
        },
        BothEndsRow {
            case: "icmpv6 with no range at all, which that protocol may omit",
            protocol: "icmpv6",
            from_port: None,
            to_port: None,
            peer: Peer::Ipv6,
            refused_as: None,
        },
        BothEndsRow {
            case: "tcp with both ends",
            protocol: "tcp",
            from_port: Some(80),
            to_port: Some(80),
            peer: Peer::Ipv4,
            refused_as: None,
        },
        BothEndsRow {
            case: "icmp with a type and a code",
            protocol: "icmp",
            from_port: Some(8),
            to_port: Some(0),
            peer: Peer::Ipv4,
            refused_as: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let &BothEndsRow {
            case,
            protocol,
            from_port,
            to_port,
            peer,
            refused_as,
        } = row;
        let group_id = create_group(case, &router, &format!("both-ends-{index}")).await;
        let mut params = vec![param("GroupId", &group_id)];
        params.extend(permission_params(
            protocol, from_port, to_port, peer, index + 1,
        ));
        let (status, body) = call(&router, AUTHORIZE, &params).await;

        match refused_as {
            Some(label) => {
                assert_refusal(
                    case,
                    status,
                    &body,
                    ec2::state::INVALID_PARAMETER_VALUE,
                    &needs_both_ends(label),
                );
                let stored = described_rules(case, &router, &group_id).await;
                assert!(
                    stored.is_empty(),
                    "case {case:?}: expected the refusal to store no rule, got {stored:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the rule to be served, got {status} with body \
                     {body}"
                );
                let stored = described_rules(case, &router, &group_id).await;
                assert_eq!(
                    stored.len(),
                    1,
                    "case {case:?}: expected exactly one stored rule, got {stored:?}"
                );
            }
        }
    }
}

/// One row of the port-less table: the protocol, and the range the request names it with.
#[derive(Debug, Clone)]
struct PortlessRow {
    case: &'static str,
    protocol: &'static str,
    from_port: Option<i32>,
    to_port: Option<i32>,
}

/// RULE 2: a protocol whose rules carry no port range takes whatever range the request names
/// and keeps none of it — half a range, a range that ends before it starts, and values outside
/// the port space are all served, and each is stored on every port, which the aggregate
/// permission reports by carrying neither port member.
#[tokio::test]
async fn a_protocol_with_no_port_range_keeps_none_of_the_range_it_is_given() {
    let (router, _engine) = emulator();

    let rows: Vec<PortlessRow> = vec![
        PortlessRow {
            case: "every protocol, with a port range of its own",
            protocol: "-1",
            from_port: Some(80),
            to_port: Some(443),
        },
        PortlessRow {
            case: "every protocol, with only a from port",
            protocol: "-1",
            from_port: Some(80),
            to_port: None,
        },
        PortlessRow {
            case: "a protocol number, with only a to port",
            protocol: "50",
            from_port: None,
            to_port: Some(443),
        },
        PortlessRow {
            case: "a protocol number, with a range that ends before it starts",
            protocol: "50",
            from_port: Some(443),
            to_port: Some(80),
        },
        PortlessRow {
            case: "a protocol number, with a value past the highest port there is",
            protocol: "47",
            from_port: Some(0),
            to_port: Some(65_536),
        },
        PortlessRow {
            case: "a protocol number, with no range at all",
            protocol: "47",
            from_port: None,
            to_port: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let &PortlessRow {
            case,
            protocol,
            from_port,
            to_port,
        } = row;
        let group_id = create_group(case, &router, &format!("port-less-{index}")).await;
        let mut params = vec![param("GroupId", &group_id)];
        params.extend(permission_params(
            protocol,
            from_port,
            to_port,
            Peer::Ipv4,
            index + 20,
        ));
        let (status, body) = call(&router, AUTHORIZE, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the rule to be served, got {status} with body {body}"
        );

        // The stored rule is on every port, whatever range the request named.
        let stored = described_rules(case, &router, &group_id).await;
        assert_eq!(
            stored,
            vec![(
                protocol.to_string(),
                Some("-1".to_string()),
                Some("-1".to_string())
            )],
            "case {case:?}: expected the stored rule to be on every port, got {stored:?}"
        );
        let permissions = described_permissions(case, &router, &group_id).await;
        assert_eq!(
            permissions,
            vec![(protocol.to_string(), None, None)],
            "case {case:?}: expected the permission to carry no port member, got \
             {permissions:?}"
        );
    }
}

/// One row of the ICMPv6 table: the type and code the request names, the family of the range
/// it names them for, and whether such a rule is served.
#[derive(Debug, Clone)]
struct Icmpv6Row {
    case: &'static str,
    from_port: Option<i32>,
    to_port: Option<i32>,
    peer: Peer,
    served: bool,
}

/// RULE 3: an ICMPv6 rule's type and code belong to the IPv6 range it names — kept as given
/// and read back — while over an IPv4 range only the pair that stands for every type and code
/// is taken, any other pair being refused in EC2's own sentence for protocol 58.
#[tokio::test]
async fn icmpv6_type_and_code_follow_the_address_family_of_the_range() {
    let (router, _engine) = emulator();

    // The sentence EC2 answers, which names the protocol by its own number.
    let refusal = "When protocol is 58 and remote-ip-range is specified, port range must \
                   either not be specified or must be specified as from=-1 and to=-1.";

    let rows: Vec<Icmpv6Row> = vec![
        Icmpv6Row {
            case: "an echo-request type over an IPv6 range",
            from_port: Some(128),
            to_port: Some(0),
            peer: Peer::Ipv6,
            served: true,
        },
        Icmpv6Row {
            case: "the highest type there is over an IPv6 range",
            from_port: Some(255),
            to_port: Some(0),
            peer: Peer::Ipv6,
            served: true,
        },
        Icmpv6Row {
            case: "every type and code over an IPv6 range",
            from_port: Some(-1),
            to_port: Some(-1),
            peer: Peer::Ipv6,
            served: true,
        },
        Icmpv6Row {
            case: "no type and code at all over an IPv6 range",
            from_port: None,
            to_port: None,
            peer: Peer::Ipv6,
            served: true,
        },
        Icmpv6Row {
            case: "a type and code of zero over an IPv4 range",
            from_port: Some(0),
            to_port: Some(0),
            peer: Peer::Ipv4,
            served: false,
        },
        Icmpv6Row {
            case: "an echo-request type over an IPv4 range",
            from_port: Some(128),
            to_port: Some(0),
            peer: Peer::Ipv4,
            served: false,
        },
        Icmpv6Row {
            case: "every type and code over an IPv4 range",
            from_port: Some(-1),
            to_port: Some(-1),
            peer: Peer::Ipv4,
            served: true,
        },
        Icmpv6Row {
            case: "no type and code at all over an IPv4 range",
            from_port: None,
            to_port: None,
            peer: Peer::Ipv4,
            served: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let &Icmpv6Row {
            case,
            from_port,
            to_port,
            peer,
            served,
        } = row;
        let group_id = create_group(case, &router, &format!("icmpv6-family-{index}")).await;
        let mut params = vec![param("GroupId", &group_id)];
        params.extend(permission_params(
            "icmpv6",
            from_port,
            to_port,
            peer,
            index + 40,
        ));
        let (status, body) = call(&router, AUTHORIZE, &params).await;

        if !served {
            assert_refusal(
                case,
                status,
                &body,
                ec2::state::INVALID_PARAMETER_VALUE,
                refusal,
            );
            let stored = described_rules(case, &router, &group_id).await;
            assert!(
                stored.is_empty(),
                "case {case:?}: expected the refusal to store no rule, got {stored:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the rule to be served, got {status} with body {body}"
        );
        // The echo and the read-back agree, and both report the type and code as given.
        let echoed = (
            element(&body, "ipProtocol"),
            element(&body, "fromPort"),
            element(&body, "toPort"),
        );
        let expected = (
            Some("icmpv6".to_string()),
            from_port.map(|port| port.to_string()),
            to_port.map(|port| port.to_string()),
        );
        assert_eq!(
            echoed, expected,
            "case {case:?}: expected the echo {expected:?}, got {echoed:?} in {body}"
        );
        let stored = described_rules(case, &router, &group_id).await;
        assert_eq!(
            stored,
            vec![(
                "icmpv6".to_string(),
                from_port.map(|port| port.to_string()),
                to_port.map(|port| port.to_string())
            )],
            "case {case:?}: expected the rule to keep the type and code as given, got \
             {stored:?}"
        );
    }
}

/// One row of the wildcard table: the protocol, the pair it names, and the protocol as the
/// refusal names it — `None` where such a rule is served.
type WildcardRow = (
    &'static str,
    &'static str,
    (i32, i32),
    Peer,
    Option<&'static str>,
);

/// RULE 3, second half: the pair that names every type names every code too — for each ICMP
/// protocol, refused in a sentence naming that protocol.
#[tokio::test]
async fn a_wildcard_icmp_type_needs_a_wildcard_code() {
    let (router, _engine) = emulator();

    let rows: Vec<WildcardRow> = vec![
        (
            "icmp with every type and one code",
            "icmp",
            (-1, 0),
            Peer::Ipv4,
            Some("ICMP"),
        ),
        (
            "icmp with every type and the highest code",
            "icmp",
            (-1, 255),
            Peer::Ipv4,
            Some("ICMP"),
        ),
        (
            "icmpv6 with every type and one code",
            "icmpv6",
            (-1, 5),
            Peer::Ipv6,
            Some("ICMPv6"),
        ),
        (
            "icmpv6 named by its number, with every type and one code",
            "58",
            (-1, 5),
            Peer::Ipv6,
            Some("ICMPv6"),
        ),
        (
            "icmp with every type and every code",
            "icmp",
            (-1, -1),
            Peer::Ipv4,
            None,
        ),
        (
            "icmp with one type and every code",
            "icmp",
            (8, -1),
            Peer::Ipv4,
            None,
        ),
    ];

    for (index, (case, protocol, (from_port, to_port), peer, refused_as)) in
        rows.into_iter().enumerate()
    {
        let group_id = create_group(case, &router, &format!("wildcard-{index}")).await;
        let mut params = vec![param("GroupId", &group_id)];
        params.extend(permission_params(
            protocol,
            Some(from_port),
            Some(to_port),
            peer,
            index + 60,
        ));
        let (status, body) = call(&router, AUTHORIZE, &params).await;

        match refused_as {
            Some(label) => assert_refusal(
                case,
                status,
                &body,
                ec2::state::INVALID_PARAMETER_VALUE,
                &format!("Wildcard {label} type MUST have wildcard {label} code"),
            ),
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the rule to be served, got {status} with body {body}"
            ),
        }
    }
}
