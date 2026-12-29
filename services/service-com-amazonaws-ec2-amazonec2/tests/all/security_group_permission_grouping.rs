// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for HOW a security group reports the rules it holds, driven over
//! `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: the rules are the resources and `SecurityGroup$IpPermissions` is a
//! VIEW of them in which "rules that have the same protocol and port range are grouped
//! together", so the group reports ONE permission per protocol and port range, carrying every
//! grant of that combination — its IPv4 ranges and its IPv6 ranges alike, whichever call
//! added them — and a grant the group already holds is refused
//! (`InvalidPermission.Duplicate`) rather than reported a second time.
//!
//! The rows differ along what that generalises over: how many calls the grants arrive in, the
//! address family of each grant, the protocol (a port protocol, the other port protocol and an
//! ICMP one), and whether a later call repeats a grant the group already holds.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, emulator, error_code};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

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

/// One permission as the group reports it: its protocol, its port range, and the address
/// ranges of each family it grants, in report order.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    protocol: String,
    from_port: Option<String>,
    to_port: Option<String>,
    ipv4: Vec<String>,
    ipv6: Vec<String>,
}

/// Every inbound permission `DescribeSecurityGroups` reports for `group_id`.
async fn reported_permissions(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
) -> Vec<Reported> {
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
        .map(|item| Reported {
            protocol: child_text(item, "ipProtocol").unwrap_or_default(),
            from_port: child_text(item, "fromPort"),
            to_port: child_text(item, "toPort"),
            ipv4: set_items(item, "ipRanges")
                .into_iter()
                .filter_map(|range| child_text(range, "cidrIp"))
                .collect(),
            ipv6: set_items(item, "ipv6Ranges")
                .into_iter()
                .filter_map(|range| child_text(range, "cidrIpv6"))
                .collect(),
        })
        .collect()
}

/// The form fields of one permission granting the IPv4 and IPv6 ranges named.
fn permission_params(
    protocol: &str,
    ports: Option<(i32, i32)>,
    ipv4: &[&str],
    ipv6: &[&str],
) -> Vec<Param> {
    let base = "IpPermissions.1";
    let mut params = vec![param(&format!("{base}.IpProtocol"), protocol)];
    if let Some((from_port, to_port)) = ports {
        params.push(param(&format!("{base}.FromPort"), &from_port.to_string()));
        params.push(param(&format!("{base}.ToPort"), &to_port.to_string()));
    }
    for (index, cidr) in ipv4.iter().enumerate() {
        params.push(param(
            &format!("{base}.IpRanges.{}.CidrIp", index + 1),
            cidr,
        ));
    }
    for (index, cidr) in ipv6.iter().enumerate() {
        params.push(param(
            &format!("{base}.Ipv6Ranges.{}.CidrIpv6", index + 1),
            cidr,
        ));
    }
    params
}

/// RULE: one permission per protocol and port range, carrying every grant of it whichever
/// call added it and whichever address family it names — and a grant the group already holds
/// is the duplicate refusal, which adds nothing to that view.
#[tokio::test]
async fn one_permission_holds_every_grant_of_its_protocol_and_port_range() {
    let (router, _engine) = emulator();
    let case = "the group whose grants arrive in several calls";
    let created = ok(
        case,
        &router,
        "CreateSecurityGroup",
        &[
            param("GroupName", "grouped-permissions"),
            param("GroupDescription", "the group whose view is read"),
        ],
    )
    .await;
    let group_id =
        element(&created, "groupId").unwrap_or_else(|| panic!("case {case:?}: no <groupId>"));

    // Three calls, each granting a different combination: two IPv4 ranges of tcp/80, then the
    // IPv6 range of the SAME protocol and port range, then another protocol's, then an ICMP
    // one whose range is a type and code.
    for (name, params) in [
        (
            "two IPv4 ranges of tcp/80",
            permission_params("tcp", Some((80, 80)), &["10.0.0.0/8", "192.0.2.0/24"], &[]),
        ),
        (
            "an IPv6 range of tcp/80",
            permission_params("tcp", Some((80, 80)), &[], &["2001:db8::/32"]),
        ),
        (
            "an IPv4 range of udp/80",
            permission_params("udp", Some((80, 80)), &["10.1.0.0/16"], &[]),
        ),
        (
            "an IPv6 range of icmpv6 128/0",
            permission_params("icmpv6", Some((128, 0)), &[], &["2001:db8:1::/48"]),
        ),
    ] {
        let mut request = vec![param("GroupId", &group_id)];
        request.extend(params);
        ok(name, &router, "AuthorizeSecurityGroupIngress", &request).await;
    }

    // What the group reports: ONE permission per protocol and port range, each carrying every
    // grant of it, whichever call added it.
    let expected = vec![
        Reported {
            protocol: "tcp".to_string(),
            from_port: Some("80".to_string()),
            to_port: Some("80".to_string()),
            ipv4: vec!["10.0.0.0/8".to_string(), "192.0.2.0/24".to_string()],
            ipv6: vec!["2001:db8::/32".to_string()],
        },
        Reported {
            protocol: "udp".to_string(),
            from_port: Some("80".to_string()),
            to_port: Some("80".to_string()),
            ipv4: vec!["10.1.0.0/16".to_string()],
            ipv6: Vec::new(),
        },
        Reported {
            protocol: "icmpv6".to_string(),
            from_port: Some("128".to_string()),
            to_port: Some("0".to_string()),
            ipv4: Vec::new(),
            ipv6: vec!["2001:db8:1::/48".to_string()],
        },
    ];
    let reported = reported_permissions(case, &router, &group_id).await;
    assert_eq!(
        reported, expected,
        "case {case:?}: expected one permission per protocol and port range, got {reported:?}"
    );

    // A call that repeats a grant the group already holds — beside a range it does not — is
    // the duplicate refusal, and the view is exactly what it was.
    let mut again = vec![param("GroupId", &group_id)];
    again.extend(permission_params(
        "tcp",
        Some((80, 80)),
        &["10.0.0.0/8"],
        &["2001:db8:2::/48"],
    ));
    let (status, body) = call(&router, "AuthorizeSecurityGroupIngress", &again).await;
    assert_eq!(
        status, 400,
        "case \"a grant the group already holds\": expected HTTP 400, got {status} with body \
         {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code,
        ec2::state::INVALID_PERMISSION_DUPLICATE,
        "case \"a grant the group already holds\": expected InvalidPermission.Duplicate, got \
         {code:?} in {body}"
    );
    let after = reported_permissions("after the duplicate refusal", &router, &group_id).await;
    assert_eq!(
        after, expected,
        "case \"a grant the group already holds\": the refusal must leave the view unchanged, \
         got {after:?}"
    );
}
