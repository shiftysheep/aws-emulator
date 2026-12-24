// SPDX-License-Identifier: CC0-1.0

//! The shapes of routing and of the VPC edge the routes point at: local gateway route
//! tables and virtual interfaces, managed prefix lists, NAT gateways, network ACLs,
//! placement groups, route servers, route tables and the routes in them.
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the
//! parent re-exports everything declared here, so every path that named one of these
//! still resolves. Split off so no file in this crate runs past the project's length
//! limit.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRoute")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRoute {
    pub destination_cidr_block: Option<String>,
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub r#type: Option<String>,
    pub state: Option<String>,
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub owner_id: Option<String>,
    pub subnet_id: Option<String>,
    pub coip_pool_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub destination_prefix_list_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRouteTable")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRouteTable {
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub local_gateway_id: Option<String>,
    pub outpost_arn: Option<String>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub mode: Option<String>,
    pub state_reason: Option<StateReason>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#StateReason")]
#[derive(Debug, Clone, Default)]
pub struct StateReason {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRouteTableVirtualInterfaceGroupAssociation")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRouteTableVirtualInterfaceGroupAssociation {
    pub local_gateway_route_table_virtual_interface_group_association_id: Option<String>,
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub local_gateway_id: Option<String>,
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayRouteTableVpcAssociation")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayRouteTableVpcAssociation {
    pub local_gateway_route_table_vpc_association_id: Option<String>,
    pub local_gateway_route_table_id: Option<String>,
    pub local_gateway_route_table_arn: Option<String>,
    pub local_gateway_id: Option<String>,
    pub vpc_id: Option<String>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayVirtualInterface")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayVirtualInterface {
    pub local_gateway_virtual_interface_id: Option<String>,
    pub local_gateway_id: Option<String>,
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub local_gateway_virtual_interface_arn: Option<String>,
    pub outpost_lag_id: Option<String>,
    pub vlan: Option<i32>,
    pub local_address: Option<String>,
    pub peer_address: Option<String>,
    pub local_bgp_asn: Option<i32>,
    pub peer_bgp_asn: Option<i32>,
    pub peer_bgp_asn_extended: Option<i64>,
    pub owner_id: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub configuration_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LocalGatewayVirtualInterfaceGroup")]
#[derive(Debug, Clone, Default)]
pub struct LocalGatewayVirtualInterfaceGroup {
    pub local_gateway_virtual_interface_group_id: Option<String>,
    pub local_gateway_virtual_interface_ids: Option<Vec<String>>,
    pub local_gateway_id: Option<String>,
    pub owner_id: Option<String>,
    pub local_bgp_asn: Option<i32>,
    pub local_bgp_asn_extended: Option<i64>,
    pub local_gateway_virtual_interface_group_arn: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub configuration_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AddPrefixListEntry")]
#[derive(Debug, Clone, Default)]
pub struct AddPrefixListEntry {
    pub cidr: String,
    pub description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ManagedPrefixList")]
#[derive(Debug, Clone, Default)]
pub struct ManagedPrefixList {
    pub prefix_list_id: Option<String>,
    pub address_family: Option<String>,
    pub state: Option<String>,
    pub state_message: Option<String>,
    pub prefix_list_arn: Option<String>,
    pub prefix_list_name: Option<String>,
    pub max_entries: Option<i32>,
    pub version: Option<i64>,
    pub tags: Option<Vec<Tag>>,
    pub owner_id: Option<String>,
    pub ipam_prefix_list_resolver_target_id: Option<String>,
    pub ipam_prefix_list_resolver_sync_enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#MetricCategory")]
#[derive(Debug, Clone, Default)]
pub struct MetricCategory {
    pub metric_category_id: Option<String>,
    pub metrics: Option<Vec<String>>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NatGateway")]
#[derive(Debug, Clone, Default)]
pub struct NatGateway {
    pub create_time: Option<::aws_smithy_types::DateTime>,
    pub delete_time: Option<::aws_smithy_types::DateTime>,
    pub failure_code: Option<String>,
    pub failure_message: Option<String>,
    pub nat_gateway_addresses: Option<Vec<NatGatewayAddress>>,
    pub nat_gateway_id: Option<String>,
    pub provisioned_bandwidth: Option<ProvisionedBandwidth>,
    pub state: Option<String>,
    pub subnet_id: Option<String>,
    pub vpc_id: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub connectivity_type: Option<String>,
    pub availability_mode: Option<String>,
    pub auto_scaling_ips: Option<String>,
    pub auto_provision_zones: Option<String>,
    pub attached_appliances: Option<Vec<NatGatewayAttachedAppliance>>,
    pub route_table_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ProvisionedBandwidth")]
#[derive(Debug, Clone, Default)]
pub struct ProvisionedBandwidth {
    pub provision_time: Option<::aws_smithy_types::DateTime>,
    pub provisioned: Option<String>,
    pub request_time: Option<::aws_smithy_types::DateTime>,
    pub requested: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NatGatewayAttachedAppliance")]
#[derive(Debug, Clone, Default)]
pub struct NatGatewayAttachedAppliance {
    pub r#type: Option<String>,
    pub appliance_arn: Option<String>,
    pub vpc_endpoint_id: Option<String>,
    pub attachment_state: Option<String>,
    pub modification_state: Option<String>,
    pub failure_code: Option<String>,
    pub failure_message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NetworkAcl")]
#[derive(Debug, Clone, Default)]
pub struct NetworkAcl {
    pub associations: Option<Vec<NetworkAclAssociation>>,
    pub entries: Option<Vec<NetworkAclEntry>>,
    pub is_default: Option<bool>,
    pub network_acl_id: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub vpc_id: Option<String>,
    pub owner_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NetworkAclAssociation")]
#[derive(Debug, Clone, Default)]
pub struct NetworkAclAssociation {
    pub network_acl_association_id: Option<String>,
    pub network_acl_id: Option<String>,
    pub subnet_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NetworkAclEntry")]
#[derive(Debug, Clone, Default)]
pub struct NetworkAclEntry {
    pub cidr_block: Option<String>,
    pub egress: Option<bool>,
    pub icmp_type_code: Option<IcmpTypeCode>,
    pub ipv6_cidr_block: Option<String>,
    pub port_range: Option<PortRange>,
    pub protocol: Option<String>,
    pub rule_action: Option<String>,
    pub rule_number: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IcmpTypeCode")]
#[derive(Debug, Clone, Default)]
pub struct IcmpTypeCode {
    pub code: Option<i32>,
    pub r#type: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PortRange")]
#[derive(Debug, Clone, Default)]
pub struct PortRange {
    pub from: Option<i32>,
    pub to: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NatFlexCostAllocationPolicyDocument")]
#[derive(Debug, Clone, Default)]
pub struct NatFlexCostAllocationPolicyDocument {
    pub reporting_granularity: Vec<String>,
    pub dimensions: Vec<String>,
    pub cidr_range_specifications: Option<FlexCostAllocationCidrRangeSpecifications>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#FlexCostAllocationCidrRangeSpecifications")]
#[derive(Debug, Clone, Default)]
pub struct FlexCostAllocationCidrRangeSpecifications {
    pub prefixes_type: String,
    pub prefixes: Vec<FlexCostAllocationCidrMapping>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#FlexCostAllocationCidrMapping")]
#[derive(Debug, Clone, Default)]
pub struct FlexCostAllocationCidrMapping {
    pub cidr_range: String,
    pub cidr_label: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceFlexCostAllocationPolicyDocument")]
#[derive(Debug, Clone, Default)]
pub struct InstanceFlexCostAllocationPolicyDocument {
    pub reporting_granularity: Vec<String>,
    pub dimensions: Vec<String>,
    pub cidr_range_specifications: Option<FlexCostAllocationCidrRangeSpecifications>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PcxFlexCostAllocationPolicyDocument")]
#[derive(Debug, Clone, Default)]
pub struct PcxFlexCostAllocationPolicyDocument {
    pub reporting_granularity: Vec<String>,
    pub dimensions: Vec<String>,
    pub cidr_range_specifications: Option<FlexCostAllocationCidrRangeSpecifications>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PlacementGroup")]
#[derive(Debug, Clone, Default)]
pub struct PlacementGroup {
    pub group_name: Option<String>,
    pub state: Option<String>,
    pub strategy: Option<String>,
    pub partition_count: Option<i32>,
    pub group_id: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub group_arn: Option<String>,
    pub spread_level: Option<String>,
    pub linked_group_id: Option<String>,
    pub operator: Option<OperatorResponse>,
    pub parent_group_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ReplaceRootVolumeTask")]
#[derive(Debug, Clone, Default)]
pub struct ReplaceRootVolumeTask {
    pub replace_root_volume_task_id: Option<String>,
    pub instance_id: Option<String>,
    pub task_state: Option<String>,
    pub start_time: Option<String>,
    pub complete_time: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub image_id: Option<String>,
    pub snapshot_id: Option<String>,
    pub delete_replaced_root_volume: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServer")]
#[derive(Debug, Clone, Default)]
pub struct RouteServer {
    pub route_server_id: Option<String>,
    pub amazon_side_asn: Option<i64>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub persist_routes_state: Option<String>,
    pub persist_routes_duration: Option<i64>,
    pub sns_notifications_enabled: Option<bool>,
    pub sns_topic_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerEndpoint")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerEndpoint {
    pub route_server_id: Option<String>,
    pub route_server_endpoint_id: Option<String>,
    pub vpc_id: Option<String>,
    pub subnet_id: Option<String>,
    pub eni_id: Option<String>,
    pub eni_address: Option<String>,
    pub state: Option<String>,
    pub failure_reason: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerPeer")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerPeer {
    pub route_server_peer_id: Option<String>,
    pub route_server_endpoint_id: Option<String>,
    pub route_server_id: Option<String>,
    pub vpc_id: Option<String>,
    pub subnet_id: Option<String>,
    pub state: Option<String>,
    pub failure_reason: Option<String>,
    pub endpoint_eni_id: Option<String>,
    pub endpoint_eni_address: Option<String>,
    pub peer_address: Option<String>,
    pub bgp_options: Option<RouteServerBgpOptions>,
    pub bgp_status: Option<RouteServerBgpStatus>,
    pub bfd_status: Option<RouteServerBfdStatus>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerBgpOptions")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerBgpOptions {
    pub peer_asn: Option<i64>,
    pub peer_liveness_detection: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerBgpStatus")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerBgpStatus {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerBfdStatus")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerBfdStatus {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteTable")]
#[derive(Debug, Clone, Default)]
pub struct RouteTable {
    pub associations: Option<Vec<RouteTableAssociation>>,
    pub propagating_vgws: Option<Vec<PropagatingVgw>>,
    pub route_table_id: Option<String>,
    pub routes: Option<Vec<Route>>,
    pub tags: Option<Vec<Tag>>,
    pub vpc_id: Option<String>,
    pub owner_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteTableAssociation")]
#[derive(Debug, Clone, Default)]
pub struct RouteTableAssociation {
    pub main: Option<bool>,
    pub route_table_association_id: Option<String>,
    pub route_table_id: Option<String>,
    pub subnet_id: Option<String>,
    pub gateway_id: Option<String>,
    pub public_ipv4_pool: Option<String>,
    pub association_state: Option<RouteTableAssociationState>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PropagatingVgw")]
#[derive(Debug, Clone, Default)]
pub struct PropagatingVgw {
    pub gateway_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Route")]
#[derive(Debug, Clone, Default)]
pub struct Route {
    pub destination_cidr_block: Option<String>,
    pub destination_ipv6_cidr_block: Option<String>,
    pub destination_prefix_list_id: Option<String>,
    pub egress_only_internet_gateway_id: Option<String>,
    pub gateway_id: Option<String>,
    pub instance_id: Option<String>,
    pub instance_owner_id: Option<String>,
    pub nat_gateway_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub local_gateway_id: Option<String>,
    pub carrier_gateway_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub origin: Option<String>,
    pub state: Option<String>,
    pub vpc_peering_connection_id: Option<String>,
    pub core_network_arn: Option<String>,
    pub odb_network_arn: Option<String>,
    pub ip_address: Option<String>,
    pub igw_firewall: Option<IgwFirewall>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IgwFirewall")]
#[derive(Debug, Clone, Default)]
pub struct IgwFirewall {
    pub firewall_arn: Option<String>,
    pub status: Option<String>,
}
