// SPDX-License-Identifier: CC0-1.0

//! The shapes that report a running instance and the work launched over it: the instance
//! itself with its interfaces and options, the reachability analyses run over a network, the
//! Spot fleets and requests that launch instances, and the per-instance reports around them
//! (Verified Access logging, volume modifications, capacity-manager dimensions and the
//! request forms of an import).
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the parent
//! declares this module and re-exports everything in it, so every path that named one of
//! these shapes still resolves. Split off so no file in this crate runs past the project's
//! length limit; each shape is declared from the model exactly as it was before.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Instance")]
#[derive(Debug, Clone, Default)]
pub struct Instance {
    pub architecture: Option<String>,
    pub block_device_mappings: Option<Vec<InstanceBlockDeviceMapping>>,
    pub client_token: Option<String>,
    pub ebs_optimized: Option<bool>,
    pub ena_support: Option<bool>,
    pub hypervisor: Option<String>,
    pub iam_instance_profile: Option<IamInstanceProfile>,
    pub instance_lifecycle: Option<String>,
    pub elastic_gpu_associations: Option<Vec<ElasticGpuAssociation>>,
    pub elastic_inference_accelerator_associations: Option<Vec<ElasticInferenceAcceleratorAssociation>>,
    pub network_interfaces: Option<Vec<InstanceNetworkInterface>>,
    pub outpost_arn: Option<String>,
    pub root_device_name: Option<String>,
    pub root_device_type: Option<String>,
    pub security_groups: Option<Vec<GroupIdentifier>>,
    pub source_dest_check: Option<bool>,
    pub spot_instance_request_id: Option<String>,
    pub sriov_net_support: Option<String>,
    pub state_reason: Option<StateReason>,
    pub tags: Option<Vec<Tag>>,
    pub virtualization_type: Option<String>,
    pub cpu_options: Option<CpuOptions>,
    pub capacity_block_id: Option<String>,
    pub capacity_reservation_id: Option<String>,
    pub capacity_reservation_specification: Option<CapacityReservationSpecificationResponse>,
    pub hibernation_options: Option<HibernationOptions>,
    pub licenses: Option<Vec<LicenseConfiguration>>,
    pub metadata_options: Option<InstanceMetadataOptionsResponse>,
    pub enclave_options: Option<EnclaveOptions>,
    pub boot_mode: Option<String>,
    pub platform_details: Option<String>,
    pub usage_operation: Option<String>,
    pub usage_operation_update_time: Option<::aws_smithy_types::DateTime>,
    pub private_dns_name_options: Option<PrivateDnsNameOptionsResponse>,
    pub ipv6_address: Option<String>,
    pub tpm_support: Option<String>,
    pub maintenance_options: Option<InstanceMaintenanceOptions>,
    pub current_instance_boot_mode: Option<String>,
    pub network_performance_options: Option<InstanceNetworkPerformanceOptions>,
    pub operator: Option<OperatorResponse>,
    pub secondary_interfaces: Option<Vec<InstanceSecondaryInterface>>,
    pub instance_id: Option<String>,
    pub image_id: Option<String>,
    pub state: Option<InstanceState>,
    pub private_dns_name: Option<String>,
    pub public_dns_name: Option<String>,
    pub state_transition_reason: Option<String>,
    pub key_name: Option<String>,
    pub ami_launch_index: Option<i32>,
    pub product_codes: Option<Vec<ProductCode>>,
    pub instance_type: Option<String>,
    pub launch_time: Option<::aws_smithy_types::DateTime>,
    pub placement: Option<Placement>,
    pub kernel_id: Option<String>,
    pub ramdisk_id: Option<String>,
    pub platform: Option<String>,
    pub monitoring: Option<Monitoring>,
    pub subnet_id: Option<String>,
    pub vpc_id: Option<String>,
    pub private_ip_address: Option<String>,
    pub public_ip_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ElasticGpuAssociation")]
#[derive(Debug, Clone, Default)]
pub struct ElasticGpuAssociation {
    pub elastic_gpu_id: Option<String>,
    pub elastic_gpu_association_id: Option<String>,
    pub elastic_gpu_association_state: Option<String>,
    pub elastic_gpu_association_time: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ElasticInferenceAcceleratorAssociation")]
#[derive(Debug, Clone, Default)]
pub struct ElasticInferenceAcceleratorAssociation {
    pub elastic_inference_accelerator_arn: Option<String>,
    pub elastic_inference_accelerator_association_id: Option<String>,
    pub elastic_inference_accelerator_association_state: Option<String>,
    pub elastic_inference_accelerator_association_time: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceNetworkInterface")]
#[derive(Debug, Clone, Default)]
pub struct InstanceNetworkInterface {
    pub association: Option<InstanceNetworkInterfaceAssociation>,
    pub attachment: Option<InstanceNetworkInterfaceAttachment>,
    pub description: Option<String>,
    pub groups: Option<Vec<GroupIdentifier>>,
    pub ipv6_addresses: Option<Vec<InstanceIpv6Address>>,
    pub mac_address: Option<String>,
    pub network_interface_id: Option<String>,
    pub owner_id: Option<String>,
    pub private_dns_name: Option<String>,
    pub private_ip_address: Option<String>,
    pub private_ip_addresses: Option<Vec<InstancePrivateIpAddress>>,
    pub source_dest_check: Option<bool>,
    pub status: Option<String>,
    pub subnet_id: Option<String>,
    pub vpc_id: Option<String>,
    pub interface_type: Option<String>,
    pub ipv4_prefixes: Option<Vec<InstanceIpv4Prefix>>,
    pub ipv6_prefixes: Option<Vec<InstanceIpv6Prefix>>,
    pub connection_tracking_configuration: Option<ConnectionTrackingSpecificationResponse>,
    pub operator: Option<OperatorResponse>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceNetworkInterfaceAssociation")]
#[derive(Debug, Clone, Default)]
pub struct InstanceNetworkInterfaceAssociation {
    pub carrier_ip: Option<String>,
    pub customer_owned_ip: Option<String>,
    pub ip_owner_id: Option<String>,
    pub public_dns_name: Option<String>,
    pub public_ip: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceNetworkInterfaceAttachment")]
#[derive(Debug, Clone, Default)]
pub struct InstanceNetworkInterfaceAttachment {
    pub attach_time: Option<::aws_smithy_types::DateTime>,
    pub attachment_id: Option<String>,
    pub delete_on_termination: Option<bool>,
    pub device_index: Option<i32>,
    pub status: Option<String>,
    pub network_card_index: Option<i32>,
    pub ena_srd_specification: Option<InstanceAttachmentEnaSrdSpecification>,
    pub ena_queue_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceAttachmentEnaSrdSpecification")]
#[derive(Debug, Clone, Default)]
pub struct InstanceAttachmentEnaSrdSpecification {
    pub ena_srd_enabled: Option<bool>,
    pub ena_srd_udp_specification: Option<InstanceAttachmentEnaSrdUdpSpecification>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceAttachmentEnaSrdUdpSpecification")]
#[derive(Debug, Clone, Default)]
pub struct InstanceAttachmentEnaSrdUdpSpecification {
    pub ena_srd_udp_enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstancePrivateIpAddress")]
#[derive(Debug, Clone, Default)]
pub struct InstancePrivateIpAddress {
    pub association: Option<InstanceNetworkInterfaceAssociation>,
    pub primary: Option<bool>,
    pub private_dns_name: Option<String>,
    pub private_ip_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceIpv4Prefix")]
#[derive(Debug, Clone, Default)]
pub struct InstanceIpv4Prefix {
    pub ipv4_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceIpv6Prefix")]
#[derive(Debug, Clone, Default)]
pub struct InstanceIpv6Prefix {
    pub ipv6_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ConnectionTrackingSpecificationResponse")]
#[derive(Debug, Clone, Default)]
pub struct ConnectionTrackingSpecificationResponse {
    pub tcp_established_timeout: Option<i32>,
    pub udp_stream_timeout: Option<i32>,
    pub udp_timeout: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CpuOptions")]
#[derive(Debug, Clone, Default)]
pub struct CpuOptions {
    pub core_count: Option<i32>,
    pub threads_per_core: Option<i32>,
    pub amd_sev_snp: Option<String>,
    pub nested_virtualization: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityReservationSpecificationResponse")]
#[derive(Debug, Clone, Default)]
pub struct CapacityReservationSpecificationResponse {
    pub capacity_reservation_preference: Option<String>,
    pub capacity_reservation_target: Option<CapacityReservationTargetResponse>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#HibernationOptions")]
#[derive(Debug, Clone, Default)]
pub struct HibernationOptions {
    pub configured: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LicenseConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct LicenseConfiguration {
    pub license_configuration_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceMetadataOptionsResponse")]
#[derive(Debug, Clone, Default)]
pub struct InstanceMetadataOptionsResponse {
    pub state: Option<String>,
    pub http_tokens: Option<String>,
    pub http_put_response_hop_limit: Option<i32>,
    pub http_endpoint: Option<String>,
    pub http_protocol_ipv6: Option<String>,
    pub instance_metadata_tags: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PrivateDnsNameOptionsResponse")]
#[derive(Debug, Clone, Default)]
pub struct PrivateDnsNameOptionsResponse {
    pub hostname_type: Option<String>,
    pub enable_resource_name_dns_a_record: Option<bool>,
    pub enable_resource_name_dns_aaaa_record: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceMaintenanceOptions")]
#[derive(Debug, Clone, Default)]
pub struct InstanceMaintenanceOptions {
    pub auto_recovery: Option<String>,
    pub reboot_migration: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceNetworkPerformanceOptions")]
#[derive(Debug, Clone, Default)]
pub struct InstanceNetworkPerformanceOptions {
    pub bandwidth_weighting: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceSecondaryInterface")]
#[derive(Debug, Clone, Default)]
pub struct InstanceSecondaryInterface {
    pub attachment: Option<InstanceSecondaryInterfaceAttachment>,
    pub mac_address: Option<String>,
    pub secondary_interface_id: Option<String>,
    pub owner_id: Option<String>,
    pub private_ip_addresses: Option<Vec<InstanceSecondaryInterfacePrivateIpAddress>>,
    pub source_dest_check: Option<bool>,
    pub status: Option<String>,
    pub secondary_subnet_id: Option<String>,
    pub secondary_network_id: Option<String>,
    pub interface_type: Option<String>,
    pub ipv6_addresses: Option<Vec<InstanceSecondaryInterfaceIpv6Address>>,
    pub vlan_mode: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceSecondaryInterfaceAttachment")]
#[derive(Debug, Clone, Default)]
pub struct InstanceSecondaryInterfaceAttachment {
    pub attach_time: Option<::aws_smithy_types::DateTime>,
    pub attachment_id: Option<String>,
    pub delete_on_termination: Option<bool>,
    pub device_index: Option<i32>,
    pub status: Option<String>,
    pub network_card_index: Option<i32>,
    pub ena_queue_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceSecondaryInterfacePrivateIpAddress")]
#[derive(Debug, Clone, Default)]
pub struct InstanceSecondaryInterfacePrivateIpAddress {
    pub private_ip_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceSecondaryInterfaceIpv6Address")]
#[derive(Debug, Clone, Default)]
pub struct InstanceSecondaryInterfaceIpv6Address {
    pub ipv6_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Monitoring")]
#[derive(Debug, Clone, Default)]
pub struct Monitoring {
    pub metric_category_ids: Option<Vec<String>>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RegisteredInstance")]
#[derive(Debug, Clone, Default)]
pub struct RegisteredInstance {
    pub instance_id: Option<String>,
    pub sql_server_license_usage: Option<String>,
    pub ha_status: Option<String>,
    pub processing_status: Option<String>,
    pub last_updated_time: Option<::aws_smithy_types::DateTime>,
    pub sql_server_credentials: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceStatusEvent")]
#[derive(Debug, Clone, Default)]
pub struct InstanceStatusEvent {
    pub instance_event_id: Option<String>,
    pub code: Option<String>,
    pub description: Option<String>,
    pub not_after: Option<::aws_smithy_types::DateTime>,
    pub not_before: Option<::aws_smithy_types::DateTime>,
    pub not_before_deadline: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NetworkInsightsAccessScopeAnalysis")]
#[derive(Debug, Clone, Default)]
pub struct NetworkInsightsAccessScopeAnalysis {
    pub network_insights_access_scope_analysis_id: Option<String>,
    pub network_insights_access_scope_analysis_arn: Option<String>,
    pub network_insights_access_scope_id: Option<String>,
    pub status: Option<String>,
    pub status_message: Option<String>,
    pub warning_message: Option<String>,
    pub start_date: Option<::aws_smithy_types::DateTime>,
    pub end_date: Option<::aws_smithy_types::DateTime>,
    pub findings_found: Option<String>,
    pub analyzed_eni_count: Option<i32>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#NetworkInsightsAnalysis")]
#[derive(Debug, Clone, Default)]
pub struct NetworkInsightsAnalysis {
    pub network_insights_analysis_id: Option<String>,
    pub network_insights_analysis_arn: Option<String>,
    pub network_insights_path_id: Option<String>,
    pub additional_accounts: Option<Vec<String>>,
    pub filter_in_arns: Option<Vec<String>>,
    pub filter_out_arns: Option<Vec<String>>,
    pub start_date: Option<::aws_smithy_types::DateTime>,
    pub status: Option<String>,
    pub status_message: Option<String>,
    pub warning_message: Option<String>,
    pub network_path_found: Option<bool>,
    pub forward_path_components: Option<Vec<PathComponent>>,
    pub return_path_components: Option<Vec<PathComponent>>,
    pub explanations: Option<Vec<Explanation>>,
    pub alternate_path_hints: Option<Vec<AlternatePathHint>>,
    pub suggested_accounts: Option<Vec<String>>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PathComponent")]
#[derive(Debug, Clone, Default)]
pub struct PathComponent {
    pub sequence_number: Option<i32>,
    pub acl_rule: Option<AnalysisAclRule>,
    pub attached_to: Option<AnalysisComponent>,
    pub component: Option<AnalysisComponent>,
    pub destination_vpc: Option<AnalysisComponent>,
    pub outbound_header: Option<AnalysisPacketHeader>,
    pub inbound_header: Option<AnalysisPacketHeader>,
    pub route_table_route: Option<AnalysisRouteTableRoute>,
    pub security_group_rule: Option<AnalysisSecurityGroupRule>,
    pub source_vpc: Option<AnalysisComponent>,
    pub subnet: Option<AnalysisComponent>,
    pub vpc: Option<AnalysisComponent>,
    pub additional_details: Option<Vec<AdditionalDetail>>,
    pub transit_gateway: Option<AnalysisComponent>,
    pub transit_gateway_route_table_route: Option<TransitGatewayRouteTableRoute>,
    pub transit_gateway_policy_table_entry: Option<AnalysisTransitGatewayPolicyTableEntry>,
    pub explanations: Option<Vec<Explanation>>,
    pub elastic_load_balancer_listener: Option<AnalysisComponent>,
    pub firewall_stateless_rule: Option<FirewallStatelessRule>,
    pub firewall_stateful_rule: Option<FirewallStatefulRule>,
    pub service_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisAclRule")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisAclRule {
    pub cidr: Option<String>,
    pub egress: Option<bool>,
    pub port_range: Option<PortRange>,
    pub protocol: Option<String>,
    pub rule_action: Option<String>,
    pub rule_number: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisComponent")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisComponent {
    pub id: Option<String>,
    pub arn: Option<String>,
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisPacketHeader")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisPacketHeader {
    pub destination_addresses: Option<Vec<String>>,
    pub destination_port_ranges: Option<Vec<PortRange>>,
    pub protocol: Option<String>,
    pub source_addresses: Option<Vec<String>>,
    pub source_port_ranges: Option<Vec<PortRange>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisRouteTableRoute")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisRouteTableRoute {
    pub destination_cidr: Option<String>,
    pub destination_prefix_list_id: Option<String>,
    pub egress_only_internet_gateway_id: Option<String>,
    pub gateway_id: Option<String>,
    pub instance_id: Option<String>,
    pub nat_gateway_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub origin: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub vpc_peering_connection_id: Option<String>,
    pub state: Option<String>,
    pub carrier_gateway_id: Option<String>,
    pub core_network_arn: Option<String>,
    pub local_gateway_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisSecurityGroupRule")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisSecurityGroupRule {
    pub cidr: Option<String>,
    pub direction: Option<String>,
    pub security_group_id: Option<String>,
    pub port_range: Option<PortRange>,
    pub prefix_list_id: Option<String>,
    pub protocol: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AdditionalDetail")]
#[derive(Debug, Clone, Default)]
pub struct AdditionalDetail {
    pub additional_detail_type: Option<String>,
    pub component: Option<AnalysisComponent>,
    pub vpc_endpoint_service: Option<AnalysisComponent>,
    pub rule_options: Option<Vec<RuleOption>>,
    pub rule_group_type_pairs: Option<Vec<RuleGroupTypePair>>,
    pub rule_group_rule_options_pairs: Option<Vec<RuleGroupRuleOptionsPair>>,
    pub service_name: Option<String>,
    pub load_balancers: Option<Vec<AnalysisComponent>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RuleOption")]
#[derive(Debug, Clone, Default)]
pub struct RuleOption {
    pub keyword: Option<String>,
    pub settings: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RuleGroupTypePair")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupTypePair {
    pub rule_group_arn: Option<String>,
    pub rule_group_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RuleGroupRuleOptionsPair")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupRuleOptionsPair {
    pub rule_group_arn: Option<String>,
    pub rule_options: Option<Vec<RuleOption>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayRouteTableRoute")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayRouteTableRoute {
    pub destination_cidr: Option<String>,
    pub state: Option<String>,
    pub route_origin: Option<String>,
    pub prefix_list_id: Option<String>,
    pub attachment_id: Option<String>,
    pub resource_id: Option<String>,
    pub resource_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisTransitGatewayPolicyTableEntry")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisTransitGatewayPolicyTableEntry {
    pub rule_number: Option<i32>,
    pub protocol: Option<String>,
    pub source_cidr: Option<String>,
    pub destination_cidr: Option<String>,
    pub source_port_range: Option<PortRange>,
    pub destination_port_range: Option<PortRange>,
    pub target_route_table_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Explanation")]
#[derive(Debug, Clone, Default)]
pub struct Explanation {
    pub acl: Option<AnalysisComponent>,
    pub acl_rule: Option<AnalysisAclRule>,
    pub address: Option<String>,
    pub addresses: Option<Vec<String>>,
    pub attached_to: Option<AnalysisComponent>,
    pub availability_zones: Option<Vec<String>>,
    pub availability_zone_ids: Option<Vec<String>>,
    pub cidrs: Option<Vec<String>>,
    pub component: Option<AnalysisComponent>,
    pub customer_gateway: Option<AnalysisComponent>,
    pub destination: Option<AnalysisComponent>,
    pub destination_vpc: Option<AnalysisComponent>,
    pub direction: Option<String>,
    pub explanation_code: Option<String>,
    pub ingress_route_table: Option<AnalysisComponent>,
    pub internet_gateway: Option<AnalysisComponent>,
    pub load_balancer_arn: Option<String>,
    pub classic_load_balancer_listener: Option<AnalysisLoadBalancerListener>,
    pub load_balancer_listener_port: Option<i32>,
    pub load_balancer_target: Option<AnalysisLoadBalancerTarget>,
    pub load_balancer_target_group: Option<AnalysisComponent>,
    pub load_balancer_target_groups: Option<Vec<AnalysisComponent>>,
    pub load_balancer_target_port: Option<i32>,
    pub elastic_load_balancer_listener: Option<AnalysisComponent>,
    pub missing_component: Option<String>,
    pub nat_gateway: Option<AnalysisComponent>,
    pub network_interface: Option<AnalysisComponent>,
    pub packet_field: Option<String>,
    pub vpc_peering_connection: Option<AnalysisComponent>,
    pub port: Option<i32>,
    pub port_ranges: Option<Vec<PortRange>>,
    pub prefix_list: Option<AnalysisComponent>,
    pub protocols: Option<Vec<String>>,
    pub route_table_route: Option<AnalysisRouteTableRoute>,
    pub route_table: Option<AnalysisComponent>,
    pub security_group: Option<AnalysisComponent>,
    pub security_group_rule: Option<AnalysisSecurityGroupRule>,
    pub security_groups: Option<Vec<AnalysisComponent>>,
    pub source_vpc: Option<AnalysisComponent>,
    pub state: Option<String>,
    pub subnet: Option<AnalysisComponent>,
    pub subnet_route_table: Option<AnalysisComponent>,
    pub vpc: Option<AnalysisComponent>,
    pub vpc_endpoint: Option<AnalysisComponent>,
    pub vpn_connection: Option<AnalysisComponent>,
    pub vpn_gateway: Option<AnalysisComponent>,
    pub transit_gateway: Option<AnalysisComponent>,
    pub transit_gateway_route_table: Option<AnalysisComponent>,
    pub transit_gateway_route_table_route: Option<TransitGatewayRouteTableRoute>,
    pub transit_gateway_policy_table: Option<AnalysisComponent>,
    pub transit_gateway_policy_table_entry: Option<AnalysisTransitGatewayPolicyTableEntry>,
    pub transit_gateway_attachment: Option<AnalysisComponent>,
    pub component_account: Option<String>,
    pub component_region: Option<String>,
    pub firewall_stateless_rule: Option<FirewallStatelessRule>,
    pub firewall_stateful_rule: Option<FirewallStatefulRule>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisLoadBalancerListener")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisLoadBalancerListener {
    pub load_balancer_port: Option<i32>,
    pub instance_port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AnalysisLoadBalancerTarget")]
#[derive(Debug, Clone, Default)]
pub struct AnalysisLoadBalancerTarget {
    pub address: Option<String>,
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub instance: Option<AnalysisComponent>,
    pub port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#FirewallStatelessRule")]
#[derive(Debug, Clone, Default)]
pub struct FirewallStatelessRule {
    pub rule_group_arn: Option<String>,
    pub sources: Option<Vec<String>>,
    pub destinations: Option<Vec<String>>,
    pub source_ports: Option<Vec<PortRange>>,
    pub destination_ports: Option<Vec<PortRange>>,
    pub protocols: Option<Vec<i32>>,
    pub rule_action: Option<String>,
    pub priority: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#FirewallStatefulRule")]
#[derive(Debug, Clone, Default)]
pub struct FirewallStatefulRule {
    pub rule_group_arn: Option<String>,
    pub sources: Option<Vec<String>>,
    pub destinations: Option<Vec<String>>,
    pub source_ports: Option<Vec<PortRange>>,
    pub destination_ports: Option<Vec<PortRange>>,
    pub protocol: Option<String>,
    pub rule_action: Option<String>,
    pub direction: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#AlternatePathHint")]
#[derive(Debug, Clone, Default)]
pub struct AlternatePathHint {
    pub component_id: Option<String>,
    pub component_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#PublicIpv4PoolRange")]
#[derive(Debug, Clone, Default)]
pub struct PublicIpv4PoolRange {
    pub first_address: Option<String>,
    pub last_address: Option<String>,
    pub address_count: Option<i32>,
    pub available_address_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RecurringCharge")]
#[derive(Debug, Clone, Default)]
pub struct RecurringCharge {
    pub amount: Option<f64>,
    pub frequency: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ReservedInstancesConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct ReservedInstancesConfiguration {
    pub availability_zone: Option<String>,
    pub instance_count: Option<i32>,
    pub instance_type: Option<String>,
    pub platform: Option<String>,
    pub scope: Option<String>,
    pub availability_zone_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ScheduledInstanceRecurrence")]
#[derive(Debug, Clone, Default)]
pub struct ScheduledInstanceRecurrence {
    pub frequency: Option<String>,
    pub interval: Option<i32>,
    pub occurrence_day_set: Option<Vec<i32>>,
    pub occurrence_relative_to_end: Option<bool>,
    pub occurrence_unit: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ScheduledInstance")]
#[derive(Debug, Clone, Default)]
pub struct ScheduledInstance {
    pub availability_zone: Option<String>,
    pub create_date: Option<::aws_smithy_types::DateTime>,
    pub hourly_price: Option<String>,
    pub instance_count: Option<i32>,
    pub instance_type: Option<String>,
    pub network_platform: Option<String>,
    pub next_slot_start_time: Option<::aws_smithy_types::DateTime>,
    pub platform: Option<String>,
    pub previous_slot_end_time: Option<::aws_smithy_types::DateTime>,
    pub recurrence: Option<ScheduledInstanceRecurrence>,
    pub scheduled_instance_id: Option<String>,
    pub slot_duration_in_hours: Option<i32>,
    pub term_end_date: Option<::aws_smithy_types::DateTime>,
    pub term_start_date: Option<::aws_smithy_types::DateTime>,
    pub total_scheduled_instance_hours: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#MaxRulesUpdate")]
#[derive(Debug, Clone, Default)]
pub struct MaxRulesUpdate {
    pub value: Option<i32>,
    pub status: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CreateVolumePermission")]
#[derive(Debug, Clone, Default)]
pub struct CreateVolumePermission {
    pub user_id: Option<String>,
    pub group: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotFleetRequestConfigData")]
#[derive(Debug, Clone, Default)]
pub struct SpotFleetRequestConfigData {
    pub allocation_strategy: Option<String>,
    pub on_demand_allocation_strategy: Option<String>,
    pub spot_maintenance_strategies: Option<SpotMaintenanceStrategies>,
    pub client_token: Option<String>,
    pub excess_capacity_termination_policy: Option<String>,
    pub fulfilled_capacity: Option<f64>,
    pub on_demand_fulfilled_capacity: Option<f64>,
    pub iam_fleet_role: String,
    pub launch_specifications: Option<Vec<SpotFleetLaunchSpecification>>,
    pub launch_template_configs: Option<Vec<LaunchTemplateConfig>>,
    pub spot_price: Option<String>,
    pub target_capacity: i32,
    pub on_demand_target_capacity: Option<i32>,
    pub on_demand_max_total_price: Option<String>,
    pub spot_max_total_price: Option<String>,
    pub terminate_instances_with_expiration: Option<bool>,
    pub r#type: Option<String>,
    pub valid_from: Option<::aws_smithy_types::DateTime>,
    pub valid_until: Option<::aws_smithy_types::DateTime>,
    pub replace_unhealthy_instances: Option<bool>,
    pub instance_interruption_behavior: Option<String>,
    pub load_balancers_config: Option<LoadBalancersConfig>,
    pub instance_pools_to_use_count: Option<i32>,
    pub context: Option<String>,
    pub target_capacity_unit_type: Option<String>,
    pub tag_specifications: Option<Vec<TagSpecification>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotMaintenanceStrategies")]
#[derive(Debug, Clone, Default)]
pub struct SpotMaintenanceStrategies {
    pub capacity_rebalance: Option<SpotCapacityRebalance>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotCapacityRebalance")]
#[derive(Debug, Clone, Default)]
pub struct SpotCapacityRebalance {
    pub replacement_strategy: Option<String>,
    pub termination_delay: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotFleetLaunchSpecification")]
#[derive(Debug, Clone, Default)]
pub struct SpotFleetLaunchSpecification {
    pub addressing_type: Option<String>,
    pub block_device_mappings: Option<Vec<BlockDeviceMapping>>,
    pub ebs_optimized: Option<bool>,
    pub iam_instance_profile: Option<IamInstanceProfileSpecification>,
    pub image_id: Option<String>,
    pub instance_type: Option<String>,
    pub kernel_id: Option<String>,
    pub key_name: Option<String>,
    pub monitoring: Option<SpotFleetMonitoring>,
    pub network_interfaces: Option<Vec<InstanceNetworkInterfaceSpecification>>,
    pub placement: Option<SpotPlacement>,
    pub ramdisk_id: Option<String>,
    pub spot_price: Option<String>,
    pub subnet_id: Option<String>,
    pub user_data: Option<String>,
    pub weighted_capacity: Option<f64>,
    pub tag_specifications: Option<Vec<SpotFleetTagSpecification>>,
    pub instance_requirements: Option<InstanceRequirements>,
    pub security_groups: Option<Vec<GroupIdentifier>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotFleetMonitoring")]
#[derive(Debug, Clone, Default)]
pub struct SpotFleetMonitoring {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceNetworkInterfaceSpecification")]
#[derive(Debug, Clone, Default)]
pub struct InstanceNetworkInterfaceSpecification {
    pub associate_public_ip_address: Option<bool>,
    pub delete_on_termination: Option<bool>,
    pub description: Option<String>,
    pub device_index: Option<i32>,
    pub groups: Option<Vec<String>>,
    pub ipv6_address_count: Option<i32>,
    pub ipv6_addresses: Option<Vec<InstanceIpv6Address>>,
    pub network_interface_id: Option<String>,
    pub private_ip_address: Option<String>,
    pub private_ip_addresses: Option<Vec<PrivateIpAddressSpecification>>,
    pub secondary_private_ip_address_count: Option<i32>,
    pub subnet_id: Option<String>,
    pub associate_carrier_ip_address: Option<bool>,
    pub interface_type: Option<String>,
    pub network_card_index: Option<i32>,
    pub ipv4_prefixes: Option<Vec<Ipv4PrefixSpecificationRequest>>,
    pub ipv4_prefix_count: Option<i32>,
    pub ipv6_prefixes: Option<Vec<Ipv6PrefixSpecificationRequest>>,
    pub ipv6_prefix_count: Option<i32>,
    pub primary_ipv6: Option<bool>,
    pub ena_srd_specification: Option<EnaSrdSpecificationRequest>,
    pub connection_tracking_specification: Option<ConnectionTrackingSpecificationRequest>,
    pub ena_queue_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotPlacement")]
#[derive(Debug, Clone, Default)]
pub struct SpotPlacement {
    pub availability_zone: Option<String>,
    pub group_name: Option<String>,
    pub tenancy: Option<String>,
    pub availability_zone_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotFleetTagSpecification")]
#[derive(Debug, Clone, Default)]
pub struct SpotFleetTagSpecification {
    pub resource_type: Option<String>,
    pub tags: Option<Vec<Tag>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LaunchTemplateConfig")]
#[derive(Debug, Clone, Default)]
pub struct LaunchTemplateConfig {
    pub launch_template_specification: Option<FleetLaunchTemplateSpecification>,
    pub overrides: Option<Vec<LaunchTemplateOverrides>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LaunchTemplateOverrides")]
#[derive(Debug, Clone, Default)]
pub struct LaunchTemplateOverrides {
    pub instance_type: Option<String>,
    pub spot_price: Option<String>,
    pub subnet_id: Option<String>,
    pub availability_zone: Option<String>,
    pub weighted_capacity: Option<f64>,
    pub priority: Option<f64>,
    pub instance_requirements: Option<InstanceRequirements>,
    pub availability_zone_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LoadBalancersConfig")]
#[derive(Debug, Clone, Default)]
pub struct LoadBalancersConfig {
    pub classic_load_balancers_config: Option<ClassicLoadBalancersConfig>,
    pub target_groups_config: Option<TargetGroupsConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ClassicLoadBalancersConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClassicLoadBalancersConfig {
    pub classic_load_balancers: Option<Vec<ClassicLoadBalancer>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ClassicLoadBalancer")]
#[derive(Debug, Clone, Default)]
pub struct ClassicLoadBalancer {
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TargetGroupsConfig")]
#[derive(Debug, Clone, Default)]
pub struct TargetGroupsConfig {
    pub target_groups: Option<Vec<TargetGroup>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TargetGroup")]
#[derive(Debug, Clone, Default)]
pub struct TargetGroup {
    pub arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotInstanceRequest")]
#[derive(Debug, Clone, Default)]
pub struct SpotInstanceRequest {
    pub actual_block_hourly_price: Option<String>,
    pub availability_zone_group: Option<String>,
    pub block_duration_minutes: Option<i32>,
    pub create_time: Option<::aws_smithy_types::DateTime>,
    pub fault: Option<SpotInstanceStateFault>,
    pub instance_id: Option<String>,
    pub launch_group: Option<String>,
    pub launch_specification: Option<LaunchSpecification>,
    pub launched_availability_zone: Option<String>,
    pub launched_availability_zone_id: Option<String>,
    pub product_description: Option<String>,
    pub spot_instance_request_id: Option<String>,
    pub spot_price: Option<String>,
    pub state: Option<String>,
    pub status: Option<SpotInstanceStatus>,
    pub tags: Option<Vec<Tag>>,
    pub r#type: Option<String>,
    pub valid_from: Option<::aws_smithy_types::DateTime>,
    pub valid_until: Option<::aws_smithy_types::DateTime>,
    pub instance_interruption_behavior: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#LaunchSpecification")]
#[derive(Debug, Clone, Default)]
pub struct LaunchSpecification {
    pub user_data: Option<String>,
    pub addressing_type: Option<String>,
    pub block_device_mappings: Option<Vec<BlockDeviceMapping>>,
    pub ebs_optimized: Option<bool>,
    pub iam_instance_profile: Option<IamInstanceProfileSpecification>,
    pub image_id: Option<String>,
    pub instance_type: Option<String>,
    pub kernel_id: Option<String>,
    pub key_name: Option<String>,
    pub network_interfaces: Option<Vec<InstanceNetworkInterfaceSpecification>>,
    pub placement: Option<SpotPlacement>,
    pub ramdisk_id: Option<String>,
    pub subnet_id: Option<String>,
    pub security_groups: Option<Vec<GroupIdentifier>>,
    pub monitoring: Option<RunInstancesMonitoringEnabled>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RunInstancesMonitoringEnabled")]
#[derive(Debug, Clone, Default)]
pub struct RunInstancesMonitoringEnabled {
    pub metric_category_ids: Option<Vec<String>>,
    pub enabled: bool,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SpotInstanceStatus")]
#[derive(Debug, Clone, Default)]
pub struct SpotInstanceStatus {
    pub code: Option<String>,
    pub message: Option<String>,
    pub update_time: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessInstanceLoggingConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessInstanceLoggingConfiguration {
    pub verified_access_instance_id: Option<String>,
    pub access_logs: Option<VerifiedAccessLogs>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessLogs")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessLogs {
    pub s3: Option<VerifiedAccessLogS3Destination>,
    pub cloud_watch_logs: Option<VerifiedAccessLogCloudWatchLogsDestination>,
    pub kinesis_data_firehose: Option<VerifiedAccessLogKinesisDataFirehoseDestination>,
    pub log_version: Option<String>,
    pub include_trust_context: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessLogS3Destination")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessLogS3Destination {
    pub enabled: Option<bool>,
    pub delivery_status: Option<VerifiedAccessLogDeliveryStatus>,
    pub bucket_name: Option<String>,
    pub prefix: Option<String>,
    pub bucket_owner: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessLogDeliveryStatus")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessLogDeliveryStatus {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessLogCloudWatchLogsDestination")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessLogCloudWatchLogsDestination {
    pub enabled: Option<bool>,
    pub delivery_status: Option<VerifiedAccessLogDeliveryStatus>,
    pub log_group: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VerifiedAccessLogKinesisDataFirehoseDestination")]
#[derive(Debug, Clone, Default)]
pub struct VerifiedAccessLogKinesisDataFirehoseDestination {
    pub enabled: Option<bool>,
    pub delivery_status: Option<VerifiedAccessLogDeliveryStatus>,
    pub delivery_stream: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VolumeModification")]
#[derive(Debug, Clone, Default)]
pub struct VolumeModification {
    pub volume_id: Option<String>,
    pub modification_state: Option<String>,
    pub status_message: Option<String>,
    pub target_size: Option<i32>,
    pub target_iops: Option<i32>,
    pub target_volume_type: Option<String>,
    pub target_throughput: Option<i32>,
    pub target_multi_attach_enabled: Option<bool>,
    pub original_size: Option<i32>,
    pub original_iops: Option<i32>,
    pub original_volume_type: Option<String>,
    pub original_throughput: Option<i32>,
    pub original_multi_attach_enabled: Option<bool>,
    pub progress: Option<i64>,
    pub start_time: Option<::aws_smithy_types::DateTime>,
    pub end_time: Option<::aws_smithy_types::DateTime>,
    pub operator: Option<OperatorResponse>,
    pub original_multi_availability_zone_configuration: Option<MultiAvailabilityZoneVolumeConfiguration>,
    pub target_multi_availability_zone_configuration: Option<MultiAvailabilityZoneVolumeConfiguration>,
    pub target_trim_on_attach: Option<String>,
    pub original_trim_on_attach: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VpcBlockPublicAccessOptions")]
#[derive(Debug, Clone, Default)]
pub struct VpcBlockPublicAccessOptions {
    pub aws_account_id: Option<String>,
    pub aws_region: Option<String>,
    pub state: Option<String>,
    pub internet_gateway_block_mode: Option<String>,
    pub reason: Option<String>,
    pub last_update_timestamp: Option<::aws_smithy_types::DateTime>,
    pub managed_by: Option<String>,
    pub exclusions_allowed: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SuccessfulSuppressionResponseObject")]
#[derive(Debug, Clone, Default)]
pub struct SuccessfulSuppressionResponseObject {
    pub instance_id: Option<String>,
    pub suppress_at: Option<::aws_smithy_types::DateTime>,
    pub resume_at: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#UnsuccessfulSuppressionResponseObject")]
#[derive(Debug, Clone, Default)]
pub struct UnsuccessfulSuppressionResponseObject {
    pub instance_id: Option<String>,
    pub suppress_at: Option<::aws_smithy_types::DateTime>,
    pub resume_at: Option<::aws_smithy_types::DateTime>,
    pub reason: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RouteServerPropagation")]
#[derive(Debug, Clone, Default)]
pub struct RouteServerPropagation {
    pub route_server_id: Option<String>,
    pub route_table_id: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayPropagation")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayPropagation {
    pub transit_gateway_attachment_id: Option<String>,
    pub resource_id: Option<String>,
    pub resource_type: Option<String>,
    pub transit_gateway_route_table_id: Option<String>,
    pub state: Option<String>,
    pub transit_gateway_route_table_announcement_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityManagerCondition")]
#[derive(Debug, Clone, Default)]
pub struct CapacityManagerCondition {
    pub dimension_condition: Option<DimensionCondition>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#DimensionCondition")]
#[derive(Debug, Clone, Default)]
pub struct DimensionCondition {
    pub dimension: Option<String>,
    pub comparison: Option<String>,
    pub values: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityManagerDimension")]
#[derive(Debug, Clone, Default)]
pub struct CapacityManagerDimension {
    pub resource_region: Option<String>,
    pub availability_zone_id: Option<String>,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub instance_family: Option<String>,
    pub instance_type: Option<String>,
    pub instance_platform: Option<String>,
    pub reservation_arn: Option<String>,
    pub reservation_id: Option<String>,
    pub reservation_type: Option<String>,
    pub reservation_create_timestamp: Option<::aws_smithy_types::DateTime>,
    pub reservation_start_timestamp: Option<::aws_smithy_types::DateTime>,
    pub reservation_end_timestamp: Option<::aws_smithy_types::DateTime>,
    pub reservation_end_date_type: Option<String>,
    pub tenancy: Option<String>,
    pub reservation_state: Option<String>,
    pub reservation_instance_match_criteria: Option<String>,
    pub reservation_unused_financial_owner: Option<String>,
    pub tags: Option<Vec<CapacityManagerTagDimension>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityManagerTagDimension")]
#[derive(Debug, Clone, Default)]
pub struct CapacityManagerTagDimension {
    pub key: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityManagerMonitoredTagKey")]
#[derive(Debug, Clone, Default)]
pub struct CapacityManagerMonitoredTagKey {
    pub tag_key: Option<String>,
    pub status: Option<String>,
    pub status_message: Option<String>,
    pub capacity_manager_provided: Option<bool>,
    pub earliest_datapoint_timestamp: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceRequirementsWithMetadataRequest")]
#[derive(Debug, Clone, Default)]
pub struct InstanceRequirementsWithMetadataRequest {
    pub architecture_types: Option<Vec<String>>,
    pub virtualization_types: Option<Vec<String>>,
    pub instance_requirements: Option<InstanceRequirementsRequest>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceFamilyCreditSpecification")]
#[derive(Debug, Clone, Default)]
pub struct InstanceFamilyCreditSpecification {
    pub instance_family: Option<String>,
    pub cpu_credits: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#Purchase")]
#[derive(Debug, Clone, Default)]
pub struct Purchase {
    pub currency_code: Option<String>,
    pub duration: Option<i32>,
    pub host_id_set: Option<Vec<String>>,
    pub host_reservation_id: Option<String>,
    pub hourly_price: Option<String>,
    pub instance_family: Option<String>,
    pub payment_option: Option<String>,
    pub upfront_price: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IpamPolicyDocument")]
#[derive(Debug, Clone, Default)]
pub struct IpamPolicyDocument {
    pub ipam_policy_id: Option<String>,
    pub locale: Option<String>,
    pub resource_type: Option<String>,
    pub allocation_rules: Option<Vec<IpamPolicyAllocationRule>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IpamPolicyAllocationRule")]
#[derive(Debug, Clone, Default)]
pub struct IpamPolicyAllocationRule {
    pub source_ipam_pool_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#IpamResourceCidr")]
#[derive(Debug, Clone, Default)]
pub struct IpamResourceCidr {
    pub ipam_id: Option<String>,
    pub ipam_scope_id: Option<String>,
    pub ipam_pool_id: Option<String>,
    pub resource_region: Option<String>,
    pub resource_owner_id: Option<String>,
    pub resource_id: Option<String>,
    pub resource_name: Option<String>,
    pub resource_cidr: Option<String>,
    pub resource_type: Option<String>,
    pub resource_tags: Option<Vec<IpamResourceTag>>,
    pub ip_usage: Option<f64>,
    pub compliance_status: Option<String>,
    pub management_state: Option<String>,
    pub overlap_status: Option<String>,
    pub vpc_id: Option<String>,
    pub availability_zone_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ManagedResourceVisibilitySettings")]
#[derive(Debug, Clone, Default)]
pub struct ManagedResourceVisibilitySettings {
    pub default_visibility: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#TransitGatewayNatRule")]
#[derive(Debug, Clone, Default)]
pub struct TransitGatewayNatRule {
    pub rule_number: Option<i32>,
    pub match_source_cidr: Option<String>,
    pub nat_cidr: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#ClientData")]
#[derive(Debug, Clone, Default)]
pub struct ClientData {
    pub comment: Option<String>,
    pub upload_end: Option<::aws_smithy_types::DateTime>,
    pub upload_size: Option<f64>,
    pub upload_start: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#UserBucket")]
#[derive(Debug, Clone, Default)]
pub struct UserBucket {
    pub s3_bucket: Option<String>,
    pub s3_key: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#DiskImageDetail")]
#[derive(Debug, Clone, Default)]
pub struct DiskImageDetail {
    pub format: String,
    pub bytes: i64,
    pub import_manifest_url: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#VolumeDetail")]
#[derive(Debug, Clone, Default)]
pub struct VolumeDetail {
    pub size: i64,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#EnclaveOptionsRequest")]
#[derive(Debug, Clone, Default)]
pub struct EnclaveOptionsRequest {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#CapacityReservationSpecification")]
#[derive(Debug, Clone, Default)]
pub struct CapacityReservationSpecification {
    pub capacity_reservation_preference: Option<String>,
    pub capacity_reservation_target: Option<CapacityReservationTarget>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RemoveIpamOperatingRegion")]
#[derive(Debug, Clone, Default)]
pub struct RemoveIpamOperatingRegion {
    pub region_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceMonitoring")]
#[derive(Debug, Clone, Default)]
pub struct InstanceMonitoring {
    pub instance_id: Option<String>,
    pub monitoring: Option<Monitoring>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#RevokedSecurityGroupRule")]
#[derive(Debug, Clone, Default)]
pub struct RevokedSecurityGroupRule {
    pub security_group_rule_id: Option<String>,
    pub group_id: Option<String>,
    pub is_egress: Option<bool>,
    pub ip_protocol: Option<String>,
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
    pub cidr_ipv4: Option<String>,
    pub cidr_ipv6: Option<String>,
    pub prefix_list_id: Option<String>,
    pub referenced_group_id: Option<String>,
    pub description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#InstanceStateChange")]
#[derive(Debug, Clone, Default)]
pub struct InstanceStateChange {
    pub instance_id: Option<String>,
    pub current_state: Option<InstanceState>,
    pub previous_state: Option<InstanceState>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.ec2#SecurityGroupRuleDescription")]
#[derive(Debug, Clone, Default)]
pub struct SecurityGroupRuleDescription {
    pub security_group_rule_id: Option<String>,
    pub description: Option<String>,
}
