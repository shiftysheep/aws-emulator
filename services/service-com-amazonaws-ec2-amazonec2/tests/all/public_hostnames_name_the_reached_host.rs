// SPDX-License-Identifier: CC0-1.0

//! WHICH HOST the public DNS hostnames of an instance and of its network interface name —
//! driven over the wire this service speaks (`ec2Query`: an
//! `application/x-www-form-urlencoded` POST answered with XML, README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! ONE RULE is under test: every public hostname this service reports for a public IPv4 address
//! a resource HOLDS — an instance's own `dnsName` (`Instance$PublicDnsName`), the
//! `publicDnsName` of the interface carrying that address and of the association reporting it,
//! and the public-hostname options naming it — is the HOST THIS EMULATOR IS REACHED AT, and the
//! EMPTY name for a resource that holds no named public address at all. A name a client
//! RESOLVES and then DIALS has to lead back to this process: a name in a zone Amazon Web
//! Services serves resolves nowhere near it, and a name composed under this emulator's own
//! address is resolved by nothing on the machine a client runs on — so the host itself is what
//! is announced, and the address the name belongs to is reported beside it as `ipAddress` /
//! `publicIp`.
//!
//! Which resource holds a NAMED address is the other half of the rule, and the rows differ
//! along it: an address Amazon assigned an instance in a VPC that hands out public hostnames,
//! the same address in a VPC that hands out none, that VPC once the caller turns the attribute
//! on, an Elastic IP of the account's own (named by that attribute exactly as any other public
//! address it holds is), the SECOND
//! Elastic IP a caller swaps in, and an instance holding no public address. Every row is read
//! back through `DescribeInstances`, which is where a client that did not make the write looks.
//!
//! Nothing here waits a fixed span of the clock: the move to `running` is a stored due instant,
//! so each row LOOKS AGAIN until the instance has moved or a deadline far past the service's own
//! transition span has passed, and no assertion is made about elapsed time.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{announced_zone, call, element};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The image every launch names: which image an instance was launched from has no bearing on
/// the host its public hostname names.
const AMI: &str = "ami-0123456789abcdef0";

/// The network this suite creates — a VPC a CALLER creates hands out no public hostnames until
/// it is asked to ("only available if you've enabled DNS hostnames for your VPC",
/// `Instance$PublicDnsName`), which is what the rows below turn on — and its two subnets, both
/// in one Availability Zone.
const VPC_CIDR: &str = "10.81.0.0/16";
/// The subnet whose launches are given a public IPv4 address of Amazon's own pool.
const MAPPING_CIDR: &str = "10.81.1.0/24";
/// The subnet whose launches are given none, so the instance in it holds a public address only
/// once a caller associates an Elastic IP with it.
const PLAIN_CIDR: &str = "10.81.2.0/24";

/// How long a poll keeps looking before it gives up: far past the span the service moves an
/// instance over ([`ec2::state::TRANSITION_DELAY`]), so the deadline is generous on any host.
fn poll_deadline() -> Instant {
    Instant::now() + ec2::state::TRANSITION_DELAY * 40
}

/// How long the poll waits between two looks — a fraction of the service's own span, so a move
/// is seen soon after it falls due.
fn poll_interval() -> Duration {
    ec2::state::TRANSITION_DELAY / 20
}

/// One call that must succeed, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Every public hostname one instance's report carries, read off the INSTANCE's own projection:
/// its `dnsName`, the hostname and options of its primary interface, the association on that
/// interface and the association on the private address the public one is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hostnames {
    /// `instanceState/name`, so a row can tell a launch still running from a finished one.
    state: String,
    /// `ipAddress` — `None` when the instance holds no public address at all.
    public_ip: Option<String>,
    /// `dnsName`, reported either way.
    dns_name: Option<String>,
    /// `networkInterfaceSet.item.publicDnsName`: the hostname of the address AWS ASSIGNED the
    /// interface.
    interface_dns_name: Option<String>,
    /// `networkInterfaceSet.item.publicIpDnsNameOptions.publicIpv4DnsName`: the options naming
    /// that hostname, absent for an interface holding none.
    interface_options_dns_name: Option<String>,
    /// `networkInterfaceSet.item.association.publicDnsName`.
    association_dns_name: Option<String>,
    /// `networkInterfaceSet.item.association.publicIp`.
    association_public_ip: Option<String>,
    /// `networkInterfaceSet.item.privateIpAddressesSet.item.association.publicDnsName`, for the
    /// private address the public one is bound to.
    bound_address_dns_name: Option<String>,
}

/// What `DescribeInstances` reports about one instance's public hostnames, for a call that
/// states no `Host` of its own — whose absolute-form target names one of Amazon Web Services'
/// own endpoints, which is no endpoint of this emulator's.
async fn described(case: &str, router: &MultiServiceRouter, instance_id: &str) -> Hostnames {
    described_reached_at(case, router, instance_id, None).await
}

/// What `DescribeInstances` reports about one instance's public hostnames when the call ARRIVED
/// at `authority` — the `Host` a client addressed this emulator by.
async fn described_reached_at(
    case: &str,
    router: &MultiServiceRouter,
    instance_id: &str,
    authority: Option<&str>,
) -> Hostnames {
    let headers: Vec<(&str, &str)> = authority
        .map(|host| vec![("host", host)])
        .unwrap_or_default();
    let request = format!(
        "Action=DescribeInstances&Version={version}&InstanceId.1={id}",
        version = super::ec2_query::API_VERSION,
        id = super::ec2_query::form_encode(instance_id),
    );
    let (status, _content_type, body) =
        super::ec2_query::call_raw(router, REGION, &headers, &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeInstances, got {status} with body {body}"
    );
    let parsed = document(case, &body);
    let instance = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "instanceId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: {instance_id} must be reported: {body}"));
    let primary = set_items(instance, "networkInterfaceSet")
        .into_iter()
        .find(|item| {
            child(*item, "attachment")
                .and_then(|attachment| child_text(attachment, "deviceIndex"))
                .as_deref()
                == Some("0")
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: {instance_id} must report a primary interface: {body}")
        });
    let association = child(primary, "association");
    let bound = set_items(primary, "privateIpAddressesSet")
        .into_iter()
        .find_map(|item| child(item, "association"));
    Hostnames {
        state: child(instance, "instanceState")
            .and_then(|state| child_text(state, "name"))
            .unwrap_or_default(),
        public_ip: child_text(instance, "ipAddress"),
        dns_name: child_text(instance, "dnsName"),
        interface_dns_name: child_text(primary, "publicDnsName"),
        interface_options_dns_name: child(primary, "publicIpDnsNameOptions")
            .and_then(|options| child_text(options, "publicIpv4DnsName")),
        association_dns_name: association.and_then(|found| child_text(found, "publicDnsName")),
        association_public_ip: association.and_then(|found| child_text(found, "publicIp")),
        bound_address_dns_name: bound.and_then(|found| child_text(found, "publicDnsName")),
    }
}

/// Look again until `instance_id` reports `running` — the state from which a launch has
/// assigned the instance its public hostname — or a generous deadline passes.
async fn until_running(case: &str, router: &MultiServiceRouter, instance_id: &str) -> Hostnames {
    let deadline = poll_deadline();
    loop {
        let reported = described(case, router, instance_id).await;
        if reported.state == "running" {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} must reach \"running\", got {reported:?}"
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

/// Launch one instance in `subnet_id` and answer its id.
async fn launched(case: &str, router: &MultiServiceRouter, subnet_id: &str) -> String {
    let body = ok(
        case,
        router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", subnet_id),
        ],
    )
    .await;
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: a launch reports its instance: {body}"))
}

/// Allocate one Elastic IP address and answer its `(allocationId, publicIp)`.
async fn allocated(case: &str, router: &MultiServiceRouter) -> (String, String) {
    let body = ok(case, router, "AllocateAddress", &[]).await;
    let allocation_id = element(&body, "allocationId")
        .unwrap_or_else(|| panic!("case {case:?}: the allocation reports its id: {body}"));
    let public_ip = element(&body, "publicIp")
        .unwrap_or_else(|| panic!("case {case:?}: the allocation reports its address: {body}"));
    (allocation_id, public_ip)
}

/// What the rule says one row's instance announces: the host this emulator is reached at, or
/// the EMPTY name.
fn expected_name(named: bool) -> String {
    match named {
        true => announced_zone().to_string(),
        false => String::new(),
    }
}

/// Assert the public hostnames `reported` carries are the ones the rule gives a resource that
/// holds a named public address (`named`) or holds none.
///
/// `amazon_assigned` says the address is one AWS assigned the interface rather than an Elastic
/// IP of the account's own: "a public hostname" (`NetworkInterface$PublicDnsName`) and the
/// options naming it are the name of THAT address, so an interface holding only an Elastic IP
/// reports the empty name there, and the Elastic IP is reported on the association carrying it —
/// named, like every public address, by the VPC the interface is in.
fn assert_announced(case: &str, reported: &Hostnames, named: bool, amazon_assigned: bool) {
    let expected = expected_name(named);
    assert_eq!(
        reported.dns_name.as_deref().unwrap_or_default(),
        expected,
        "case {case:?}: the instance announces the host this emulator is reached at, got \
         {reported:?}"
    );
    if reported.association_dns_name.is_some() || named {
        assert_eq!(
            reported.association_dns_name.as_deref().unwrap_or_default(),
            expected,
            "case {case:?}: the association announces the same host as the instance, got \
             {reported:?}"
        );
    }
    if amazon_assigned {
        assert_eq!(
            reported.interface_dns_name.as_deref().unwrap_or_default(),
            expected,
            "case {case:?}: the interface announces the host its own address answers at, got \
             {reported:?}"
        );
        assert_eq!(
            reported.interface_options_dns_name,
            named.then(|| expected.clone()),
            "case {case:?}: the public-hostname options name the hostname the interface holds, \
             got {reported:?}"
        );
        assert_eq!(
            reported.bound_address_dns_name.as_deref().unwrap_or_default(),
            expected,
            "case {case:?}: the private address the public one is bound to reports the same \
             host, got {reported:?}"
        );
    } else {
        assert_eq!(
            reported.interface_dns_name.as_deref().unwrap_or_default(),
            "",
            "case {case:?}: an interface holding no address of Amazon's reports the EMPTY \
             hostname, got {reported:?}"
        );
        assert_eq!(
            reported.bound_address_dns_name, None,
            "case {case:?}: an Elastic IP carries no hostname against the private address it is \
             bound to, got {reported:?}"
        );
    }
}

/// RULE: every public hostname an instance reports names the host this emulator is REACHED at,
/// and an instance that holds no named public address reports the EMPTY name.
#[tokio::test]
async fn every_public_hostname_an_instance_reports_names_the_host_this_emulator_is_reached_at() {
    let (router, _engine) = super::ec2_query::emulator();
    let zone = ec2::state::availability_zones_in_region(REGION)
        .first()
        .map(|zone| zone.zone_name.clone())
        .expect("a Region reports Availability Zones");

    let vpc_id = {
        let body = ok("the VPC", &router, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
        element(&body, "vpcId").unwrap_or_default()
    };
    let subnet = async |case: &str, cidr_block: &str| -> String {
        let body = ok(
            case,
            &router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", cidr_block),
                param("AvailabilityZone", &zone),
            ],
        )
        .await;
        element(&body, "subnetId").unwrap_or_default()
    };
    let mapping = subnet("the subnet that maps a public address", MAPPING_CIDR).await;
    let plain = subnet("the subnet that maps none", PLAIN_CIDR).await;
    ok(
        "the subnet that maps a public address",
        &router,
        "ModifySubnetAttribute",
        &[
            param("SubnetId", &mapping),
            param("MapPublicIpOnLaunch.Value", "true"),
        ],
    )
    .await;
    // An Elastic IP is associated into the network through its internet gateway, so the VPC is
    // given one ("the Elastic IP address is for use in a VPC … the VPC has to have an internet
    // gateway attached", `AssociateAddress`).
    let internet_gateway_id = {
        let body = ok("the internet gateway", &router, "CreateInternetGateway", &[]).await;
        element(&body, "internetGatewayId").unwrap_or_default()
    };
    ok(
        "the internet gateway",
        &router,
        "AttachInternetGateway",
        &[
            param("InternetGatewayId", &internet_gateway_id),
            param("VpcId", &vpc_id),
        ],
    )
    .await;

    // Every instance is launched first, so the moves the clock owes them all run at once rather
    // than one row at a time: the default subnet's, the created VPC's mapped one, and the one
    // whose instance holds no public address until a caller associates an Elastic IP with it.
    let default_case = "an address Amazon assigned, in the account's DEFAULT VPC";
    let mapped_case = "an address Amazon assigned, in a VPC that hands out no public hostnames";
    let elastic_case = "an Elastic IP of the account's own, in that same VPC";
    let body = ok(
        default_case,
        &router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
        ],
    )
    .await;
    let in_default = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {default_case:?}: a launch reports its instance: {body}"));
    let mapped = launched(mapped_case, &router, &mapping).await;
    let elastic = launched(elastic_case, &router, &plain).await;

    // A default VPC hands out public hostnames (Amazon VPC User Guide, "DNS attributes in your
    // VPC"), so the address Amazon assigned this instance is named — by the host this emulator
    // is reached at.
    let reported = until_running(default_case, &router, &in_default).await;
    assert!(
        reported.public_ip.is_some() && reported.association_public_ip == reported.public_ip,
        "case {default_case:?}: the instance holds the address its association reports, got \
         {reported:?}"
    );
    assert_announced(default_case, &reported, true, true);

    // The same kind of address in a VPC that hands out none: the hostname is the EMPTY name,
    // while the address itself is reported as it stands.
    let reported = until_running(mapped_case, &router, &mapped).await;
    assert!(
        reported.public_ip.is_some(),
        "case {mapped_case:?}: the launch is given a public address, got {reported:?}"
    );
    assert_announced(mapped_case, &reported, false, true);

    // An instance holding no public address at all, before anything is associated with it.
    let bare_case = "an instance that holds no public address";
    let reported = until_running(bare_case, &router, &elastic).await;
    assert_eq!(
        reported.public_ip, None,
        "case {bare_case:?}: an instance given no address reports none, got {reported:?}"
    );
    assert_eq!(
        reported.dns_name.as_deref().unwrap_or_default(),
        "",
        "case {bare_case:?}: an instance holding no public address reports the EMPTY hostname, \
         got {reported:?}"
    );

    // An Elastic IP the ACCOUNT allocated, while this VPC still hands out no public hostnames —
    // "this name is only available if you've enabled DNS hostnames for your VPC"
    // (`Instance$PublicDnsName`) puts the same one condition on every public address a resource
    // holds — and then a SECOND one swapped in for it: the address reported follows the
    // association both times, and the hostname is the EMPTY one until the attribute is turned on
    // below.
    let mut swapped_in: Vec<String> = Vec::new();
    for (case, previous) in [
        (elastic_case, None),
        (
            "the SECOND Elastic IP a caller swaps in for the first",
            Some(0usize),
        ),
    ] {
        let (allocation_id, public_ip) = allocated(case, &router).await;
        ok(
            case,
            &router,
            "AssociateAddress",
            &[
                param("AllocationId", &allocation_id),
                param("InstanceId", &elastic),
            ],
        )
        .await;
        let reported = described(case, &router, &elastic).await;
        assert_eq!(
            reported.public_ip.as_deref(),
            Some(public_ip.as_str()),
            "case {case:?}: the instance reports the address just associated, got {reported:?}"
        );
        if let Some(index) = previous {
            assert_ne!(
                reported.public_ip.as_deref(),
                swapped_in.get(index).map(String::as_str),
                "case {case:?}: the swap leaves the earlier address behind, got {reported:?}"
            );
        }
        // An interface holding only an Elastic IP reports no Amazon-assigned hostname of its
        // own, that member being the name of the address AWS assigned the interface; and the
        // VPC hands out no public hostname for the Elastic IP either, so the association
        // reporting it carries the EMPTY name.
        assert_announced(case, &reported, false, false);
        swapped_in.push(public_ip);
    }

    // And the mapped instance once the caller turns the attribute on: enabling it gives the
    // addresses already in the VPC their hostnames, which is the one host this emulator
    // announces.
    let enabled_case = "the mapped address once the VPC is asked to hand out public hostnames";
    ok(
        enabled_case,
        &router,
        "ModifyVpcAttribute",
        &[
            param("VpcId", &vpc_id),
            param("EnableDnsHostnames.Value", "true"),
        ],
    )
    .await;
    let reported = described(enabled_case, &router, &mapped).await;
    assert_announced(enabled_case, &reported, true, true);
    // And the instance holding an Elastic IP in that same VPC: the attribute hands out the name
    // of every public address in the VPC, so the association reporting that address and the
    // instance's own `dnsName` now announce the host this emulator is reached at too.
    let elastic_enabled_case = "the Elastic IP once that same VPC hands out public hostnames";
    let reported = described(elastic_enabled_case, &router, &elastic).await;
    assert_announced(elastic_enabled_case, &reported, true, false);
}

/// RULE, on the ADDRESS the call arrived at: the hostname announced is the host THIS EMULATOR
/// WAS REACHED AT, so a caller that addressed an endpoint of this emulator is answered that
/// endpoint's own host rather than one fixed value.
///
/// The rows differ along what that reading answers from: an ADDRESS of this process (announced
/// as it stands, with the port it carries left off, a hostname member carrying none), a
/// BRACKETED IPv6 literal (no hostname at all, so the zone a resolver answers with the loopback
/// interface is announced instead), and a caller that addressed one of Amazon Web Services' own
/// hosts (no endpoint of this emulator's, so the base this process is served at answers).
#[tokio::test]
async fn the_announced_hostname_is_the_endpoint_the_call_reached() {
    let (router, _engine) = super::ec2_query::emulator();
    // The account's default subnet maps a public IPv4 address on launch and its VPC hands out
    // public hostnames, so this instance has a hostname to announce at all.
    let case = "an instance of the account's default network";
    let body = ok(
        case,
        &router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: a launch reports its instance: {body}"));
    let reported = until_running(case, &router, &instance_id).await;
    assert!(
        reported.public_ip.is_some(),
        "case {case:?}: the launch is given a public address, got {reported:?}"
    );

    // (case, the `Host` the call arrived at, the host every public hostname must then name)
    let rows: [(&str, Option<&str>, &str); 3] = [
        (
            "a call that reached an address of this process",
            Some("127.0.0.1:41234"),
            "127.0.0.1",
        ),
        (
            "a call that reached a bracketed IPv6 literal",
            Some("[::1]:8443"),
            // RFC 6761 reserves `localhost` for the loopback interface, which is the interface
            // the core binds its listeners on: an authority that is no hostname at all leaves
            // that zone as the only address there is to announce.
            "localhost",
        ),
        (
            "a call that addressed one of Amazon Web Services' own hosts",
            None,
            announced_zone(),
        ),
    ];
    for (case, authority, expected) in rows {
        let reported = described_reached_at(case, &router, &instance_id, authority).await;
        for (member, value) in [
            ("dnsName", &reported.dns_name),
            (
                "networkInterfaceSet.item.publicDnsName",
                &reported.interface_dns_name,
            ),
            (
                "networkInterfaceSet.item.association.publicDnsName",
                &reported.association_dns_name,
            ),
            (
                "networkInterfaceSet.item.publicIpDnsNameOptions.publicIpv4DnsName",
                &reported.interface_options_dns_name,
            ),
        ] {
            assert_eq!(
                value.as_deref(),
                Some(expected),
                "case {case:?}: expected {member} to name the host the call reached \
                 ({expected:?}), got {value:?} in {reported:?}"
            );
        }
    }
}
