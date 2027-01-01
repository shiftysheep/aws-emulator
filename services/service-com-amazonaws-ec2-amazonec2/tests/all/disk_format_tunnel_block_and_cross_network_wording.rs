// SPDX-License-Identifier: CC0-1.0

//! The SENTENCES EC2 refuses three parameter classes with, driven over the wire the service
//! actually speaks (`ec2Query`, README.md / OPERATIONS.md "Wire protocol").
//!
//! A refusal's text is part of the contract: a caller branches on the code and reads the rule
//! out of the message. Each rule below is one refusal CLASS, and each table's rows differ along
//! what that class generalises over, so the rule is asserted rather than the one request that
//! exposed it:
//!
//! * A DISK IMAGE FORMAT A VM IMPORT OR EXPORT CANNOT READ is refused by VM Import/Export under
//!   `InvalidParameter`: an IMPORT states the parameter it could not read, in that surface's own
//!   `Parameter <parameter> (<VALUE>) has an invalid format.`, and the EXPORT states that the
//!   format provided is not one it writes and lists the ones it does.
//! * AN INSIDE TUNNEL BLOCK OUTSIDE WHAT ITS MEMBER ADMITS is refused by EC2's request-parameter
//!   layer with the value the request sent and the member that carried it, named as the API
//!   declares it, and NOTHING of the constraint it failed — whichever way the block failed it,
//!   for either address family, on the create of a connection and on the modify of a tunnel.
//! * A SECURITY GROUP RULE THE GROUP ALREADY HOLDS is refused `InvalidPermission.Duplicate`
//!   naming the rule as the request described it, where a protocol the model gives no name for
//!   is named by its NUMBER under the label `protocol:` — and, that protocol carrying no port
//!   range at all, a second grant from the same peer is the same rule however it spells its
//!   ports.
//! * A RESOURCE OF ANOTHER VPC NAMED BY A VPC ENDPOINT is refused `InvalidParameter` with
//!   `<resource-id> is not in <vpc-id>`, by the create of an endpoint and by the modify that
//!   would add such a table to one.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for: the Region the gateway endpoint service below is
/// published in, so one Region serves the whole suite.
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
// A disk image format the call cannot read
// ---------------------------------------------------------------------------

/// The sentence VM Import/Export words for a parameter whose value it cannot read, written out
/// here rather than imported, so the suite pins the WIRE text a client reads: the value is
/// quoted back UPPER-CASED, which is the form that surface reads these values in.
fn unreadable_parameter(parameter: &str, value: &str) -> String {
    format!(
        "Parameter {parameter} ({}) has an invalid format.",
        value.to_uppercase()
    )
}

/// The sentence the EXPORT of an image words for a format it does not write: entirely fixed, it
/// names no value of the request at all and lists the formats it does write in lower case.
const EXPORT_FORMAT_SENTENCE: &str =
    "The disk image format provided is invalid. Valid values are [vmdk, vhd, raw].";

/// THE RULE: a disk image format outside the set a call reads is refused `InvalidParameter` in
/// that surface's own sentence — the IMPORT naming the parameter it could not read and the
/// EXPORT naming the formats it writes — and a format the call DOES read is read past, however
/// it is spelled.
///
/// The rows differ along what the rule generalises over: a format of no VM disk image at all
/// and two that only a WHOLE-MACHINE import takes (so the set is the call's own and not the
/// model's widest), each spelled in more than one case, and every format the call does read.
#[tokio::test]
async fn a_disk_image_format_a_call_cannot_read_is_refused_in_that_surfaces_sentence() {
    let (router, _engine) = super::ec2_query::emulator();

    // The formats a BARE-DISK import reads: "Valid values: VHD | VMDK | RAW"
    // (`SnapshotDiskContainer$Format`), which is `IMPORT_SNAPSHOT_DISK_IMAGE_FORMATS`.
    let import = |format: &str| -> Vec<Param> {
        vec![
            param("DiskContainer.Format", format),
            param("DiskContainer.Url", "s3://disk-images/appliance.disk"),
        ]
    };
    // (case, the format as the request spells it)
    let unread: [(&str, &str); 5] = [
        ("a format of no VM disk image at all", "QCOW2"),
        ("that same format in lower case", "qcow2"),
        ("OVA, which only a whole-machine import takes", "OVA"),
        ("VHDX, the other whole-machine format", "vhdx"),
        ("a format that is no word at all", "disk"),
    ];
    for (case, format) in unread {
        let (code, message) = refused(case, &router, "ImportSnapshot", &import(format)).await;
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER,
            "case {case:?}: expected {} from ImportSnapshot, got {code:?}",
            ec2::state::INVALID_PARAMETER
        );
        assert_eq!(
            message,
            unreadable_parameter("disk-image-format", format),
            "case {case:?}: expected VM Import/Export's unreadable-parameter sentence, got \
             {message:?}"
        );
    }
    // Every format the call DOES read is read past — in the catalog's own spelling and in
    // another case, so the refusals above are about the format and not about the spelling.
    for format in ec2::state::IMPORT_SNAPSHOT_DISK_IMAGE_FORMATS {
        for spelled in [format.to_string(), format.to_lowercase()] {
            let case = format!("the published format {spelled}");
            let body = ok(&case, &router, "ImportSnapshot", &import(&spelled)).await;
            let task = member(&case, &body, "importTaskId");
            assert!(
                task.starts_with(ec2::state::IMPORT_SNAPSHOT_TASK_ID_PREFIX_WITH_HYPHEN),
                "case {case:?}: expected an import task id, got {task:?}"
            );
        }
    }

    // The EXPORT of an image states the formats it writes instead. Its own catalog is the
    // modelled `DiskImageFormat` enum (`DISK_IMAGE_FORMAT_VALUES`), so a value outside it names
    // no format this call writes.
    let export = |format: &str| -> Vec<Param> {
        vec![
            param("ImageId", "ami-00000000000000000"),
            param("DiskImageFormat", format),
            param("S3ExportLocation.S3Bucket", "exports"),
            param("RoleName", "vmimport"),
        ]
    };
    for (case, format) in [
        ("an export in a format of no VM disk image", "QCOW2"),
        ("an export in a whole-machine-only format", "VHDX"),
    ] {
        let (code, message) = refused(case, &router, "ExportImage", &export(format)).await;
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER,
            "case {case:?}: expected {} from ExportImage, got {code:?}",
            ec2::state::INVALID_PARAMETER
        );
        assert_eq!(
            message, EXPORT_FORMAT_SENTENCE,
            "case {case:?}: expected the export's own format sentence, got {message:?}"
        );
    }
    // A format the export DOES write is read past: the call is then answered for the image it
    // names, so the format sentence is not what it carries.
    for format in ec2::ops::types::DISK_IMAGE_FORMAT_VALUES {
        let case = format!("an export in the published format {format}");
        let (_, message) = refused(&case, &router, "ExportImage", &export(format)).await;
        assert_ne!(
            message, EXPORT_FORMAT_SENTENCE,
            "case {case:?}: a published format must be read past, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// An inside tunnel block outside what its member admits
// ---------------------------------------------------------------------------

/// The sentence EC2's request-parameter layer words for a value the member that carried it
/// cannot take, CLOSED after the value and the member: it states nothing of the rule the value
/// failed. Written out here rather than imported, so the suite pins the wire text.
fn invalid_value_for(parameter: &str, value: &str) -> String {
    format!("Value ({value}) for parameter {parameter} is invalid.")
}

/// The two devices a Site-to-Site VPN connection runs between, as the account's own.
async fn gateway_pair(case: &str, router: &MultiServiceRouter) -> (String, String) {
    let customer = ok(
        case,
        router,
        "CreateCustomerGateway",
        &[
            param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
            param("IpAddress", "198.51.100.17"),
            param("BgpAsn", "65000"),
        ],
    )
    .await;
    let vpn_gateway = ok(
        case,
        router,
        "CreateVpnGateway",
        &[param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1)],
    )
    .await;
    (
        member(case, &customer, "customerGatewayId"),
        member(case, &vpn_gateway, "vpnGatewayId"),
    )
}

/// One `CreateVpnConnection` request between those two gateways, carrying `extra`.
fn connection(customer_gateway_id: &str, vpn_gateway_id: &str, extra: &[Param]) -> Vec<Param> {
    let mut params = vec![
        param("CustomerGatewayId", customer_gateway_id),
        param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
        param("VpnGatewayId", vpn_gateway_id),
    ];
    params.extend(extra.iter().cloned());
    params
}

/// THE RULE: an inside block a tunnel option names is held to what its member publishes, and a
/// block outside that is refused `InvalidParameterValue` with the value the request sent and the
/// member as the API declares it — `Value (<block>) for parameter TunnelInsideCidr is invalid.`
/// — and nothing else.
///
/// The rows differ along every way a block can be one the member does not admit: a block the
/// member publishes as reserved (two of the seven it lists, including one the issue never
/// cited), a block outside the published range, a block of the wrong size, a value whose host
/// bits are set so it names no block at all, and a value that is not a CIDR block at all —
/// plus the IPv6 member beside it, whose own sentence names its own member. A block the member
/// DOES admit is served, so the sentence is about the value and not about the member.
#[tokio::test]
async fn an_inside_tunnel_block_outside_its_member_names_the_value_and_the_member() {
    let (router, _engine) = super::ec2_query::emulator();
    let (customer_gateway_id, vpn_gateway_id) = gateway_pair("the gateways", &router).await;

    // (case, the block as the request spells it). The reserved blocks come from
    // `VpnTunnelOptionsSpecification$TunnelInsideCidr`'s own list of blocks that are "reserved
    // and cannot be used" (`RESERVED_TUNNEL_INSIDE_CIDRS`).
    let rows: [(&str, &str); 6] = [
        ("the first block the member reserves", "169.254.0.0/30"),
        ("another block the member reserves", "169.254.5.0/30"),
        ("a block outside the published range", "10.0.0.0/30"),
        ("a block of the wrong size", "169.254.8.0/29"),
        ("a value whose host bits are set", "169.254.8.1/30"),
        ("a value that is not a CIDR block", "one sixty nine"),
    ];
    for (case, block) in rows {
        let (code, message) = refused(
            case,
            &router,
            "CreateVpnConnection",
            &connection(
                &customer_gateway_id,
                &vpn_gateway_id,
                &[param("Options.TunnelOptions.1.TunnelInsideCidr", block)],
            ),
        )
        .await;
        assert_eq!(
            code,
            ec2::state::INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {}, got {code:?}",
            ec2::state::INVALID_PARAMETER_VALUE
        );
        assert_eq!(
            message,
            invalid_value_for("TunnelInsideCidr", block),
            "case {case:?}: expected the parameter sentence for the block, got {message:?}"
        );
    }
    // The IPv6 member of the same tunnel: the same sentence, naming its own member.
    let ipv6_block = "2001:db8::/126";
    let (code, message) = refused(
        "an inside IPv6 block outside the local range",
        &router,
        "CreateVpnConnection",
        &connection(
            &customer_gateway_id,
            &vpn_gateway_id,
            &[
                param("Options.TunnelInsideIpVersion", "ipv6"),
                param("Options.TunnelOptions.1.TunnelInsideIpv6Cidr", ipv6_block),
            ],
        ),
    )
    .await;
    assert_eq!(
        code,
        ec2::state::INVALID_PARAMETER_VALUE,
        "an inside IPv6 block outside the local range: expected {}, got {code:?}",
        ec2::state::INVALID_PARAMETER_VALUE
    );
    assert_eq!(
        message,
        invalid_value_for("TunnelInsideIpv6Cidr", ipv6_block),
        "an inside IPv6 block outside the local range: expected the parameter sentence naming \
         that member, got {message:?}"
    );

    // A block the member admits is served — and the MODIFY of that connection's tunnel answers
    // the same sentence for a block it does not.
    let admitted = "169.254.11.0/30";
    let body = ok(
        "an admitted inside block",
        &router,
        "CreateVpnConnection",
        &connection(
            &customer_gateway_id,
            &vpn_gateway_id,
            &[param("Options.TunnelOptions.1.TunnelInsideCidr", admitted)],
        ),
    )
    .await;
    let vpn_connection_id = member("an admitted inside block", &body, "vpnConnectionId");
    let outside_address = elements(&body, "outsideIpAddress")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("the created connection reports no tunnel address: {body}"));
    let reserved = "169.254.169.252/30";
    let (code, message) = refused(
        "a reserved block given to a tunnel that already exists",
        &router,
        "ModifyVpnTunnelOptions",
        &[
            param("VpnConnectionId", &vpn_connection_id),
            param("VpnTunnelOutsideIpAddress", &outside_address),
            param("TunnelOptions.TunnelInsideCidr", reserved),
        ],
    )
    .await;
    assert_eq!(
        code,
        ec2::state::INVALID_PARAMETER_VALUE,
        "a reserved block on the modify: expected {}, got {code:?}",
        ec2::state::INVALID_PARAMETER_VALUE
    );
    assert_eq!(
        message,
        invalid_value_for("TunnelInsideCidr", reserved),
        "a reserved block on the modify: expected the same sentence the create answers, got \
         {message:?}"
    );
}

// ---------------------------------------------------------------------------
// A rule the group already holds, named by its protocol
// ---------------------------------------------------------------------------

/// The sentence a duplicate rule is refused with, around the rule as the request described it.
fn duplicate_rule(descriptor: &str) -> String {
    format!("the specified rule \"{descriptor}\" already exists")
}

/// The form fields of one permission: the protocol, the port range it carries (if any) and the
/// IPv4 range it admits.
fn permission(protocol: &str, ports: Option<(i32, i32)>, cidr: &str) -> Vec<Param> {
    let mut params = vec![
        param("IpPermissions.1.IpProtocol", protocol),
        param("IpPermissions.1.IpRanges.1.CidrIp", cidr),
    ];
    if let Some((from_port, to_port)) = ports {
        params.push(param("IpPermissions.1.FromPort", &from_port.to_string()));
        params.push(param("IpPermissions.1.ToPort", &to_port.to_string()));
    }
    params
}

/// THE RULE: the duplicate refusal names the rule by its peer, its protocol, its port range and
/// its action — and a protocol the model gives NO NAME for ("or number (see Protocol Numbers)",
/// `IpPermission$IpProtocol`) is named by its number under the label `protocol:`, where a named
/// protocol is named by the name alone and every protocol at once is named `ALL`.
///
/// The rows differ along what that generalises over: three protocol NUMBERS the model names
/// none of (47, 50 and 89, none of them the number the issue cited), a named protocol, every
/// protocol at once, and the direction the rule applies in. A numbered protocol carries no port
/// range at all ("regardless of any port range you specify"), so each numbered row grants its
/// rule again under a DIFFERENT range and is still answered as the same rule.
#[tokio::test]
async fn a_duplicate_rule_names_a_numbered_protocol_under_its_label() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc = ok(
        "the network",
        &router,
        "CreateVpc",
        &[param("CidrBlock", "10.40.0.0/16")],
    )
    .await;
    let vpc_id = member("the network", &vpc, "vpcId");

    // (case, protocol, the range the rule is granted with, the range it is granted again with,
    //  the peer, whether the rule is outbound, the rule as the refusal must name it)
    struct Row {
        case: &'static str,
        protocol: &'static str,
        ports: Option<(i32, i32)>,
        again: Option<(i32, i32)>,
        cidr: &'static str,
        egress: bool,
        descriptor: &'static str,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "GRE, a protocol number the model names none of",
            protocol: "47",
            ports: None,
            again: Some((100, 200)),
            cidr: "198.51.100.0/24",
            egress: false,
            descriptor: "peer: 198.51.100.0/24, protocol: 47, ALLOW",
        },
        Row {
            case: "ESP, granted with a range and asked for again without one",
            protocol: "50",
            ports: Some((0, 65_535)),
            again: None,
            cidr: "203.0.113.0/24",
            egress: false,
            descriptor: "peer: 203.0.113.0/24, protocol: 50, ALLOW",
        },
        Row {
            case: "OSPF, outbound",
            protocol: "89",
            ports: None,
            again: Some((1, 1)),
            cidr: "192.0.2.0/24",
            egress: true,
            descriptor: "peer: 192.0.2.0/24, protocol: 89, ALLOW",
        },
        Row {
            case: "TCP, a protocol the model names",
            protocol: "tcp",
            ports: Some((443, 443)),
            again: Some((443, 443)),
            cidr: "198.51.100.128/25",
            egress: false,
            descriptor: "peer: 198.51.100.128/25, TCP, from port: 443, to port: 443, ALLOW",
        },
        Row {
            case: "every protocol at once",
            protocol: "-1",
            ports: None,
            again: None,
            cidr: "10.41.0.0/16",
            egress: false,
            descriptor: "peer: 10.41.0.0/16, ALL, ALLOW",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let group = ok(
            case,
            &router,
            "CreateSecurityGroup",
            &[
                param("GroupName", &format!("protocol-row-{index}")),
                param("GroupDescription", "one rule per protocol token"),
                param("VpcId", &vpc_id),
            ],
        )
        .await;
        let group_id = member(case, &group, "groupId");
        let action = if row.egress {
            "AuthorizeSecurityGroupEgress"
        } else {
            "AuthorizeSecurityGroupIngress"
        };
        let mut granted = vec![param("GroupId", &group_id)];
        granted.extend(permission(row.protocol, row.ports, row.cidr));
        ok(case, &router, action, &granted).await;

        let mut again = vec![param("GroupId", &group_id)];
        again.extend(permission(row.protocol, row.again, row.cidr));
        let (code, message) = refused(case, &router, action, &again).await;
        assert_eq!(
            code,
            ec2::state::INVALID_PERMISSION_DUPLICATE,
            "case {case:?}: expected {}, got {code:?}",
            ec2::state::INVALID_PERMISSION_DUPLICATE
        );
        assert_eq!(
            message,
            duplicate_rule(row.descriptor),
            "case {case:?}: expected the rule to be named {descriptor:?}, got {message:?}",
            descriptor = row.descriptor
        );
    }
}

// ---------------------------------------------------------------------------
// A route table of another VPC named by a VPC endpoint
// ---------------------------------------------------------------------------

/// A gateway endpoint service this Region publishes, which a gateway endpoint reaches through
/// the route tables it is given.
const ENDPOINT_SERVICE: &str = "com.amazonaws.us-east-1.s3";

/// THE RULE: a route table a VPC endpoint request names has to route for the endpoint's own VPC,
/// and one of another VPC is refused `InvalidParameter` with `<route-table-id> is not in
/// <vpc-id>` — the ids of the pair that does not meet and nothing else.
///
/// The rows differ along what that generalises over: the CREATE of an endpoint and the modify
/// that would add such a table to one that already exists. A table of the endpoint's own VPC is
/// accepted on both, so the refusal is about the networks and not about the table.
#[tokio::test]
async fn a_route_table_of_another_vpc_is_refused_as_one_not_in_the_endpoints_vpc() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the endpoint's networks";
    let home = ok(
        case,
        &router,
        "CreateVpc",
        &[param("CidrBlock", "10.50.0.0/16")],
    )
    .await;
    let home_vpc_id = member(case, &home, "vpcId");
    let away = ok(
        case,
        &router,
        "CreateVpc",
        &[param("CidrBlock", "10.51.0.0/16")],
    )
    .await;
    let away_vpc_id = member(case, &away, "vpcId");
    let table_in = |body: &str| member(case, body, "routeTableId");
    let home_table = table_in(
        &ok(
            case,
            &router,
            "CreateRouteTable",
            &[param("VpcId", &home_vpc_id)],
        )
        .await,
    );
    let away_table = table_in(
        &ok(
            case,
            &router,
            "CreateRouteTable",
            &[param("VpcId", &away_vpc_id)],
        )
        .await,
    );

    // The create: a table of the other VPC names a pair that does not meet.
    let create = |table: Option<&str>| -> Vec<Param> {
        let mut params = vec![
            param("VpcId", &home_vpc_id),
            param("ServiceName", ENDPOINT_SERVICE),
            param("VpcEndpointType", ec2::state::VPC_ENDPOINT_TYPE_GATEWAY),
        ];
        if let Some(table) = table {
            params.push(param("RouteTableId.1", table));
        }
        params
    };
    let created_with_away_table = "a gateway endpoint created with the other VPC's route table";
    let (code, message) = refused(
        created_with_away_table,
        &router,
        "CreateVpcEndpoint",
        &create(Some(&away_table)),
    )
    .await;
    assert_eq!(
        code,
        ec2::state::INVALID_PARAMETER,
        "case {created_with_away_table:?}: expected {}, got {code:?}",
        ec2::state::INVALID_PARAMETER
    );
    assert_eq!(
        message,
        format!("{away_table} is not in {home_vpc_id}"),
        "case {created_with_away_table:?}: expected the pair that does not meet, got {message:?}"
    );

    // The same table added to an endpoint that already exists answers the same sentence, and
    // the endpoint's OWN table is added.
    let body = ok(
        "a gateway endpoint of the home VPC",
        &router,
        "CreateVpcEndpoint",
        &create(None),
    )
    .await;
    let endpoint_id = member("a gateway endpoint of the home VPC", &body, "vpcEndpointId");
    let added_away_table = "the other VPC's route table added to that endpoint";
    let (code, message) = refused(
        added_away_table,
        &router,
        "ModifyVpcEndpoint",
        &[
            param("VpcEndpointId", &endpoint_id),
            param("AddRouteTableId.1", &away_table),
        ],
    )
    .await;
    assert_eq!(
        code,
        ec2::state::INVALID_PARAMETER,
        "case {added_away_table:?}: expected {}, got {code:?}",
        ec2::state::INVALID_PARAMETER
    );
    assert_eq!(
        message,
        format!("{away_table} is not in {home_vpc_id}"),
        "case {added_away_table:?}: expected the same sentence the create answers, got {message:?}"
    );
    ok(
        "the endpoint's own route table added to it",
        &router,
        "ModifyVpcEndpoint",
        &[
            param("VpcEndpointId", &endpoint_id),
            param("AddRouteTableId.1", &home_table),
        ],
    )
    .await;
}
