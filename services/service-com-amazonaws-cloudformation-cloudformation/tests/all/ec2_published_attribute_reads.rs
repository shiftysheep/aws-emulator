// SPDX-License-Identifier: CC0-1.0

//! The `Fn::GetAtt` attributes the Amazon EC2 VPC, subnet and network-interface types publish,
//! read end to end over the awsQuery wire by a stack's outputs.
//!
//! RULE: every attribute a resource type publishes is published for a resource the stack
//! created, from the OWNING SERVICE's own view of that resource — so a template reading one
//! resolves to the value Amazon EC2 reports rather than failing the deployment as a read of an
//! attribute nothing publishes; an attribute whose value is a LIST resolves to that whole list,
//! which is the EMPTY list where the resource has no entries. The one read that cannot resolve
//! is of a property the type's schema marks WRITE-ONLY, which CloudFormation refuses in its own
//! sentence for that.
//!
//! Why a client cares: an ordinary networking template exports a subnet's `AvailabilityZoneId`,
//! a VPC's default security group or an ENI's primary private address, and a read of one that
//! nothing publishes fails the resource that reads it and rolls the whole stack back.
//!
//! Every value asserted is compared against what Amazon EC2 itself reports for the resource —
//! `DescribeVpcs`, `DescribeSubnets`, `DescribeNetworkAcls`, `DescribeSecurityGroups` and
//! `DescribeNetworkInterfaces` — never against a literal of this suite's, so nothing here is
//! pinned to a value one run happened to mint.
//!
//! Nothing here waits out a span: each stack is polled to its terminal status.

use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, ec2, member, output_value, router, settled_stack, stack_event_members,
    xml_blocks, xml_text, xml_texts,
};

/// The networking stack whose outputs read every attribute the VPC and the subnet publish.
///
/// The VPC is IPv4-only, which is the case the IPv6 attribute's EMPTY list is about.
const NETWORK_TEMPLATE: &str = concat!(
    "Resources:\n",
    "  Net:\n",
    "    Type: AWS::EC2::VPC\n",
    "    Properties:\n",
    "      CidrBlock: 10.70.0.0/16\n",
    "  Tier:\n",
    "    Type: AWS::EC2::Subnet\n",
    "    Properties:\n",
    "      VpcId: !Ref Net\n",
    "      CidrBlock: 10.70.1.0/24\n",
    "      AvailabilityZone: us-east-1a\n",
    "Outputs:\n",
    "  VpcId:\n",
    "    Value: !GetAtt Net.VpcId\n",
    "  VpcCidrBlock:\n",
    "    Value: !GetAtt Net.CidrBlock\n",
    "  VpcCidrBlockAssociations:\n",
    "    Value: !GetAtt Net.CidrBlockAssociations\n",
    "  VpcIpv6CidrBlocks:\n",
    "    Value: !GetAtt Net.Ipv6CidrBlocks\n",
    "  VpcDefaultNetworkAcl:\n",
    "    Value: !GetAtt Net.DefaultNetworkAcl\n",
    "  VpcDefaultSecurityGroup:\n",
    "    Value: !GetAtt Net.DefaultSecurityGroup\n",
    "  SubnetId:\n",
    "    Value: !GetAtt Tier.SubnetId\n",
    "  SubnetCidrBlock:\n",
    "    Value: !GetAtt Tier.CidrBlock\n",
    "  SubnetAvailabilityZone:\n",
    "    Value: !GetAtt Tier.AvailabilityZone\n",
    "  SubnetAvailabilityZoneId:\n",
    "    Value: !GetAtt Tier.AvailabilityZoneId\n",
    "  SubnetNetworkAclAssociationId:\n",
    "    Value: !GetAtt Tier.NetworkAclAssociationId\n",
    "  SubnetVpcId:\n",
    "    Value: !GetAtt Tier.VpcId\n",
);

/// The same estate with an elastic network interface on the subnet, whose two address
/// attributes the outputs read — one of them a LIST with more than one entry, which is what
/// `SecondaryPrivateIpAddressCount` asks Amazon EC2 for.
const INTERFACE_TEMPLATE: &str = concat!(
    "Resources:\n",
    "  Net:\n",
    "    Type: AWS::EC2::VPC\n",
    "    Properties:\n",
    "      CidrBlock: 10.71.0.0/16\n",
    "  Tier:\n",
    "    Type: AWS::EC2::Subnet\n",
    "    Properties:\n",
    "      VpcId: !Ref Net\n",
    "      CidrBlock: 10.71.1.0/24\n",
    "      AvailabilityZone: us-east-1a\n",
    "  Eni:\n",
    "    Type: AWS::EC2::NetworkInterface\n",
    "    Properties:\n",
    "      SubnetId: !Ref Tier\n",
    "      Description: the interface whose addresses the outputs read\n",
    "      SecondaryPrivateIpAddressCount: 2\n",
    "Outputs:\n",
    "  PrimaryPrivateIpAddress:\n",
    "    Value: !GetAtt Eni.PrimaryPrivateIpAddress\n",
    "  SecondaryPrivateIpAddresses:\n",
    "    Value: !GetAtt Eni.SecondaryPrivateIpAddresses\n",
    "  FirstSecondaryAddress:\n",
    "    Value: !Select [0, !GetAtt Eni.SecondaryPrivateIpAddresses]\n",
    "  InterfaceId:\n",
    "    Value: !GetAtt Eni.Id\n",
);

/// A stack whose output reads the one property of `AWS::EC2::Subnet` the type's schema marks
/// WRITE-ONLY: the IPv6 blocks a declaration asks the subnet to be associated with, which no
/// read of a subnet answers.
const WRITE_ONLY_READ_TEMPLATE: &str = concat!(
    "Resources:\n",
    "  Net:\n",
    "    Type: AWS::EC2::VPC\n",
    "    Properties:\n",
    "      CidrBlock: 10.72.0.0/16\n",
    "  Tier:\n",
    "    Type: AWS::EC2::Subnet\n",
    "    Properties:\n",
    "      VpcId: !Ref Net\n",
    "      CidrBlock: 10.72.1.0/24\n",
    "      AvailabilityZone: us-east-1a\n",
    "Outputs:\n",
    "  SubnetIpv6CidrBlocks:\n",
    "    Value: !GetAtt Tier.Ipv6CidrBlocks\n",
);

/// What CloudFormation reports for a read of a property the schema HAS and marks write-only,
/// with the stack's own rollback note after it.
const WRITE_ONLY_REASON: &str =
    "Attribute 'Ipv6CidrBlocks' does not exist. Rollback requested by user.";

/// The `PhysicalResourceId` the stack reports for one of its resources — the identifier the
/// owning service minted, which every read below is made with.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, body) = call(
        router,
        "DescribeStackResources",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResources({stack}, {logical_id}) must answer 200, got \
         {status} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// One Amazon EC2 describe, asserted to have answered.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = ec2(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must answer 200, got {status} {body}"
    );
    body
}

/// Every entry of one member of a reported record's own `<set>`, read inside that set so a
/// list elsewhere in the same answer is not folded into it.
fn set_members(document: &str, set: &str, member: &str) -> Vec<String> {
    xml_blocks(document, set)
        .first()
        .map(|entries| {
            xml_blocks(entries, "item")
                .iter()
                .filter_map(|entry| xml_text(entry, member))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_vpc_and_a_subnet_publish_what_amazon_ec2_reports_for_them() {
    let case = "an IPv4-only VPC and one subnet of it";
    let stack = "ec2-published-attributes-network";
    let router = router();
    let (status, body) = create_stack(&router, stack, NETWORK_TEMPLATE, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {settled}"
    );

    // What Amazon EC2 really holds for the two resources, read by the ids the stack published.
    let vpc_id = physical_id(&router, case, stack, "Net").await;
    let subnet_id = physical_id(&router, case, stack, "Tier").await;
    let vpc = described(&router, case, "DescribeVpcs", &[("VpcId.1", &vpc_id)]).await;
    let subnet = described(
        &router,
        case,
        "DescribeSubnets",
        &[("SubnetId.1", &subnet_id)],
    )
    .await;
    let acls = described(
        &router,
        case,
        "DescribeNetworkAcls",
        &[
            ("Filter.1.Name", "association.subnet-id"),
            ("Filter.1.Value.1", &subnet_id),
        ],
    )
    .await;
    let groups = described(
        &router,
        case,
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "vpc-id"),
            ("Filter.1.Value.1", &vpc_id),
            ("Filter.2.Name", "group-name"),
            ("Filter.2.Value.1", "default"),
        ],
    )
    .await;

    // The IPv4 block associations EC2 keeps for the VPC, which is more than nothing: the
    // primary block is one of them, so the list attribute really carries a value.
    let associations = set_members(&vpc, "cidrBlockAssociationSet", "associationId");
    assert!(
        !associations.is_empty(),
        "case {case:?}: expected Amazon EC2 to report an IPv4 block association for the VPC, got \
         {vpc}"
    );
    // ...and no IPv6 association at all, which is what the EMPTY list is about.
    let ipv6_blocks = set_members(&vpc, "ipv6CidrBlockAssociationSet", "ipv6CidrBlock");
    assert!(
        ipv6_blocks.is_empty(),
        "case {case:?}: expected an IPv4-only VPC to have no IPv6 block, got {vpc}"
    );
    let association_id = xml_texts(&acls, "networkAclAssociationId")
        .into_iter()
        .next()
        .unwrap_or_default();
    assert!(
        !association_id.is_empty(),
        "case {case:?}: expected Amazon EC2 to associate the subnet with a network ACL, got \
         {acls}"
    );

    // (the output, the value Amazon EC2 reports for it) — every attribute the two types
    // publish, each asserted against that service's own view of the resource.
    let expected: &[(&str, String)] = &[
        ("VpcId", vpc_id.clone()),
        (
            "VpcCidrBlock",
            xml_text(&vpc, "cidrBlock").unwrap_or_default(),
        ),
        ("VpcCidrBlockAssociations", associations.join(",")),
        // The list with no entries: an attribute the VPC HAS, whose value is empty.
        ("VpcIpv6CidrBlocks", String::new()),
        (
            "VpcDefaultNetworkAcl",
            xml_text(&acls, "networkAclId").unwrap_or_default(),
        ),
        (
            "VpcDefaultSecurityGroup",
            xml_text(&groups, "groupId").unwrap_or_default(),
        ),
        ("SubnetId", subnet_id.clone()),
        (
            "SubnetCidrBlock",
            xml_text(&subnet, "cidrBlock").unwrap_or_default(),
        ),
        (
            "SubnetAvailabilityZone",
            xml_text(&subnet, "availabilityZone").unwrap_or_default(),
        ),
        (
            "SubnetAvailabilityZoneId",
            xml_text(&subnet, "availabilityZoneId").unwrap_or_default(),
        ),
        ("SubnetNetworkAclAssociationId", association_id),
        ("SubnetVpcId", vpc_id.clone()),
    ];
    for (key, value) in expected {
        let published = output_value(&settled, key);
        assert_eq!(
            published.as_deref(),
            Some(value.as_str()),
            "case {case:?}: expected the {key} output to carry what Amazon EC2 reports \
             ({value:?}), got {published:?}"
        );
    }
    // Every one of them resolved to something but the empty IPv6 list, which is the one value
    // that is empty because the VPC really has no entry.
    for (key, value) in expected {
        assert_eq!(
            value.is_empty(),
            *key == "VpcIpv6CidrBlocks",
            "case {case:?}: expected only the IPv6 list to be empty, got {key} = {value:?}"
        );
    }
}

#[tokio::test]
async fn an_interface_publishes_the_addresses_amazon_ec2_gave_it() {
    let case = "an interface with two secondary private addresses";
    let stack = "ec2-published-attributes-interface";
    let router = router();
    let (status, body) = create_stack(&router, stack, INTERFACE_TEMPLATE, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {settled}"
    );

    let interface_id = physical_id(&router, case, stack, "Eni").await;
    let reported = described(
        &router,
        case,
        "DescribeNetworkInterfaces",
        &[("NetworkInterfaceId.1", &interface_id)],
    )
    .await;
    // The addresses that service holds for the interface: the primary one it reports as the
    // interface's own member, and every other entry of its address list.
    let primary = xml_text(&reported, "privateIpAddress").unwrap_or_default();
    let secondary: Vec<String> = xml_blocks(&reported, "privateIpAddressesSet")
        .first()
        .map(|entries| {
            xml_blocks(entries, "item")
                .iter()
                .filter(|entry| xml_text(entry, "primary").as_deref() != Some("true"))
                .filter_map(|entry| xml_text(entry, "privateIpAddress"))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        secondary.len(),
        2,
        "case {case:?}: expected the two secondary addresses the declaration asked for, got \
         {reported}"
    );

    assert_eq!(
        output_value(&settled, "InterfaceId").as_deref(),
        Some(interface_id.as_str()),
        "case {case:?}: expected the Id read to resolve to the id EC2 assigned, got {settled}"
    );
    assert_eq!(
        output_value(&settled, "PrimaryPrivateIpAddress").as_deref(),
        Some(primary.as_str()),
        "case {case:?}: expected the primary address EC2 reports ({primary:?}), got {settled}"
    );
    assert_eq!(
        output_value(&settled, "SecondaryPrivateIpAddresses").as_deref(),
        Some(secondary.join(",").as_str()),
        "case {case:?}: expected the secondary addresses EC2 reports ({secondary:?}), got \
         {settled}"
    );
    // ...and the list reads element by element, which is what `Fn::Select` is documented to do
    // with an attribute that returns a list.
    assert_eq!(
        output_value(&settled, "FirstSecondaryAddress").as_deref(),
        secondary.first().map(String::as_str),
        "case {case:?}: expected the first secondary address {:?}, got {settled}",
        secondary.first()
    );
}

#[tokio::test]
async fn a_read_of_a_write_only_property_fails_the_deployment() {
    let case = "an output reading a subnet's write-only Ipv6CidrBlocks";
    let stack = "ec2-published-attributes-write-only";
    let router = router();
    let (status, body) = create_stack(&router, stack, WRITE_ONLY_READ_TEMPLATE, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the deployment to be rolled back, got {settled}"
    );
    let reasons: Vec<String> = stack_event_members(&router, case, stack)
        .await
        .iter()
        .filter_map(|event| xml_text(event, "ResourceStatusReason"))
        .collect();
    assert!(
        reasons.iter().any(|carried| carried == WRITE_ONLY_REASON),
        "case {case:?}: expected the write-only attribute reason {WRITE_ONLY_REASON:?} on the \
         event stream, got {reasons:?}"
    );
}
