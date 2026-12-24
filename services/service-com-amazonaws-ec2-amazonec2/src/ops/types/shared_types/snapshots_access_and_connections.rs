// SPDX-License-Identifier: CC0-1.0

//! The shapes of the resources a VPC reaches other networks through, and the reports taken
//! over them: EBS snapshots, traffic mirroring, transit gateways, Verified Access and VPC
//! endpoints — followed by the small reporting shapes several of those reads share (a
//! describe's `Filter`, an address attribute, an account's encryption control). The
//! site-to-site VPN connections are declared beside them in
//! [`super::site_to_site_vpn_shapes`].
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the parent
//! declares this module and re-exports everything in it, so every path that named one of
//! these shapes still resolves. Split off so no file in this crate runs past the project's
//! length limit; each shape is declared from the model exactly as it was before.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Snapshot")]
#[derive(Debug, Clone, Default)]
pub struct CreateSnapshotOutput {
    pub owner_alias: Option<String>,
    pub outpost_arn: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub storage_tier: Option<String>,
    pub restore_expiry_time: Option<::aws_smithy_types::DateTime>,
    pub sse_type: Option<String>,
    pub availability_zone: Option<String>,
    pub transfer_type: Option<String>,
    pub completion_duration_minutes: Option<i32>,
    pub completion_time: Option<::aws_smithy_types::DateTime>,
    pub full_snapshot_size_in_bytes: Option<i64>,
    pub associated_kms_keys: Option<Vec<AssociatedKmsKey>>,
    pub snapshot_id: Option<String>,
    pub volume_id: Option<String>,
    pub state: Option<String>,
    pub state_message: Option<String>,
    pub start_time: Option<::aws_smithy_types::DateTime>,
    pub progress: Option<String>,
    pub owner_id: Option<String>,
    pub description: Option<String>,
    pub volume_size: Option<i32>,
    pub encrypted: Option<bool>,
    pub kms_key_id: Option<String>,
    pub data_encryption_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AssociatedKmsKey")]
#[derive(Debug, Clone, Default)]
pub struct AssociatedKmsKey {
    pub kms_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotDatafeedSubscription")]
#[derive(Debug, Clone, Default)]
pub struct SpotDatafeedSubscription {
    pub bucket: Option<String>,
    pub fault: Option<SpotInstanceStateFault>,
    pub owner_id: Option<String>,
    pub prefix: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotInstanceStateFault")]
#[derive(Debug, Clone, Default)]
pub struct SpotInstanceStateFault {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SubnetCidrReservation")]
#[derive(Debug, Clone, Default)]
pub struct SubnetCidrReservation {
    pub subnet_cidr_reservation_id: Option<String>,
    pub subnet_id: Option<String>,
    pub cidr: Option<String>,
    pub reservation_type: Option<String>,
    pub owner_id: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TrafficMirrorFilter")]
#[derive(Debug, Clone, Default)]
pub struct TrafficMirrorFilter {
    pub traffic_mirror_filter_id: Option<String>,
    pub ingress_filter_rules: Option<Vec<TrafficMirrorFilterRule>>,
    pub egress_filter_rules: Option<Vec<TrafficMirrorFilterRule>>,
    pub network_services: Option<Vec<String>>,
    pub description: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TrafficMirrorFilterRule")]
#[derive(Debug, Clone, Default)]
pub struct TrafficMirrorFilterRule {
    pub traffic_mirror_filter_rule_id: Option<String>,
    pub traffic_mirror_filter_id: Option<String>,
    pub traffic_direction: Option<String>,
    pub rule_number: Option<i32>,
    pub rule_action: Option<String>,
    pub protocol: Option<i32>,
    pub destination_port_range: Option<TrafficMirrorPortRange>,
    pub source_port_range: Option<TrafficMirrorPortRange>,
    pub destination_cidr_block: Option<String>,
    pub source_cidr_block: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TrafficMirrorPortRange")]
#[derive(Debug, Clone, Default)]
pub struct TrafficMirrorPortRange {
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TrafficMirrorPortRangeRequest")]
#[derive(Debug, Clone, Default)]
pub struct TrafficMirrorPortRangeRequest {
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TrafficMirrorSession")]
#[derive(Debug, Clone, Default)]
pub struct TrafficMirrorSession {
    pub traffic_mirror_session_id: Option<String>,
    pub traffic_mirror_target_id: Option<String>,
    pub traffic_mirror_filter_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub owner_id: Option<String>,
    pub packet_length: Option<i32>,
    pub session_number: Option<i32>,
    pub virtual_network_id: Option<i32>,
    pub description: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TrafficMirrorTarget")]
#[derive(Debug, Clone, Default)]
pub struct TrafficMirrorTarget {
    pub traffic_mirror_target_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub network_load_balancer_arn: Option<String>,
    pub r#type: Option<String>,
    pub description: Option<String>,
    pub owner_id: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub gateway_load_balancer_endpoint_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGateway")]
#[derive(Debug, Clone, Default)]
pub struct TransitGateway {
    pub transit_gateway_id: Option<String>,
    pub transit_gateway_arn: Option<String>,
    pub state: Option<String>,
    pub owner_id: Option<String>,
    pub description: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub options: Option<TransitGatewayOptions>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayOptions")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayOptions {
    pub amazon_side_asn: Option<i64>,
    pub transit_gateway_cidr_blocks: Option<Vec<String>>,
    pub auto_accept_shared_attachments: Option<String>,
    pub default_route_table_association: Option<String>,
    pub association_default_route_table_id: Option<String>,
    pub default_route_table_propagation: Option<String>,
    pub propagation_default_route_table_id: Option<String>,
    pub vpn_ecmp_support: Option<String>,
    pub dns_support: Option<String>,
    pub security_group_referencing_support: Option<String>,
    pub multicast_support: Option<String>,
    pub encryption_support: Option<EncryptionSupport>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#EncryptionSupport")]
#[derive(Debug, Clone, Default)]
pub struct EncryptionSupport {
    pub encryption_state: Option<String>,
    pub state_message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayConnect")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayConnect {
    pub transit_gateway_attachment_id: Option<String>,
    pub transport_transit_gateway_attachment_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub state: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub options: Option<TransitGatewayConnectOptions>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayConnectOptions")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayConnectOptions {
    pub protocol: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayConnectPeer")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayConnectPeer {
    pub transit_gateway_attachment_id: Option<String>,
    pub transit_gateway_connect_peer_id: Option<String>,
    pub state: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub connect_peer_configuration: Option<TransitGatewayConnectPeerConfiguration>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayConnectPeerConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayConnectPeerConfiguration {
    pub transit_gateway_address: Option<String>,
    pub peer_address: Option<String>,
    pub inside_cidr_blocks: Option<Vec<String>>,
    pub protocol: Option<String>,
    pub bgp_configurations: Option<Vec<TransitGatewayAttachmentBgpConfiguration>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayAttachmentBgpConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayAttachmentBgpConfiguration {
    pub transit_gateway_asn: Option<i64>,
    pub peer_asn: Option<i64>,
    pub transit_gateway_address: Option<String>,
    pub peer_address: Option<String>,
    pub bgp_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayMeteringPolicy")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayMeteringPolicy {
    pub transit_gateway_metering_policy_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub middlebox_attachment_ids: Option<Vec<String>>,
    pub state: Option<String>,
    pub update_effective_at: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayMeteringPolicyEntry")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayMeteringPolicyEntry {
    pub policy_rule_number: Option<String>,
    pub metered_account: Option<String>,
    pub state: Option<String>,
    pub updated_at: Option<::aws_smithy_types::DateTime>,
    pub update_effective_at: Option<::aws_smithy_types::DateTime>,
    pub metering_policy_rule: Option<TransitGatewayMeteringPolicyRule>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayMeteringPolicyRule")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayMeteringPolicyRule {
    pub source_transit_gateway_attachment_id: Option<String>,
    pub source_transit_gateway_attachment_type: Option<String>,
    pub source_cidr_block: Option<String>,
    pub source_port_range: Option<String>,
    pub destination_transit_gateway_attachment_id: Option<String>,
    pub destination_transit_gateway_attachment_type: Option<String>,
    pub destination_cidr_block: Option<String>,
    pub destination_port_range: Option<String>,
    pub protocol: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayMulticastDomain")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayMulticastDomain {
    pub transit_gateway_multicast_domain_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub transit_gateway_multicast_domain_arn: Option<String>,
    pub owner_id: Option<String>,
    pub options: Option<TransitGatewayMulticastDomainOptions>,
    pub state: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayMulticastDomainOptions")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayMulticastDomainOptions {
    pub igmpv2_support: Option<String>,
    pub static_sources_support: Option<String>,
    pub auto_accept_shared_associations: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayNetworkFunctionAttachment")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayNetworkFunctionAttachment {
    pub transit_gateway_attachment_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub transit_gateway_owner_id: Option<String>,
    pub resource_owner_id: Option<String>,
    pub resource_id: Option<String>,
    pub availability_zones: Option<Vec<String>>,
    pub availability_zone_ids: Option<Vec<String>>,
    pub state: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPolicyTable")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPolicyTable {
    pub transit_gateway_policy_table_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub state: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRequestPolicyRule")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRequestPolicyRule {
    pub source_cidr_block: Option<String>,
    pub source_port_range: Option<String>,
    pub destination_cidr_block: Option<String>,
    pub destination_port_range: Option<String>,
    pub protocol: Option<String>,
    pub meta_data: Option<TransitGatewayRequestPolicyRuleMetaData>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRequestPolicyRuleMetaData")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRequestPolicyRuleMetaData {
    pub meta_data_key: Option<String>,
    pub meta_data_value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPolicyTableEntry")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPolicyTableEntry {
    pub policy_rule_number: Option<String>,
    pub policy_rule: Option<TransitGatewayPolicyRule>,
    pub target_route_table_id: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPolicyRule")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPolicyRule {
    pub source_cidr_block: Option<String>,
    pub source_port_range: Option<String>,
    pub destination_cidr_block: Option<String>,
    pub destination_port_range: Option<String>,
    pub protocol: Option<String>,
    pub meta_data: Option<TransitGatewayPolicyRuleMetaData>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPolicyRuleMetaData")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPolicyRuleMetaData {
    pub meta_data_key: Option<String>,
    pub meta_data_value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPrefixListReference")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPrefixListReference {
    pub transit_gateway_route_table_id: Option<String>,
    pub prefix_list_id: Option<String>,
    pub prefix_list_owner_id: Option<String>,
    pub state: Option<String>,
    pub blackhole: Option<bool>,
    pub transit_gateway_attachment: Option<TransitGatewayPrefixListAttachment>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPrefixListAttachment")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPrefixListAttachment {
    pub transit_gateway_attachment_id: Option<String>,
    pub resource_type: Option<String>,
    pub resource_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRoute")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRoute {
    pub destination_cidr_block: Option<String>,
    pub prefix_list_id: Option<String>,
    pub transit_gateway_route_table_announcement_id: Option<String>,
    pub transit_gateway_attachments: Option<Vec<TransitGatewayRouteAttachment>>,
    pub r#type: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRouteAttachment")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRouteAttachment {
    pub resource_id: Option<String>,
    pub transit_gateway_attachment_id: Option<String>,
    pub resource_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRouteTable")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRouteTable {
    pub transit_gateway_route_table_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub state: Option<String>,
    pub default_association_route_table: Option<bool>,
    pub default_propagation_route_table: Option<bool>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRouteTableAnnouncement")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRouteTableAnnouncement {
    pub transit_gateway_route_table_announcement_id: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub core_network_id: Option<String>,
    pub peer_transit_gateway_id: Option<String>,
    pub peer_core_network_id: Option<String>,
    pub peering_attachment_id: Option<String>,
    pub announcement_direction: Option<String>,
    pub transit_gateway_route_table_id: Option<String>,
    pub state: Option<String>,
    pub creation_time: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessSseSpecificationRequest")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessSseSpecificationRequest {
    pub customer_managed_key_enabled: Option<bool>,
    pub kms_key_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessEndpoint")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessEndpoint {
    pub verified_access_instance_id: Option<String>,
    pub verified_access_group_id: Option<String>,
    pub verified_access_endpoint_id: Option<String>,
    pub application_domain: Option<String>,
    pub endpoint_type: Option<String>,
    pub attachment_type: Option<String>,
    pub domain_certificate_arn: Option<String>,
    pub endpoint_domain: Option<String>,
    pub device_validation_domain: Option<String>,
    pub security_group_ids: Option<Vec<String>>,
    pub load_balancer_options: Option<VerifiedAccessEndpointLoadBalancerOptions>,
    pub network_interface_options: Option<VerifiedAccessEndpointEniOptions>,
    pub status: Option<VerifiedAccessEndpointStatus>,
    pub description: Option<String>,
    pub creation_time: Option<String>,
    pub last_updated_time: Option<String>,
    pub deletion_time: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub sse_specification: Option<VerifiedAccessSseSpecificationResponse>,
    pub rds_options: Option<VerifiedAccessEndpointRdsOptions>,
    pub cidr_options: Option<VerifiedAccessEndpointCidrOptions>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessEndpointLoadBalancerOptions")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessEndpointLoadBalancerOptions {
    pub protocol: Option<String>,
    pub port: Option<i32>,
    pub load_balancer_arn: Option<String>,
    pub subnet_ids: Option<Vec<String>>,
    pub port_ranges: Option<Vec<VerifiedAccessEndpointPortRange>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessEndpointPortRange")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessEndpointPortRange {
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessEndpointEniOptions")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessEndpointEniOptions {
    pub network_interface_id: Option<String>,
    pub protocol: Option<String>,
    pub port: Option<i32>,
    pub port_ranges: Option<Vec<VerifiedAccessEndpointPortRange>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessEndpointStatus")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessEndpointStatus {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessEndpointRdsOptions")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessEndpointRdsOptions {
    pub protocol: Option<String>,
    pub port: Option<i32>,
    pub rds_db_instance_arn: Option<String>,
    pub rds_db_cluster_arn: Option<String>,
    pub rds_db_proxy_arn: Option<String>,
    pub rds_endpoint: Option<String>,
    pub subnet_ids: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessEndpointCidrOptions")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessEndpointCidrOptions {
    pub cidr: Option<String>,
    pub port_ranges: Option<Vec<VerifiedAccessEndpointPortRange>>,
    pub protocol: Option<String>,
    pub subnet_ids: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessGroup")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessGroup {
    pub verified_access_group_id: Option<String>,
    pub verified_access_instance_id: Option<String>,
    pub description: Option<String>,
    pub owner: Option<String>,
    pub verified_access_group_arn: Option<String>,
    pub creation_time: Option<String>,
    pub last_updated_time: Option<String>,
    pub deletion_time: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub sse_specification: Option<VerifiedAccessSseSpecificationResponse>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGateway")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGateway {
    pub virtual_edge_network_gateway_id: Option<String>,
    pub virtual_edge_network_gateway_arn: Option<String>,
    pub owner_id: Option<String>,
    pub secondary_network_id: Option<String>,
    pub availability_zone_id: Option<String>,
    pub availability_zone: Option<String>,
    pub state: Option<String>,
    pub state_reason: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGatewayAllowedAdvertisement")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGatewayAllowedAdvertisement {
    pub virtual_edge_network_gateway_id: Option<String>,
    pub ipam_pool_id: Option<String>,
    pub ipv4_cidr_block: Option<String>,
    pub ipv6_cidr_block: Option<String>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub state_reason: Option<String>,
    pub types: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGatewayRoute")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGatewayRoute {
    pub virtual_edge_network_gateway_route_table_id: Option<String>,
    pub ipv4_destination_cidr_block: Option<String>,
    pub ipv6_destination_cidr_block: Option<String>,
    pub target_type: Option<String>,
    pub targets: Option<Vec<VirtualEdgeNetworkGatewayRouteTarget>>,
    pub reachability_scopes: Option<Vec<String>>,
    pub route_preference: Option<i32>,
    pub mtu: Option<i32>,
    pub owner_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGatewayRouteTarget")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGatewayRouteTarget {
    pub secondary_subnet_id: Option<String>,
    pub secondary_interface_id: Option<String>,
    pub ipv4_address: Option<String>,
    pub ipv6_address: Option<String>,
    pub weight: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGatewayRouteTable")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGatewayRouteTable {
    pub virtual_edge_network_gateway_route_table_id: Option<String>,
    pub virtual_edge_network_gateway_route_table_arn: Option<String>,
    pub virtual_edge_network_gateway_id: Option<String>,
    pub owner_id: Option<String>,
    pub address_type: Option<String>,
    pub availability_zone_id: Option<String>,
    pub availability_zone: Option<String>,
    pub state: Option<String>,
    pub state_reason: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGatewayRouteTableAssociation")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGatewayRouteTableAssociation {
    pub virtual_edge_network_gateway_route_table_association_id: Option<String>,
    pub virtual_edge_network_gateway_route_table_association_arn: Option<String>,
    pub virtual_edge_network_gateway_route_table_id: Option<String>,
    pub secondary_subnet_id: Option<String>,
    pub owner_id: Option<String>,
    pub availability_zone_id: Option<String>,
    pub availability_zone: Option<String>,
    pub bgp_options: Option<VirtualEdgeNetworkGatewayRouteTableAssociationBgpOptions>,
    pub state: Option<String>,
    pub state_reason: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGatewayRouteTableAssociationBgpOptions")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGatewayRouteTableAssociationBgpOptions {
    pub route_propagation_enabled: Option<bool>,
    pub route_filter: Option<VirtualEdgeNetworkGatewayRouteTableAssociationRouteFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkGatewayRouteTableAssociationRouteFilter")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkGatewayRouteTableAssociationRouteFilter {
    pub max_prefix_length: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkRouteServerPeer")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkRouteServerPeer {
    pub virtual_edge_network_route_server_peer_id: Option<String>,
    pub virtual_edge_network_route_server_peer_arn: Option<String>,
    pub secondary_subnet_id: Option<String>,
    pub owner_id: Option<String>,
    pub availability_zone_id: Option<String>,
    pub availability_zone: Option<String>,
    pub amazon_side_asn: Option<i64>,
    pub ipv4_peer_address_range: Option<String>,
    pub ipv6_peer_address_range: Option<String>,
    pub bgp_options: Option<VirtualEdgeNetworkRouteServerPeerBgpOptions>,
    pub state: Option<String>,
    pub state_reason: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub route_server_endpoint: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkRouteServerPeerBgpOptions")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkRouteServerPeerBgpOptions {
    pub peer_asn: Option<i64>,
    pub peer_liveness_detection: Option<String>,
    pub bfd_configuration: Option<VirtualEdgeNetworkRouteServerPeerBfdConfiguration>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VirtualEdgeNetworkRouteServerPeerBfdConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct VirtualEdgeNetworkRouteServerPeerBfdConfiguration {
    pub duration: Option<i32>,
    pub multiplier: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VpcBlockPublicAccessExclusion")]
#[derive(Debug, Clone, Default)]
pub struct VpcBlockPublicAccessExclusion {
    pub exclusion_id: Option<String>,
    pub internet_gateway_exclusion_mode: Option<String>,
    pub resource_arn: Option<String>,
    pub state: Option<String>,
    pub reason: Option<String>,
    pub creation_timestamp: Option<::aws_smithy_types::DateTime>,
    pub last_update_timestamp: Option<::aws_smithy_types::DateTime>,
    pub deletion_timestamp: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#DnsOptionsSpecification")]
#[derive(Debug, Clone, Default)]
pub struct DnsOptionsSpecification {
    pub dns_record_ip_type: Option<String>,
    pub private_dns_only_for_inbound_resolver_endpoint: Option<bool>,
    pub private_dns_preference: Option<String>,
    pub private_dns_specified_domains: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SubnetConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct SubnetConfiguration {
    pub subnet_id: Option<String>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VpcEndpoint")]
#[derive(Debug, Clone, Default)]
pub struct VpcEndpoint {
    pub vpc_endpoint_id: Option<String>,
    pub vpc_endpoint_type: Option<String>,
    pub vpc_id: Option<String>,
    pub service_name: Option<String>,
    pub state: Option<String>,
    pub policy_document: Option<String>,
    pub route_table_ids: Option<Vec<String>>,
    pub subnet_ids: Option<Vec<String>>,
    pub groups: Option<Vec<SecurityGroupIdentifier>>,
    pub ip_address_type: Option<String>,
    pub dns_options: Option<DnsOptions>,
    pub private_dns_enabled: Option<bool>,
    pub requester_managed: Option<bool>,
    pub network_interface_ids: Option<Vec<String>>,
    pub dns_entries: Option<Vec<DnsEntry>>,
    pub creation_timestamp: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<Vec<Tag>>,
    pub owner_id: Option<String>,
    pub last_error: Option<LastError>,
    pub ipv4_prefixes: Option<Vec<SubnetIpPrefixes>>,
    pub ipv6_prefixes: Option<Vec<SubnetIpPrefixes>>,
    pub failure_reason: Option<String>,
    pub service_network_arn: Option<String>,
    pub resource_configuration_arn: Option<String>,
    pub service_region: Option<String>,
    pub payer_responsibilities: Option<Vec<PayerResponsibilityEntry>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SecurityGroupIdentifier")]
#[derive(Debug, Clone, Default)]
pub struct SecurityGroupIdentifier {
    pub group_id: Option<String>,
    pub group_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#DnsOptions")]
#[derive(Debug, Clone, Default)]
pub struct DnsOptions {
    pub dns_record_ip_type: Option<String>,
    pub private_dns_only_for_inbound_resolver_endpoint: Option<bool>,
    pub private_dns_preference: Option<String>,
    pub private_dns_specified_domains: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#DnsEntry")]
#[derive(Debug, Clone, Default)]
pub struct DnsEntry {
    pub dns_name: Option<String>,
    pub hosted_zone_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LastError")]
#[derive(Debug, Clone, Default)]
pub struct LastError {
    pub message: Option<String>,
    pub code: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SubnetIpPrefixes")]
#[derive(Debug, Clone, Default)]
pub struct SubnetIpPrefixes {
    pub subnet_id: Option<String>,
    pub ip_prefixes: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PayerResponsibilityEntry")]
#[derive(Debug, Clone, Default)]
pub struct PayerResponsibilityEntry {
    pub scope: Option<String>,
    pub payer_responsibility_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ConnectionNotification")]
#[derive(Debug, Clone, Default)]
pub struct ConnectionNotification {
    pub connection_notification_id: Option<String>,
    pub service_id: Option<String>,
    pub vpc_endpoint_id: Option<String>,
    pub connection_notification_type: Option<String>,
    pub connection_notification_arn: Option<String>,
    pub connection_events: Option<Vec<String>>,
    pub connection_notification_state: Option<String>,
    pub service_region: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ServiceConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct ServiceConfiguration {
    pub service_type: Option<Vec<ServiceTypeDetail>>,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    pub service_state: Option<String>,
    pub availability_zone_ids: Option<Vec<String>>,
    pub availability_zones: Option<Vec<String>>,
    pub acceptance_required: Option<bool>,
    pub manages_vpc_endpoints: Option<bool>,
    pub network_load_balancer_arns: Option<Vec<String>>,
    pub gateway_load_balancer_arns: Option<Vec<String>>,
    pub supported_ip_address_types: Option<Vec<String>>,
    pub base_endpoint_dns_names: Option<Vec<String>>,
    pub private_dns_name: Option<String>,
    pub private_dns_name_configuration: Option<PrivateDnsNameConfiguration>,
    pub payer_responsibility: Option<String>,
    pub tags: Option<Vec<Tag>>,
    pub supported_regions: Option<Vec<SupportedRegionDetail>>,
    pub remote_access_enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ServiceTypeDetail")]
#[derive(Debug, Clone, Default)]
pub struct ServiceTypeDetail {
    pub service_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PrivateDnsNameConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct PrivateDnsNameConfiguration {
    pub state: Option<String>,
    pub r#type: Option<String>,
    pub value: Option<String>,
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SupportedRegionDetail")]
#[derive(Debug, Clone, Default)]
pub struct SupportedRegionDetail {
    pub region: Option<String>,
    pub service_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VpnConcentrator")]
#[derive(Debug, Clone, Default)]
pub struct VpnConcentrator {
    pub vpn_concentrator_id: Option<String>,
    pub state: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub transit_gateway_attachment_id: Option<String>,
    pub r#type: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Byoasn")]
#[derive(Debug, Clone, Default)]
pub struct Byoasn {
    pub asn: Option<String>,
    pub ipam_id: Option<String>,
    pub status_message: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IpamPoolCidr")]
#[derive(Debug, Clone, Default)]
pub struct IpamPoolCidr {
    pub cidr: Option<String>,
    pub state: Option<String>,
    pub failure_reason: Option<IpamPoolCidrFailureReason>,
    pub ipam_pool_cidr_id: Option<String>,
    pub netmask_length: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IpamPoolCidrFailureReason")]
#[derive(Debug, Clone, Default)]
pub struct IpamPoolCidrFailureReason {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceTagNotificationAttribute")]
#[derive(Debug, Clone, Default)]
pub struct InstanceTagNotificationAttribute {
    pub instance_tag_keys: Option<Vec<String>>,
    pub include_all_tags_of_instance: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AccountVpcEncryptionControl")]
#[derive(Debug, Clone, Default)]
pub struct AccountVpcEncryptionControl {
    pub state: Option<String>,
    pub mode: Option<String>,
    pub exclusions: Option<AccountVpcEncryptionControlExclusions>,
    pub managed_by: Option<String>,
    pub last_update_timestamp: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AccountVpcEncryptionControlExclusions")]
#[derive(Debug, Clone, Default)]
pub struct AccountVpcEncryptionControlExclusions {
    pub internet_gateway: Option<String>,
    pub egress_only_internet_gateway: Option<String>,
    pub nat_gateway: Option<String>,
    pub virtual_private_gateway: Option<String>,
    pub vpc_peering: Option<String>,
    pub lambda: Option<String>,
    pub vpc_lattice: Option<String>,
    pub elastic_file_system: Option<String>,
    pub global_accelerator: Option<String>,
    pub api_gateway_v2: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Filter")]
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub name: Option<String>,
    pub values: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AddressAttribute")]
#[derive(Debug, Clone, Default)]
pub struct AddressAttribute {
    pub public_ip: Option<String>,
    pub allocation_id: Option<String>,
    pub ptr_record: Option<String>,
    pub ptr_record_update: Option<PtrUpdateStatus>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PtrUpdateStatus")]
#[derive(Debug, Clone, Default)]
pub struct PtrUpdateStatus {
    pub value: Option<String>,
    pub status: Option<String>,
    pub reason: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IdFormat")]
#[derive(Debug, Clone, Default)]
pub struct IdFormat {
    pub deadline: Option<::aws_smithy_types::DateTime>,
    pub resource: Option<String>,
    pub use_long_ids: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityBlockExtension")]
#[derive(Debug, Clone, Default)]
pub struct CapacityBlockExtension {
    pub capacity_reservation_id: Option<String>,
    pub instance_type: Option<String>,
    pub instance_count: Option<i32>,
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub capacity_block_extension_offering_id: Option<String>,
    pub capacity_block_extension_duration_hours: Option<i32>,
    pub capacity_block_extension_status: Option<String>,
    pub capacity_block_extension_purchase_date: Option<::aws_smithy_types::DateTime>,
    pub capacity_block_extension_start_date: Option<::aws_smithy_types::DateTime>,
    pub capacity_block_extension_end_date: Option<::aws_smithy_types::DateTime>,
    pub upfront_fee: Option<String>,
    pub currency_code: Option<String>,
    pub zone_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityBlock")]
#[derive(Debug, Clone, Default)]
pub struct CapacityBlock {
    pub capacity_block_id: Option<String>,
    pub ultraserver_type: Option<String>,
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub capacity_reservation_ids: Option<Vec<String>>,
    pub start_date: Option<::aws_smithy_types::DateTime>,
    pub end_date: Option<::aws_smithy_types::DateTime>,
    pub create_date: Option<::aws_smithy_types::DateTime>,
    pub state: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ClientVpnConnectionStatus")]
#[derive(Debug, Clone, Default)]
pub struct ClientVpnConnectionStatus {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ConversionTask")]
#[derive(Debug, Clone, Default)]
pub struct ConversionTask {
    pub conversion_task_id: Option<String>,
    pub expiration_time: Option<String>,
    pub import_instance: Option<ImportInstanceTaskDetails>,
    pub import_volume: Option<ImportVolumeTaskDetails>,
    pub state: Option<String>,
    pub status_message: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ImportInstanceTaskDetails")]
#[derive(Debug, Clone, Default)]
pub struct ImportInstanceTaskDetails {
    pub description: Option<String>,
    pub instance_id: Option<String>,
    pub platform: Option<String>,
    pub volumes: Option<Vec<ImportInstanceVolumeDetailItem>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ImportInstanceVolumeDetailItem")]
#[derive(Debug, Clone, Default)]
pub struct ImportInstanceVolumeDetailItem {
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub bytes_converted: Option<i64>,
    pub description: Option<String>,
    pub image: Option<DiskImageDescription>,
    pub status: Option<String>,
    pub status_message: Option<String>,
    pub volume: Option<DiskImageVolumeDescription>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#DiskImageDescription")]
#[derive(Debug, Clone, Default)]
pub struct DiskImageDescription {
    pub checksum: Option<String>,
    pub format: Option<String>,
    pub import_manifest_url: Option<String>,
    pub size: Option<i64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#DiskImageVolumeDescription")]
#[derive(Debug, Clone, Default)]
pub struct DiskImageVolumeDescription {
    pub id: Option<String>,
    pub size: Option<i64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ImportVolumeTaskDetails")]
#[derive(Debug, Clone, Default)]
pub struct ImportVolumeTaskDetails {
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub bytes_converted: Option<i64>,
    pub description: Option<String>,
    pub image: Option<DiskImageDescription>,
    pub volume: Option<DiskImageVolumeDescription>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ExportTaskS3Location")]
#[derive(Debug, Clone, Default)]
pub struct ExportTaskS3Location {
    pub s3_bucket: Option<String>,
    pub s3_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#FastLaunchSnapshotConfigurationResponse")]
#[derive(Debug, Clone, Default)]
pub struct FastLaunchSnapshotConfigurationResponse {
    pub target_resource_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#FastLaunchLaunchTemplateSpecificationResponse")]
#[derive(Debug, Clone, Default)]
pub struct FastLaunchLaunchTemplateSpecificationResponse {
    pub launch_template_id: Option<String>,
    pub launch_template_name: Option<String>,
    pub version: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#EventInformation")]
#[derive(Debug, Clone, Default)]
pub struct EventInformation {
    pub event_description: Option<String>,
    pub event_sub_type: Option<String>,
    pub instance_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ActiveInstance")]
#[derive(Debug, Clone, Default)]
pub struct ActiveInstance {
    pub instance_id: Option<String>,
    pub instance_type: Option<String>,
    pub spot_instance_request_id: Option<String>,
    pub instance_health: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#FpgaImageAttribute")]
#[derive(Debug, Clone, Default)]
pub struct FpgaImageAttribute {
    pub fpga_image_id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub load_permissions: Option<Vec<LoadPermission>>,
    pub product_codes: Option<Vec<ProductCode>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LoadPermission")]
#[derive(Debug, Clone, Default)]
pub struct LoadPermission {
    pub user_id: Option<String>,
    pub group: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ProductCode")]
#[derive(Debug, Clone, Default)]
pub struct ProductCode {
    pub product_code_id: Option<String>,
    pub product_code_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LaunchPermission")]
#[derive(Debug, Clone, Default)]
pub struct LaunchPermission {
    pub organization_arn: Option<String>,
    pub organizational_unit_arn: Option<String>,
    pub user_id: Option<String>,
    pub group: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ImageWatermark")]
#[derive(Debug, Clone, Default)]
pub struct ImageWatermark {
    pub watermark_key: Option<String>,
    pub source_image_region: Option<String>,
    pub source_image_id: Option<String>,
    pub source_image_creation_time: Option<::aws_smithy_types::DateTime>,
    pub watermark_creation_time: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SnapshotDetail")]
#[derive(Debug, Clone, Default)]
pub struct SnapshotDetail {
    pub description: Option<String>,
    pub device_name: Option<String>,
    pub disk_image_size: Option<f64>,
    pub format: Option<String>,
    pub progress: Option<String>,
    pub snapshot_id: Option<String>,
    pub status: Option<String>,
    pub status_message: Option<String>,
    pub url: Option<String>,
    pub user_bucket: Option<UserBucketDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#UserBucketDetails")]
#[derive(Debug, Clone, Default)]
pub struct UserBucketDetails {
    pub s3_bucket: Option<String>,
    pub s3_key: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ImportImageLicenseConfigurationResponse")]
#[derive(Debug, Clone, Default)]
pub struct ImportImageLicenseConfigurationResponse {
    pub license_configuration_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SnapshotTaskDetail")]
#[derive(Debug, Clone, Default)]
pub struct SnapshotTaskDetail {
    pub description: Option<String>,
    pub disk_image_size: Option<f64>,
    pub encrypted: Option<bool>,
    pub format: Option<String>,
    pub kms_key_id: Option<String>,
    pub progress: Option<String>,
    pub snapshot_id: Option<String>,
    pub status: Option<String>,
    pub status_message: Option<String>,
    pub url: Option<String>,
    pub user_bucket: Option<UserBucketDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceBlockDeviceMapping")]
#[derive(Debug, Clone, Default)]
pub struct InstanceBlockDeviceMapping {
    pub device_name: Option<String>,
    pub ebs: Option<EbsInstanceBlockDevice>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#EbsInstanceBlockDevice")]
#[derive(Debug, Clone, Default)]
pub struct EbsInstanceBlockDevice {
    pub attach_time: Option<::aws_smithy_types::DateTime>,
    pub delete_on_termination: Option<bool>,
    pub status: Option<String>,
    pub volume_id: Option<String>,
    pub associated_resource: Option<String>,
    pub volume_owner_id: Option<String>,
    pub operator: Option<OperatorResponse>,
    pub ebs_card_index: Option<i32>,
    pub multi_availability_zone_configuration: Option<MultiAvailabilityZoneVolumeConfiguration>,
    pub trim_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AttributeBooleanValue")]
#[derive(Debug, Clone, Default)]
pub struct AttributeBooleanValue {
    pub value: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#EnclaveOptions")]
#[derive(Debug, Clone, Default)]
pub struct EnclaveOptions {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceState")]
#[derive(Debug, Clone, Default)]
pub struct InstanceState {
    pub code: Option<i32>,
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Reservation")]
#[derive(Debug, Clone, Default)]
pub struct RunInstancesOutput {
    pub reservation_id: Option<String>,
    pub owner_id: Option<String>,
    pub requester_id: Option<String>,
    pub groups: Option<Vec<GroupIdentifier>>,
    pub instances: Option<Vec<Instance>>,
}
