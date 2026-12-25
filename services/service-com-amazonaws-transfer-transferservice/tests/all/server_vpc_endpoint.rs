// SPDX-License-Identifier: CC0-1.0

//! The VPC endpoint a server hosted in the caller's own virtual private cloud is reached
//! through, and the `EndpointDetails.VpcEndpointId` a description of such a server reports.
//!
//! RULE: a server whose `EndpointType` is `VPC` is hosted inside the VPC the request names, and
//! the service places an INTERFACE VPC endpoint there on the caller's behalf — so a description
//! of the server reports that endpoint's id as `EndpointDetails.VpcEndpointId`
//! (`smithy_query(query="shape",shape="EndpointDetails")`: target `VpcEndpointId`,
//! `@length min=max=22`, pattern `^vpce-[0-9a-f]{17}$`), and Amazon EC2 — the service that OWNS
//! VPC endpoints — resolves that id to an endpoint in the same VPC and subnets, connected to
//! the Region's Transfer Family server endpoint service. A server of any other endpoint type
//! has none placed for it: a `PUBLIC` one is reached over the internet, and a `VPC_ENDPOINT`
//! one names an endpoint the CALLER created, which is the id it reports back.
//!
//! What makes the id worth reporting is the sentence `EndpointDetails$SecurityGroupIds` states:
//! "while `SecurityGroupIds` appears in the response syntax … this field is not populated in
//! `DescribeServer` responses. Security groups are managed at the VPC endpoint level … To
//! retrieve current security group information, use the EC2 `DescribeVpcEndpoints` API with the
//! `VpcEndpointId` returned in the response." So this suite follows exactly that path: it reads
//! the id off `DescribeServer` and resolves it through EC2's own `DescribeVpcEndpoints`, with
//! Amazon EC2 mounted beside this service by the shared [`crate::harness`] — what is asserted
//! is an endpoint that exists for a client, not an id this service remembers.
//!
//! The rows span what the rule generalises over: the endpoint type, how many subnets the server
//! is placed in, whether the configuration names security groups, and which protocol the server
//! serves. Its other two directions are asserted on their own: an update of a VPC-hosted
//! server's endpoint settings is applied TO the endpoint it already has — which moves to the
//! subnets and carries the groups the server is then configured with, under the id it had — an
//! endpoint is placed by an update that moves a server INTO a VPC and given up by one that
//! moves it out, and it does not outlive the server that was reached through it.

use aws_sdk_ec2::types::{Filter, VpcEndpoint};
use serde_json::{json, Value};

use crate::harness::{member_of, poll_until, Emulator, REGION};

/// The CIDR block of the VPC every case of this suite places its server in.
const VPC_BLOCK: &str = "10.73.0.0/16";

/// The CIDR blocks of the subnets a case places its server's endpoint interfaces in, one per
/// Availability Zone a case asks for.
const SUBNET_BLOCKS: [&str; 2] = ["10.73.1.0/24", "10.73.2.0/24"];

/// The endpoint service of the Transfer Family SERVER plane in [`REGION`], as Amazon EC2
/// publishes it: `com.amazonaws.<region>.<label>`, with the label of the plane a file-transfer
/// client's connection terminates on. A server's own endpoint connects to a CELL of it, named
/// by this name and the cell's number ([`is_server_plane_cell`]).
fn server_endpoint_service() -> String {
    format!("com.amazonaws.{REGION}.transfer.server")
}

/// Whether `service_name` names a cell of the Region's server plane: the plane's own name
/// followed by `.c-` and the cell's number, which is the `ServiceName` a recorded
/// `DescribeVpcEndpoints` reports for the endpoint of a VPC-hosted server.
fn is_server_plane_cell(service_name: &str) -> bool {
    service_name
        .strip_prefix(&format!("{}.c-", server_endpoint_service()))
        .is_some_and(|cell| !cell.is_empty() && cell.chars().all(|d| d.is_ascii_digit()))
}

/// `VpcEndpointId`'s modelled form: `len 22..22`, pattern `^vpce-[0-9a-f]{17}$`.
fn is_modelled_vpc_endpoint_id(id: &str) -> bool {
    id.len() == 22
        && id.starts_with("vpce-")
        && id[5..].chars().all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase())
}

/// An Amazon EC2 client over the emulator's own in-process callback — the very seam the
/// transfer handlers reach that service over.
pub(crate) fn ec2(emulator: &Emulator) -> aws_sdk_ec2::Client {
    let callback = emulator.callback();
    let config = aws_sdk_ec2::Config::builder()
        .behavior_version(aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(aws_sdk_ec2::config::Region::new(REGION))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    aws_sdk_ec2::Client::from_conf(config)
}

/// One account's network, minted through Amazon EC2's own front door: a VPC and one subnet per
/// entry of [`SUBNET_BLOCKS`], each in a DISTINCT Availability Zone the Region offers — an
/// interface endpoint takes one subnet per zone.
pub(crate) struct Network {
    pub(crate) vpc_id: String,
    pub(crate) subnet_ids: Vec<String>,
}

/// Create [`Network`] in `ec2`, reading the Region's zones out of EC2 rather than naming them.
pub(crate) async fn network(ec2: &aws_sdk_ec2::Client) -> Network {
    let vpc_id = ec2
        .create_vpc()
        .cidr_block(VPC_BLOCK)
        .send()
        .await
        .expect("setup: EC2 must create the VPC the server is hosted in")
        .vpc()
        .and_then(aws_sdk_ec2::types::Vpc::vpc_id)
        .expect("setup: CreateVpc must report the VPC it minted")
        .to_string();
    let zones: Vec<String> = ec2
        .describe_availability_zones()
        .send()
        .await
        .expect("setup: EC2 must report the Region's Availability Zones")
        .availability_zones()
        .iter()
        .filter_map(|zone| zone.zone_name().map(str::to_string))
        .take(SUBNET_BLOCKS.len())
        .collect();
    assert!(
        zones.len() == SUBNET_BLOCKS.len(),
        "setup: the Region must offer {} zones, got {zones:?}",
        SUBNET_BLOCKS.len()
    );
    let mut subnet_ids = Vec::with_capacity(SUBNET_BLOCKS.len());
    for (block, zone) in SUBNET_BLOCKS.iter().zip(&zones) {
        let subnet_id = ec2
            .create_subnet()
            .vpc_id(&vpc_id)
            .cidr_block(*block)
            .availability_zone(zone)
            .send()
            .await
            .expect("setup: EC2 must create the subnet the endpoint interfaces sit in")
            .subnet()
            .and_then(aws_sdk_ec2::types::Subnet::subnet_id)
            .expect("setup: CreateSubnet must report the subnet it minted")
            .to_string();
        subnet_ids.push(subnet_id);
    }
    Network { vpc_id, subnet_ids }
}

/// Create one security group of `vpc_id`, so a row can configure the groups the endpoint's
/// interfaces carry.
async fn security_group(ec2: &aws_sdk_ec2::Client, vpc_id: &str, name: &str) -> String {
    ec2.create_security_group()
        .vpc_id(vpc_id)
        .group_name(name)
        .description("the security groups of a Transfer Family server endpoint")
        .send()
        .await
        .expect("setup: EC2 must create the security group the server names")
        .group_id()
        .expect("setup: CreateSecurityGroup must report the group it minted")
        .to_string()
}

/// The `EndpointDetails` a description of `server_id` reports, or null when it reports none.
async fn described_endpoint_details(emulator: &Emulator, case: &str, server_id: &str) -> Value {
    let answer = emulator
        .call("DescribeServer", json!({"ServerId": server_id}))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected DescribeServer 200, got {} with body {}",
        answer.status, answer.body
    );
    member_of(answer.get("Server"), "EndpointDetails").clone()
}

/// The `VpcEndpointId` a description of `server_id` reports, or `None` when it reports none.
async fn described_vpc_endpoint_id(
    emulator: &Emulator,
    case: &str,
    server_id: &str,
) -> Option<String> {
    let details = described_endpoint_details(emulator, case, server_id).await;
    member_of(&details, "VpcEndpointId")
        .as_str()
        .map(str::to_string)
}

/// The endpoint Amazon EC2 holds under `vpc_endpoint_id`, or `None` when it holds none.
///
/// Asked as a FILTER over the endpoints the account holds rather than by id, so an id EC2 holds
/// no endpoint for is an absent row instead of a failure of the call — which is what a case
/// about a deleted endpoint has to be able to see.
async fn held_endpoint(ec2: &aws_sdk_ec2::Client, vpc_endpoint_id: &str) -> Option<VpcEndpoint> {
    let filter = Filter::builder()
        .name("vpc-endpoint-id")
        .values(vpc_endpoint_id)
        .build();
    ec2.describe_vpc_endpoints()
        .filters(filter)
        .send()
        .await
        .expect("EC2 must answer DescribeVpcEndpoints")
        .vpc_endpoints
        .unwrap_or_default()
        .into_iter()
        .next()
}

/// Assert the endpoint EC2 holds under `vpc_endpoint_id` is the one a server placed in
/// `network`'s VPC and `subnet_ids` is reached through, carrying `group_ids`.
async fn assert_endpoint_placed(
    ec2: &aws_sdk_ec2::Client,
    case: &str,
    vpc_endpoint_id: &str,
    vpc_id: &str,
    subnet_ids: &[String],
    group_ids: &[String],
) {
    let endpoint = held_endpoint(ec2, vpc_endpoint_id)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: EC2 must hold an endpoint {vpc_endpoint_id}"));
    let placed_vpc = endpoint.vpc_id().unwrap_or_default();
    assert_eq!(
        placed_vpc, vpc_id,
        "case {case:?}: expected the endpoint in VPC {vpc_id}, got {placed_vpc:?}"
    );
    let mut placed_subnets: Vec<String> = endpoint.subnet_ids().to_vec();
    placed_subnets.sort();
    let mut expected_subnets: Vec<String> = subnet_ids.to_vec();
    expected_subnets.sort();
    assert_eq!(
        placed_subnets, expected_subnets,
        "case {case:?}: expected the endpoint in the subnets {expected_subnets:?}, got \
         {placed_subnets:?}"
    );
    let service_name = endpoint.service_name().unwrap_or_default();
    assert!(
        is_server_plane_cell(service_name),
        "case {case:?}: expected the endpoint to a cell of {:?}, got {service_name:?}",
        server_endpoint_service()
    );
    let endpoint_type = endpoint
        .vpc_endpoint_type()
        .map(|kind| kind.as_str().to_string())
        .unwrap_or_default();
    assert_eq!(
        endpoint_type, "Interface",
        "case {case:?}: expected an Interface endpoint, got {endpoint_type:?}"
    );
    if !group_ids.is_empty() {
        let mut carried: Vec<String> = endpoint
            .groups()
            .iter()
            .filter_map(|group| group.group_id().map(str::to_string))
            .collect();
        carried.sort();
        let mut expected = group_ids.to_vec();
        expected.sort();
        assert_eq!(
            carried, expected,
            "case {case:?}: expected the endpoint to carry the groups {expected:?}, got \
             {carried:?}"
        );
    }
}

/// One row of the class: the server a case creates, and what the endpoint it is reached
/// through has to be.
struct Row {
    case: &'static str,
    /// The `CreateServer` request, which is what decides whether an endpoint is placed.
    request: Value,
    /// The subnets the placed endpoint has to sit in — empty for a server none is placed for.
    subnet_ids: Vec<String>,
    /// The security groups it has to carry, where the configuration names any.
    group_ids: Vec<String>,
    /// The id the server has to report when the endpoint is not one this service placed.
    callers_id: Option<String>,
}

/// RULE: every server hosted in the caller's VPC reports the id of the endpoint the service
/// placed there, and Amazon EC2 resolves that id to an interface endpoint in the VPC and
/// subnets the create named; a server hosted anywhere else reports no id of this service's
/// making.
#[tokio::test]
async fn a_vpc_hosted_server_reports_the_endpoint_the_service_placed_for_it() {
    let emulator = Emulator::with_ec2();
    let ec2 = ec2(&emulator);
    let net = network(&ec2).await;
    let group_id = security_group(&ec2, &net.vpc_id, "transfer-server-endpoint").await;

    // An endpoint of the CALLER's own, so the `VPC_ENDPOINT` row names an id this service did
    // not place — the one case where the reported id is the caller's.
    let callers_endpoint = ec2
        .create_vpc_endpoint()
        .vpc_id(&net.vpc_id)
        .vpc_endpoint_type(aws_sdk_ec2::types::VpcEndpointType::Interface)
        .service_name(server_endpoint_service())
        .private_dns_enabled(false)
        .send()
        .await
        .expect("setup: EC2 must create the caller's own endpoint")
        .vpc_endpoint()
        .and_then(VpcEndpoint::vpc_endpoint_id)
        .expect("setup: CreateVpcEndpoint must report the endpoint it minted")
        .to_string();

    // Each row: the request a case creates its server from, and what the endpoint it is
    // reached through has to be.
    let rows: Vec<Row> = vec![
        Row {
            case: "an AS2 server in one subnet, the form the endpoint contract is documented \
                   for",
            request: json!({
                "Protocols": ["AS2"],
                "ProtocolDetails": {"As2Transports": ["HTTP"]},
                "Domain": "S3",
                "EndpointType": "VPC",
                "EndpointDetails": {
                    "VpcId": &net.vpc_id,
                    "SubnetIds": [&net.subnet_ids[0]],
                },
            }),
            subnet_ids: vec![net.subnet_ids[0].clone()],
            group_ids: Vec::new(),
            callers_id: None,
        },
        Row {
            case: "an SFTP server in two subnets: one interface per Availability Zone",
            request: json!({
                "Protocols": ["SFTP"],
                "EndpointType": "VPC",
                "EndpointDetails": {
                    "VpcId": &net.vpc_id,
                    "SubnetIds": [&net.subnet_ids[0], &net.subnet_ids[1]],
                },
            }),
            subnet_ids: net.subnet_ids.clone(),
            group_ids: Vec::new(),
            callers_id: None,
        },
        Row {
            case: "a server whose configuration names the security groups of its endpoint",
            request: json!({
                "Protocols": ["SFTP"],
                "EndpointType": "VPC",
                "EndpointDetails": {
                    "VpcId": &net.vpc_id,
                    "SubnetIds": [&net.subnet_ids[1]],
                    "SecurityGroupIds": [&group_id],
                },
            }),
            subnet_ids: vec![net.subnet_ids[1].clone()],
            group_ids: vec![group_id.clone()],
            callers_id: None,
        },
        Row {
            case: "a PUBLIC server: reached over the internet, so no endpoint is placed",
            request: json!({"Protocols": ["SFTP"], "EndpointType": "PUBLIC"}),
            subnet_ids: Vec::new(),
            group_ids: Vec::new(),
            callers_id: None,
        },
        Row {
            case: "a server with no EndpointType at all: PUBLIC is the documented default",
            request: json!({"Protocols": ["SFTP"]}),
            subnet_ids: Vec::new(),
            group_ids: Vec::new(),
            callers_id: None,
        },
        Row {
            case: "a VPC_ENDPOINT server: the endpoint is the caller's, and its id is reported \
                   back",
            request: json!({
                "Protocols": ["SFTP"],
                "EndpointType": "VPC_ENDPOINT",
                "EndpointDetails": {"VpcEndpointId": &callers_endpoint},
            }),
            subnet_ids: Vec::new(),
            group_ids: Vec::new(),
            callers_id: Some(callers_endpoint.clone()),
        },
    ];

    for row in rows {
        let Row {
            case,
            request,
            subnet_ids,
            group_ids,
            callers_id,
        } = row;
        let hosted_in_vpc = request.get("EndpointType").and_then(Value::as_str) == Some("VPC");
        let server_id = emulator.create_server(request).await;
        let reported = described_vpc_endpoint_id(&emulator, case, &server_id).await;

        if let Some(expected) = callers_id {
            assert_eq!(
                reported.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the caller's own endpoint id reported back, got \
                 {reported:?}"
            );
            continue;
        }
        if !hosted_in_vpc {
            assert_eq!(
                reported, None,
                "case {case:?}: expected no VpcEndpointId at all, got {reported:?}"
            );
            continue;
        }

        let endpoint_id = reported.unwrap_or_else(|| {
            panic!("case {case:?}: expected a VpcEndpointId for the VPC-hosted server")
        });
        assert!(
            is_modelled_vpc_endpoint_id(&endpoint_id),
            "case {case:?}: expected a modelled VpcEndpointId, got {endpoint_id:?}"
        );
        assert_endpoint_placed(
            &ec2,
            case,
            &endpoint_id,
            &net.vpc_id,
            &subnet_ids,
            &group_ids,
        )
        .await;

        // The other half of the documented sentence: the groups are the ENDPOINT's, so a
        // description of the server reports none of them whatever the create named.
        let details = described_endpoint_details(&emulator, case, &server_id).await;
        assert_eq!(
            member_of(&details, "SecurityGroupIds"),
            &Value::Null,
            "case {case:?}: expected DescribeServer to populate no SecurityGroupIds, got \
             {details}"
        );
    }
}

/// RULE (the same one, over the server's whole life): the endpoint is the server's for as long
/// as the server is hosted in the VPC — an update of its endpoint settings reports the same id,
/// and the endpoint is gone from EC2 once the server that was reached through it is deleted.
#[tokio::test]
async fn the_endpoint_lives_exactly_as_long_as_the_vpc_hosted_server() {
    let case = "a VPC-hosted server updated and then deleted";
    let emulator = Emulator::with_ec2();
    let ec2 = ec2(&emulator);
    let net = network(&ec2).await;
    let group_id = security_group(&ec2, &net.vpc_id, "transfer-server-endpoint").await;

    let server_id = emulator
        .create_server(json!({
            "Protocols": ["SFTP"],
            "EndpointType": "VPC",
            "EndpointDetails": {
                "VpcId": &net.vpc_id,
                "SubnetIds": [&net.subnet_ids[0]],
            },
        }))
        .await;
    let placed = described_vpc_endpoint_id(&emulator, case, &server_id)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the create must report a VpcEndpointId"));

    // The id is the server's own property, not a value a read settles: it is still reported
    // once the start the clock owed has come due and the server serves.
    let state = poll_until(case, "the server's State", || async {
        let details = emulator
            .call("DescribeServer", json!({"ServerId": &server_id}))
            .await;
        let reported = member_of(details.get("Server"), "State").clone();
        (reported == json!("ONLINE"), reported)
    })
    .await;
    assert_eq!(
        state,
        json!("ONLINE"),
        "case {case:?}: expected the server to reach ONLINE, got {state}"
    );
    let after_start = described_vpc_endpoint_id(&emulator, case, &server_id).await;
    assert_eq!(
        after_start.as_deref(),
        Some(placed.as_str()),
        "case {case:?}: expected the ONLINE server to report the same endpoint, got \
         {after_start:?}"
    );

    // An update of the server's endpoint settings is applied TO the endpoint the service is
    // already holding for it: the server reports the SAME id, and the endpoint EC2 holds
    // carries the placement and the groups the server is now configured with.
    let updated = emulator
        .call(
            "UpdateServer",
            json!({
                "ServerId": &server_id,
                "EndpointDetails": {
                    "VpcId": &net.vpc_id,
                    "SubnetIds": [&net.subnet_ids[0], &net.subnet_ids[1]],
                    "SecurityGroupIds": [&group_id],
                },
            }),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: expected UpdateServer 200, got {} with body {}",
        updated.status, updated.body
    );
    let after_update = described_vpc_endpoint_id(&emulator, case, &server_id).await;
    assert_eq!(
        after_update.as_deref(),
        Some(placed.as_str()),
        "case {case:?}: expected the updated server to report the endpoint it had, got \
         {after_update:?}"
    );
    assert_endpoint_placed(
        &ec2,
        case,
        &placed,
        &net.vpc_id,
        &net.subnet_ids,
        std::slice::from_ref(&group_id),
    )
    .await;

    // And the endpoint does not outlive the server it carried the traffic of.
    let deleted = emulator
        .call("DeleteServer", json!({"ServerId": &server_id}))
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected DeleteServer 200, got {} with body {}",
        deleted.status, deleted.body
    );
    let left = held_endpoint(&ec2, &placed).await;
    assert!(
        left.is_none(),
        "case {case:?}: expected EC2 to hold no endpoint {placed} once the server is gone, \
         got {left:?}"
    );
}

/// RULE (the same one, through `UpdateServer`): what decides whether a server has an endpoint
/// placed for it is where it is HOSTED, not which write hosted it there — so an update that
/// moves a server into the caller's VPC places the endpoint and reports its id, and an update
/// that takes it back out reports none and leaves no endpoint behind.
#[tokio::test]
async fn an_update_that_moves_a_server_into_a_vpc_places_the_endpoint() {
    let case = "a PUBLIC server moved into the VPC and back out";
    let emulator = Emulator::with_ec2();
    let ec2 = ec2(&emulator);
    let net = network(&ec2).await;

    let server_id = emulator
        .create_server(json!({"Protocols": ["SFTP"], "EndpointType": "PUBLIC"}))
        .await;
    let before = described_vpc_endpoint_id(&emulator, case, &server_id).await;
    assert_eq!(
        before, None,
        "case {case:?}: expected the PUBLIC server to report no VpcEndpointId, got {before:?}"
    );

    let moved_in = emulator
        .call(
            "UpdateServer",
            json!({
                "ServerId": &server_id,
                "EndpointType": "VPC",
                "EndpointDetails": {
                    "VpcId": &net.vpc_id,
                    "SubnetIds": [&net.subnet_ids[0]],
                },
            }),
        )
        .await;
    assert_eq!(
        moved_in.status, 200,
        "case {case:?}: expected UpdateServer 200, got {} with body {}",
        moved_in.status, moved_in.body
    );
    let placed = described_vpc_endpoint_id(&emulator, case, &server_id)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the update must report a VpcEndpointId"));
    assert!(
        is_modelled_vpc_endpoint_id(&placed),
        "case {case:?}: expected a modelled VpcEndpointId, got {placed:?}"
    );
    assert_endpoint_placed(
        &ec2,
        case,
        &placed,
        &net.vpc_id,
        &[net.subnet_ids[0].clone()],
        &[],
    )
    .await;

    // Back out of the VPC: the server is reached over the internet again, so it reports no
    // endpoint and the one it was reached through is given up.
    let moved_out = emulator
        .call(
            "UpdateServer",
            json!({
                "ServerId": &server_id,
                "EndpointType": "PUBLIC",
                "EndpointDetails": {},
            }),
        )
        .await;
    assert_eq!(
        moved_out.status, 200,
        "case {case:?}: expected UpdateServer 200, got {} with body {}",
        moved_out.status, moved_out.body
    );
    let after = described_vpc_endpoint_id(&emulator, case, &server_id).await;
    assert_eq!(
        after, None,
        "case {case:?}: expected the PUBLIC server to report no VpcEndpointId, got {after:?}"
    );
    let left = held_endpoint(&ec2, &placed).await;
    assert!(
        left.is_none(),
        "case {case:?}: expected EC2 to hold no endpoint {placed} once the server left the \
         VPC, got {left:?}"
    );
}
