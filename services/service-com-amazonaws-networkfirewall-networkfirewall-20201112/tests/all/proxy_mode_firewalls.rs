// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PROXY MODE firewall `CreateFirewall` creates from a
//! `VpcEndpoint`, and for the NAT gateways it sends that firewall's inspected traffic out
//! through.
//!
//! RULE under test: a proxy mode firewall's firewall endpoints and NAT gateways are created
//! in the one VPC its `VpcEndpoint` names, one gateway per Availability Zone an endpoint
//! subnet sits in — so a request whose `NatGatewayCreateMappings` do not cover exactly those
//! zones is refused with HTTP 400 `InvalidRequestException` and creates nothing, while a
//! request that does cover them is served: the firewall reaches `READY`, its `SyncStates`
//! cover the endpoint zones, and each zone reports one `NatGatewayAttachment` naming a NAT
//! gateway Amazon EC2 holds in that mapping's subnet with that mapping's private address.
//!
//! Every test mounts Amazon EC2 beside Network Firewall on one engine, exactly as the
//! assembled emulator mounts them, because the VPC, the subnets and the NAT gateways are all
//! ITS resources: the networks are created through EC2's own API and the ids asserted on are
//! the ids EC2 minted. Network Firewall is driven the way a client drives it, over the wire
//! through the same router the emulator boots.
//!
//! The tests are tables: each row is one input in the class the rule covers, and every
//! assertion names its row and the actual value. Every wait is a poll loop on the CONDITION
//! with a generous deadline, never a fixed sleep.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::harness::{
    availability_zones, error_code, error_message, string_at, Harness, ACCOUNT,
    NOT_FOUND_MESSAGE, REGION,
};

/// The modelled error a request the service refuses as a bad request carries
/// (`smithy_query(query="operation",operation="CreateFirewall")`: `InvalidRequestException`,
/// client, HTTP 400 — the only client-error class `CreateFirewall` models beside
/// `InvalidOperationException`, `LimitExceededException` and `ThrottlingException`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The error a read naming a firewall this service does not hold is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// What a request whose NAT gateway mappings do not cover exactly the Availability Zones of
/// the firewall's endpoint subnets is refused with, verbatim: fixed text for this error
/// class, carrying nothing from the request.
const ZONE_MISMATCH: &str =
    "VpcEndpoint subnet must be in the same availability zone as the NAT gateway.";

/// What a request asking for a NAT gateway in one of the firewall's own endpoint subnets is
/// refused with — the rule the model states on `NatGatewayCreateMapping$SubnetId`.
const NAT_SUBNET: &str =
    "The NAT gateway subnet must be in the firewall's VPC and can't be one of the firewall \
     endpoint subnets.";

/// The `TransparentFilteringNatScope` a proxy mode firewall created without the member reads
/// back as: "if you don't specify a value, the firewall uses `NAT_ALL`"
/// (`smithy_query(query="doc",shape="CreateFirewallRequest",member="TransparentFilteringNatScope")`).
const NAT_ALL: &str = "NAT_ALL";

/// The other member of that enum (`smithy_query(query="shape",shape="TransparentFilteringNatScope")`).
const NAT_NONE: &str = "NAT_NONE";

/// The `ConnectivityType` Amazon EC2 reports a NAT gateway created without Elastic IP
/// allocations in: "to create a private NAT gateway, specify only `PrivateIps`"
/// (`NatGatewayCreateMapping`).
const PRIVATE_GATEWAY: &str = "private";

/// The same for one created with them.
const PUBLIC_GATEWAY: &str = "public";

/// The `State` Amazon EC2 reports a NAT gateway in once it can process traffic
/// (`com.amazonaws.ec2#NatGateway$State`).
const GATEWAY_AVAILABLE: &str = "available";

/// How long a test waits for a CONDITION the clock owes before giving up. Far above the spans
/// the emulator owes, because what each wait below loops on is the state the emulator
/// REPORTS, never an elapsed time.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One VPC with one subnet per entry of `subnets`, created through Amazon EC2's own API;
/// every id is the one EC2 MINTED.
struct Network {
    /// The VPC the firewall's endpoints and gateways go in.
    vpc_id: String,
    /// The subnets, in the order they were asked for.
    subnet_ids: Vec<String>,
    /// The Availability Zone each of those subnets belongs to, in the same order.
    subnet_zones: Vec<String>,
    /// The address each of those subnets lends a NAT gateway, in the same order.
    subnet_addresses: Vec<String>,
}

/// Create [`Network`] in `ec2`: the VPC `vpc_cidr` and one subnet per entry of `subnets`,
/// each entry being its CIDR block and the INDEX of the Availability Zone of the Region it is
/// created in.
///
/// The zone is named rather than left to EC2, because "if you create more than one subnet in
/// your VPC, we do not necessarily select a different zone for each subnet"
/// (`CreateSubnetRequest$AvailabilityZone`) — and a test of the zone pairing has to be able to
/// put two subnets in ONE zone and two in different ones.
async fn create_network(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    vpc_cidr: &str,
    subnets: &[(&str, usize)],
) -> Network {
    let created = ec2
        .create_vpc()
        .cidr_block(vpc_cidr)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create {vpc_cidr}: {error:?}"));
    let vpc_id = created
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report the VPC it minted"))
        .to_string();

    let zones = availability_zones(ec2, case).await;
    let mut subnet_ids = Vec::with_capacity(subnets.len());
    let mut subnet_zones = Vec::with_capacity(subnets.len());
    let mut subnet_addresses = Vec::with_capacity(subnets.len());
    for (cidr, zone_index) in subnets {
        let zone = zones
            .get(*zone_index)
            .unwrap_or_else(|| panic!("case {case:?}: {REGION} must have a zone {zone_index}"));
        let created = ec2
            .create_subnet()
            .vpc_id(&vpc_id)
            .cidr_block(*cidr)
            .availability_zone(zone)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must create the subnet {cidr}: {error:?}")
            });
        let subnet = created
            .subnet()
            .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must report the subnet"));
        subnet_ids.push(
            subnet
                .subnet_id()
                .unwrap_or_else(|| panic!("case {case:?}: the subnet must carry its id"))
                .to_string(),
        );
        subnet_zones.push(zone.clone());
        // An address of the subnet's own block that is not one of the five AWS reserves at
        // its start and end, so a NAT gateway may be given it.
        let prefix = cidr
            .split('/')
            .next()
            .and_then(|network| network.rsplit_once('.').map(|(head, _)| head.to_string()))
            .unwrap_or_else(|| panic!("case {case:?}: {cidr} must be an IPv4 block"));
        subnet_addresses.push(format!("{prefix}.10"));
    }

    Network {
        vpc_id,
        subnet_ids,
        subnet_zones,
        subnet_addresses,
    }
}

/// The `NatGatewayCreateMappings` entry for the subnet at `index` of `network`: the subnet
/// and the private address it lends the gateway.
fn nat_mapping(network: &Network, index: usize) -> Value {
    json!({
        "SubnetId": network.subnet_ids[index],
        "PrivateIps": [network.subnet_addresses[index]],
    })
}

/// Ask `CreateFirewall` for the proxy mode firewall `name`: its endpoints in the subnets
/// `endpoints` names by index into `network`, its NAT gateways as `nat_mappings` gives them,
/// and `extra` merged over the request so a row can add the proxy members.
async fn create_proxy_firewall(
    harness: &Harness,
    name: &str,
    network: &Network,
    endpoints: &[usize],
    nat_mappings: Option<Vec<Value>>,
    extra: &Value,
) -> (u16, Value) {
    let policy_arn = harness.shared_policy(&format!("{name}-policy")).await;
    let subnet_mappings: Vec<Value> = endpoints
        .iter()
        .map(|index| json!({ "SubnetId": network.subnet_ids[*index] }))
        .collect();
    let mut request = json!({
        "FirewallName": name,
        "FirewallPolicyArn": policy_arn,
        "VpcEndpoint": {
            "VpcId": network.vpc_id,
            "SubnetMappings": subnet_mappings,
        },
    });
    if let Some(mappings) = nat_mappings {
        request["NatGatewayCreateMappings"] = json!(mappings);
    }
    for (member, value) in extra.as_object().into_iter().flatten() {
        request[member] = value.clone();
    }
    harness.call("CreateFirewall", &request).await
}

/// Poll `DescribeFirewall` until the firewall reports `READY`, and answer that response.
///
/// Waits for the CONDITION rather than for a duration: the clock owes the firewall its
/// `PROVISIONING` -> `READY` move and its NAT gateways their move into service, so a loaded
/// host only makes this loop more times.
async fn ready_firewall(harness: &Harness, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let described = harness
            .ok("DescribeFirewall", &json!({ "FirewallName": name }))
            .await;
        if described["FirewallStatus"]["Status"] == json!("READY") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the firewall {name} to reach READY, last saw {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The NAT gateway attachments a `DescribeFirewall` response reports, as
/// `(zone, gateway id, status)` rows sorted by zone.
fn nat_attachments(described: &Value) -> Vec<(String, String, String)> {
    let mut rows: Vec<(String, String, String)> = described["FirewallStatus"]["SyncStates"]
        .as_object()
        .unwrap_or_else(|| panic!("expected SyncStates in {described:?}"))
        .iter()
        .flat_map(|(zone, sync_state)| {
            sync_state["NatGatewayAttachments"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|attachment| {
                    (
                        zone.clone(),
                        string_at(attachment, &["NatGatewayId"]).to_string(),
                        string_at(attachment, &["Status"]).to_string(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    rows.sort();
    rows
}

/// The Availability Zones a `DescribeFirewall` response reports a `SyncStates` entry for.
fn synced_zones(described: &Value) -> BTreeSet<String> {
    described["FirewallStatus"]["SyncStates"]
        .as_object()
        .unwrap_or_else(|| panic!("expected SyncStates in {described:?}"))
        .keys()
        .cloned()
        .collect()
}

/// What Amazon EC2 holds about the NAT gateway `nat_gateway_id`:
/// `(subnet, vpc, connectivity type, state, private addresses)`.
async fn held_gateway(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    nat_gateway_id: &str,
) -> (String, String, String, String, Vec<String>) {
    let described = ec2
        .describe_nat_gateways()
        .nat_gateway_ids(nat_gateway_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must describe {nat_gateway_id}: {error:?}")
        });
    let gateway = described
        .nat_gateways()
        .iter()
        .find(|gateway| gateway.nat_gateway_id() == Some(nat_gateway_id))
        .unwrap_or_else(|| panic!("case {case:?}: EC2 must hold {nat_gateway_id}: {described:?}"));
    (
        gateway.subnet_id().unwrap_or_default().to_string(),
        gateway.vpc_id().unwrap_or_default().to_string(),
        gateway
            .connectivity_type()
            .map(|connectivity| connectivity.as_str().to_string())
            .unwrap_or_default(),
        gateway
            .state()
            .map(|state| state.as_str().to_string())
            .unwrap_or_default(),
        gateway
            .nat_gateway_addresses()
            .iter()
            .filter_map(::aws_sdk_ec2::types::NatGatewayAddress::private_ip)
            .map(str::to_string)
            .collect(),
    )
}

/// The PRIMARY private address Amazon EC2 reports for the NAT gateway `nat_gateway_id`: the
/// one its create gave it ("the first address is the primary address",
/// `NatGatewayCreateMapping$PrivateIps`).
async fn primary_address_of(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    nat_gateway_id: &str,
) -> String {
    let described = ec2
        .describe_nat_gateways()
        .nat_gateway_ids(nat_gateway_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must describe {nat_gateway_id}: {error:?}")
        });
    described
        .nat_gateways()
        .iter()
        .flat_map(::aws_sdk_ec2::types::NatGateway::nat_gateway_addresses)
        .find(|address| address.is_primary() == Some(true))
        .and_then(::aws_sdk_ec2::types::NatGatewayAddress::private_ip)
        .unwrap_or_else(|| {
            panic!("case {case:?}: {nat_gateway_id} must hold a primary private address")
        })
        .to_string()
}

/// The NAT gateway ids Amazon EC2 holds in `vpc_id` that are not going away.
async fn gateways_in_vpc(ec2: &::aws_sdk_ec2::Client, case: &str, vpc_id: &str) -> Vec<String> {
    let by_vpc = ::aws_sdk_ec2::types::Filter::builder()
        .name("vpc-id")
        .values(vpc_id.to_string())
        .build();
    let described = ec2
        .describe_nat_gateways()
        .filter(by_vpc)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must describe the NAT gateways of {vpc_id}: {error:?}")
        });
    described
        .nat_gateways()
        .iter()
        .filter_map(::aws_sdk_ec2::types::NatGateway::nat_gateway_id)
        .map(str::to_string)
        .collect()
}

/// RULE: a proxy mode firewall's NAT gateways sit in the same Availability Zones as its
/// firewall endpoints — "specify one subnet for each Availability Zone, and a NAT gateway
/// mapping in each of those Availability Zones" (`VpcEndpoint$SubnetMappings`), in a subnet
/// that is not an endpoint subnet itself — so a create whose mappings do not pair with the
/// endpoint zones that way is refused with HTTP 400 `InvalidRequestException` and creates
/// nothing at all, in this service or in Amazon EC2.
///
/// The table spans how the pairing fails: a gateway in a zone with no endpoint, no gateway at
/// all, an endpoint zone with no gateway of its own, a second gateway outside the endpoint
/// zones, a gateway asked for in a firewall endpoint subnet, and one subnet named twice —
/// plus the control, the pairing the model documents, which is served.
#[tokio::test]
async fn a_proxy_create_is_refused_unless_its_nat_gateways_pair_with_the_endpoint_zones() {
    struct Case {
        name: &'static str,
        /// The endpoint subnets, by index into the network below.
        endpoints: &'static [usize],
        /// The NAT gateway mappings, by index, or `None` for a request that names none.
        nat: Option<&'static [usize]>,
        /// The message the create must be refused with, or `None` when it must be served.
        refused_with: Option<&'static str>,
    }
    // The network every row is placed in: an endpoint subnet and a NAT subnet in zone 0, a
    // NAT subnet in zone 1, and a second endpoint subnet in zone 1.
    let subnets: [(&str, usize); 4] = [
        ("10.80.1.0/24", 0),
        ("10.80.2.0/24", 0),
        ("10.80.3.0/24", 1),
        ("10.80.4.0/24", 1),
    ];
    let cases = [
        Case {
            name: "gateway-in-a-zone-with-no-endpoint",
            endpoints: &[0],
            nat: Some(&[2]),
            refused_with: Some(ZONE_MISMATCH),
        },
        Case {
            name: "no-gateway-at-all",
            endpoints: &[0],
            nat: None,
            refused_with: Some(ZONE_MISMATCH),
        },
        Case {
            name: "an-endpoint-zone-without-a-gateway",
            endpoints: &[0, 3],
            nat: Some(&[1]),
            refused_with: Some(ZONE_MISMATCH),
        },
        Case {
            name: "a-second-gateway-outside-the-endpoint-zones",
            endpoints: &[0],
            nat: Some(&[1, 2]),
            refused_with: Some(ZONE_MISMATCH),
        },
        Case {
            name: "a-gateway-in-a-firewall-endpoint-subnet",
            endpoints: &[0],
            nat: Some(&[0]),
            refused_with: Some(NAT_SUBNET),
        },
        Case {
            name: "one-subnet-named-twice",
            endpoints: &[0],
            nat: Some(&[1, 1]),
            refused_with: Some(
                "NatGatewayCreateMappings names subnet SUBNET more than once.",
            ),
        },
        Case {
            name: "the-documented-pairing",
            endpoints: &[0],
            nat: Some(&[1]),
            refused_with: None,
        },
    ];

    for case in cases {
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let network = create_network(&ec2, case.name, "10.80.0.0/16", &subnets).await;
        let mappings = case.nat.map(|indexes| {
            indexes
                .iter()
                .map(|index| nat_mapping(&network, *index))
                .collect::<Vec<Value>>()
        });

        let (status, body) = create_proxy_firewall(
            &harness,
            case.name,
            &network,
            case.endpoints,
            mappings,
            &json!({}),
        )
        .await;

        let Some(expected) = case.refused_with else {
            assert_eq!(
                status, 200,
                "case {name:?}: expected the documented pairing to be served, got HTTP {status} \
                 with {body:?}",
                name = case.name
            );
            continue;
        };
        // The one row whose refusal is request-derived names the subnet it was given twice.
        let expected = expected.replace("SUBNET", &network.subnet_ids[1]);
        assert_eq!(
            (status, error_code(&body).as_str(), error_message(&body).as_str()),
            (400, INVALID_REQUEST, expected.as_str()),
            "case {name:?}: expected the unpaired placement refused, got HTTP {status} with \
             {body:?}",
            name = case.name
        );

        // Nothing was created: the name resolves nowhere, and EC2 holds no NAT gateway of
        // this firewall's in the VPC it would have filtered in.
        let (read_status, read) = harness
            .call("DescribeFirewall", &json!({ "FirewallName": case.name }))
            .await;
        assert_eq!(
            (read_status, error_code(&read).as_str(), error_message(&read).as_str()),
            (400, NOT_FOUND, NOT_FOUND_MESSAGE),
            "case {name:?}: expected no firewall to have been created, the read answered HTTP \
             {read_status} with {read:?}",
            name = case.name
        );
        let held = gateways_in_vpc(&ec2, case.name, &network.vpc_id).await;
        assert_eq!(
            held,
            Vec::<String>::new(),
            "case {name:?}: expected the refusal to create no NAT gateway in {vpc}, EC2 holds \
             {held:?}",
            name = case.name,
            vpc = network.vpc_id
        );
    }
}

/// RULE: a served proxy mode create reports the firewall it stored — its `VpcEndpoint`, its
/// `NatGatewayCreateMappings` and its `TransparentFilteringNatScope`, which is the value the
/// request named or `NAT_ALL` when it named none — and that firewall reaches `READY` with one
/// `NatGatewayAttachment` in its endpoint's Availability Zone, naming a NAT gateway Amazon EC2
/// holds in the mapped subnet of the firewall's VPC with the mapped private address.
///
/// The table spans the values `TransparentFilteringNatScope` can arrive as, the absent member
/// included, because the member is the one setting of a proxy mode firewall with a documented
/// default.
#[tokio::test]
async fn a_proxy_firewall_reads_back_its_scope_behind_the_nat_gateway_ec2_holds() {
    // (case, the member the request carries, the scope the firewall reads back as)
    let cases: [(&str, Value, &str); 3] = [
        ("no-scope-at-all", json!({}), NAT_ALL),
        (
            "the-nat-all-scope",
            json!({ "TransparentFilteringNatScope": NAT_ALL }),
            NAT_ALL,
        ),
        (
            "the-nat-none-scope",
            json!({ "TransparentFilteringNatScope": NAT_NONE }),
            NAT_NONE,
        ),
    ];

    for (case, extra, expected_scope) in cases {
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let network = create_network(
            &ec2,
            case,
            "10.81.0.0/16",
            &[("10.81.1.0/24", 0), ("10.81.2.0/24", 0)],
        )
        .await;

        let (status, created) =
            create_proxy_firewall(&harness, case, &network, &[0], Some(vec![nat_mapping(&network, 1)]), &extra)
                .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the proxy mode create to be served, got HTTP {status} with \
             {created:?}"
        );
        assert_eq!(
            string_at(&created, &["Firewall", "FirewallArn"]),
            format!("arn:aws:network-firewall:{REGION}:{ACCOUNT}:firewall/{case}"),
            "case {case:?}: expected the firewall's own ARN, got {created:?}"
        );

        let described = ready_firewall(&harness, case, case).await;
        let firewall = &described["Firewall"];
        assert_eq!(
            firewall["TransparentFilteringNatScope"],
            json!(expected_scope),
            "case {case:?}: expected the scope {expected_scope}, got {firewall:?}"
        );
        assert_eq!(
            firewall["VpcEndpoint"],
            json!({
                "VpcId": network.vpc_id,
                "SubnetMappings": [{ "SubnetId": network.subnet_ids[0] }],
            }),
            "case {case:?}: expected the VpcEndpoint the create named, got {firewall:?}"
        );
        assert_eq!(
            firewall["NatGatewayCreateMappings"],
            json!([nat_mapping(&network, 1)]),
            "case {case:?}: expected the mappings the create named, got {firewall:?}"
        );
        assert_eq!(
            synced_zones(&described),
            BTreeSet::from([network.subnet_zones[0].clone()]),
            "case {case:?}: expected the endpoint's zone alone, got {described:?}"
        );

        let attachments = nat_attachments(&described);
        assert_eq!(
            attachments.len(),
            1,
            "case {case:?}: expected exactly one NAT gateway attachment, got {attachments:?}"
        );
        let (zone, nat_gateway_id, attachment_status) = attachments[0].clone();
        assert_eq!(
            (zone.as_str(), attachment_status.as_str()),
            (network.subnet_zones[0].as_str(), "READY"),
            "case {case:?}: expected a READY attachment in the endpoint's zone, got \
             {attachments:?}"
        );
        assert!(
            nat_gateway_id.starts_with("nat-"),
            "case {case:?}: expected an EC2 NAT gateway id, got {nat_gateway_id:?}"
        );

        // The gateway the attachment names is one EC2 HOLDS, in the mapped subnet of the
        // firewall's own VPC, with the address the mapping asked for.
        let (subnet_id, vpc_id, connectivity, state, addresses) =
            held_gateway(&ec2, case, &nat_gateway_id).await;
        assert_eq!(
            (
                subnet_id.as_str(),
                vpc_id.as_str(),
                connectivity.as_str(),
                state.as_str()
            ),
            (
                network.subnet_ids[1].as_str(),
                network.vpc_id.as_str(),
                PRIVATE_GATEWAY,
                GATEWAY_AVAILABLE
            ),
            "case {case:?}: expected EC2 to hold {nat_gateway_id} in the mapped subnet"
        );
        assert!(
            addresses.contains(&network.subnet_addresses[1]),
            "case {case:?}: expected the mapped private address in {addresses:?}"
        );
    }
}

/// RULE (the same pairing, over more than one zone): a proxy mode firewall spanning two
/// Availability Zones carries one firewall endpoint and one NAT gateway in EACH of them, each
/// gateway in the subnet its own mapping named, and reaches `READY` that way.
#[tokio::test]
async fn a_two_zone_proxy_firewall_carries_one_nat_gateway_per_zone() {
    let case = "two-zones";
    let harness = Harness::with_ec2();
    let ec2 = harness.ec2();
    // Endpoint subnets in zones 0 and 1, and a NAT subnet in each of those zones.
    let network = create_network(
        &ec2,
        case,
        "10.82.0.0/16",
        &[
            ("10.82.1.0/24", 0),
            ("10.82.2.0/24", 1),
            ("10.82.3.0/24", 0),
            ("10.82.4.0/24", 1),
        ],
    )
    .await;

    let (status, created) = create_proxy_firewall(
        &harness,
        case,
        &network,
        &[0, 1],
        Some(vec![nat_mapping(&network, 2), nat_mapping(&network, 3)]),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the two-zone create to be served, got HTTP {status} with \
         {created:?}"
    );

    let described = ready_firewall(&harness, case, case).await;
    assert_eq!(
        synced_zones(&described),
        BTreeSet::from([
            network.subnet_zones[0].clone(),
            network.subnet_zones[1].clone()
        ]),
        "case {case:?}: expected a SyncStates entry per endpoint zone, got {described:?}"
    );

    let attachments = nat_attachments(&described);
    assert_eq!(
        attachments.len(),
        2,
        "case {case:?}: expected one NAT gateway attachment per zone, got {attachments:?}"
    );
    // Each zone's gateway sits in the NAT subnet of THAT zone: the mapping at index 2 is in
    // the zone of the endpoint at index 0, and the one at index 3 in the zone of index 1.
    for (zone, nat_gateway_id, attachment_status) in attachments {
        let expected_subnet = if zone == network.subnet_zones[0] {
            network.subnet_ids[2].clone()
        } else {
            network.subnet_ids[3].clone()
        };
        assert_eq!(
            attachment_status, "READY",
            "case {case:?}: expected the attachment in {zone} READY, got {attachment_status:?}"
        );
        let (subnet_id, _, _, state, _) = held_gateway(&ec2, case, &nat_gateway_id).await;
        assert_eq!(
            (subnet_id.as_str(), state.as_str()),
            (expected_subnet.as_str(), GATEWAY_AVAILABLE),
            "case {case:?}: expected the gateway of {zone} in {expected_subnet}"
        );
    }
}

/// RULE (the public half of the same mapping): a mapping naming Elastic IP allocations asks
/// for a PUBLIC NAT gateway — "to create a public NAT gateway, specify `AllocationIds`, and
/// one `PrivateIps` address for each Elastic IP address" (`NatGatewayCreateMapping`) — so the
/// gateway Amazon EC2 holds for it carries that connectivity type and that address.
#[tokio::test]
async fn a_mapping_naming_elastic_ip_allocations_creates_a_public_nat_gateway() {
    let case = "public-gateway";
    let harness = Harness::with_ec2();
    let ec2 = harness.ec2();
    let network = create_network(
        &ec2,
        case,
        "10.83.0.0/16",
        &[("10.83.1.0/24", 0), ("10.83.2.0/24", 0)],
    )
    .await;
    let allocated = ec2
        .allocate_address()
        .domain(::aws_sdk_ec2::types::DomainType::Vpc)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must allocate an address: {error:?}"));
    let allocation_id = allocated
        .allocation_id()
        .unwrap_or_else(|| panic!("case {case:?}: AllocateAddress must report its allocation"))
        .to_string();

    let mapping = json!({
        "SubnetId": network.subnet_ids[1],
        "AllocationIds": [allocation_id],
        "PrivateIps": [network.subnet_addresses[1]],
    });
    let (status, created) = create_proxy_firewall(
        &harness,
        case,
        &network,
        &[0],
        Some(vec![mapping.clone()]),
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the public-gateway create to be served, got HTTP {status} with \
         {created:?}"
    );

    let described = ready_firewall(&harness, case, case).await;
    assert_eq!(
        described["Firewall"]["NatGatewayCreateMappings"],
        json!([mapping]),
        "case {case:?}: expected the mapping the create named, got {described:?}"
    );
    let attachments = nat_attachments(&described);
    assert_eq!(
        attachments.len(),
        1,
        "case {case:?}: expected exactly one NAT gateway attachment, got {attachments:?}"
    );
    let (subnet_id, vpc_id, connectivity, state, addresses) =
        held_gateway(&ec2, case, &attachments[0].1).await;
    assert_eq!(
        (
            subnet_id.as_str(),
            vpc_id.as_str(),
            connectivity.as_str(),
            state.as_str()
        ),
        (
            network.subnet_ids[1].as_str(),
            network.vpc_id.as_str(),
            PUBLIC_GATEWAY,
            GATEWAY_AVAILABLE
        ),
        "case {case:?}: expected EC2 to hold a public gateway in the mapped subnet"
    );
    assert!(
        addresses.contains(&network.subnet_addresses[1]),
        "case {case:?}: expected the mapped private address in {addresses:?}"
    );
}

/// RULE (the addresses half of the same mapping): "for a private NAT gateway, specify from 1
/// to 8 addresses. The first address is the primary address"
/// (`NatGatewayCreateMapping$PrivateIps`) — so every address a mapping names is on the NAT
/// gateway Amazon EC2 holds for it, the first of them that gateway's primary address.
///
/// The rows span how many addresses one mapping names.
#[tokio::test]
async fn every_private_address_a_mapping_names_is_on_its_nat_gateway() {
    // (case, the addresses of the NAT subnet the mapping names, by last octet)
    let cases: [(&str, &[u8]); 3] = [
        ("one-address", &[10]),
        ("two-addresses", &[10, 11]),
        ("four-addresses", &[10, 11, 12, 13]),
    ];

    for (case, octets) in cases {
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let network = create_network(
            &ec2,
            case,
            "10.85.0.0/16",
            &[("10.85.1.0/24", 0), ("10.85.2.0/24", 0)],
        )
        .await;
        let addresses: Vec<String> = octets
            .iter()
            .map(|octet| format!("10.85.2.{octet}"))
            .collect();
        let mapping = json!({
            "SubnetId": network.subnet_ids[1],
            "PrivateIps": addresses,
        });

        let (status, created) = create_proxy_firewall(
            &harness,
            case,
            &network,
            &[0],
            Some(vec![mapping.clone()]),
            &json!({}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got HTTP {status} with {created:?}"
        );

        let described = ready_firewall(&harness, case, case).await;
        assert_eq!(
            described["Firewall"]["NatGatewayCreateMappings"],
            json!([mapping]),
            "case {case:?}: expected the mapping the create named, got {described:?}"
        );
        let attachments = nat_attachments(&described);
        assert_eq!(
            attachments.len(),
            1,
            "case {case:?}: expected exactly one NAT gateway attachment, got {attachments:?}"
        );
        let nat_gateway_id = attachments[0].1.clone();
        let (_, _, connectivity, state, held) = held_gateway(&ec2, case, &nat_gateway_id).await;
        assert_eq!(
            (connectivity.as_str(), state.as_str()),
            (PRIVATE_GATEWAY, GATEWAY_AVAILABLE),
            "case {case:?}: expected an available private gateway, got {held:?}"
        );
        for address in &addresses {
            assert!(
                held.contains(address),
                "case {case:?}: expected the named address {address} on the gateway, got \
                 {held:?}"
            );
        }
        assert_eq!(
            primary_address_of(&ec2, case, &nat_gateway_id).await,
            addresses[0],
            "case {case:?}: expected the first address named to be the gateway's primary one"
        );
    }
}

/// RULE: `DeleteAssociatedNatGateways` is a setting of a PROXY MODE firewall — "Network
/// Firewall detaches the NAT gateways from the firewall and keeps them. This is the default"
/// — so the flag takes that firewall's gateways away in Amazon EC2, while a delete that does
/// not ask for the cascade leaves them in the account.
///
/// The rows span the flag's two values against the same firewall shape, each with its own
/// network so one row cannot read the other's gateways.
#[tokio::test]
async fn the_cascade_flag_decides_whether_a_proxy_firewalls_gateways_go_with_it() {
    // (case, the flag the delete carries, whether EC2 must still hold the gateway after it)
    let cases: [(&str, Value, bool); 2] = [
        (
            "cascade-deleted",
            json!({ "DeleteAssociatedNatGateways": true }),
            false,
        ),
        ("cascade-defaulted", json!({}), true),
    ];

    for (case, flag, kept) in cases {
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let network = create_network(
            &ec2,
            case,
            "10.84.0.0/16",
            &[("10.84.1.0/24", 0), ("10.84.2.0/24", 0)],
        )
        .await;
        let (status, created) = create_proxy_firewall(
            &harness,
            case,
            &network,
            &[0],
            Some(vec![nat_mapping(&network, 1)]),
            &json!({}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got HTTP {status} with {created:?}"
        );
        let described = ready_firewall(&harness, case, case).await;
        let nat_gateway_id = nat_attachments(&described)
            .first()
            .map(|(_, nat_gateway_id, _)| nat_gateway_id.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected a gateway in {described:?}"));

        let mut request = json!({ "FirewallName": case });
        for (member, value) in flag.as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        let (status, body) = harness.call("DeleteFirewall", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to be served, got HTTP {status} with {body:?}"
        );

        if kept {
            let (_, _, _, state, _) = held_gateway(&ec2, case, &nat_gateway_id).await;
            assert_eq!(
                state, GATEWAY_AVAILABLE,
                "case {case:?}: expected the default delete to keep {nat_gateway_id}, EC2 \
                 reports {state:?}"
            );
            continue;
        }
        // The cascade takes the gateway away: EC2 reports it leaving rather than available.
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let (_, _, _, state, _) = held_gateway(&ec2, case, &nat_gateway_id).await;
            if state != GATEWAY_AVAILABLE {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the cascade to delete {nat_gateway_id}, EC2 still \
                 reports {state:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
