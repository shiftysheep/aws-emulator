// SPDX-License-Identifier: CC0-1.0

//! The ROUTING ENDPOINT of a DB cluster group: the ONE resolution of the placement and settings
//! a request asks for, shared by `CreateDBClusterGroup` and `ModifyDBClusterGroup`.
//!
//! "When you enable routing, you must specify `VpcSubnetIds` in
//! `RoutingEndpointConfiguration`" — and WHICH VPC and WHICH Availability Zone each named subnet
//! belongs to are the facts of the service that OWNS subnets, so both front doors resolve them
//! the same way, against the same records ([`super::ec2_subnets`]), before anything is written.
//! Holding that reading in one place is what keeps a group created with routing and a group
//! routing was turned on for from being placed by two different rules.

use super::*;

/// How `RoutingEndpointConfiguration`'s members are named in a refusal, as the request writes
/// them.
const ROUTING_SUBNETS_MEMBER: &str = "RoutingEndpointConfiguration.VpcSubnetIds";
const ROUTING_SECURITY_GROUPS_MEMBER: &str = "RoutingEndpointConfiguration.VpcSecurityGroupIds";
const ROUTING_PARAMETERS_MEMBER: &str = "RoutingEndpointConfiguration.Parameters";

/// What a request said about the routing endpoint, with each member already taken off the
/// modelled `RoutingEndpointConfiguration` so this module names no one operation's input shape.
#[derive(Debug, Default)]
pub struct RequestedRoutingEndpoint {
    /// `VpcSubnetIds`: "the IDs of the subnets in which to create the routing endpoint".
    pub vpc_subnet_ids: Vec<String>,
    /// `VpcSecurityGroupIds`: the groups to associate it with, or none for "the default
    /// security group for the VPC".
    pub vpc_security_group_ids: Vec<String>,
    /// `NetworkType`, or `None` for the member's own "Default: `IPV4`".
    pub network_type: Option<String>,
    /// `Parameters`: "the routing parameters to set, as name-value pairs".
    pub parameters: ::std::collections::BTreeMap<String, String>,
}

/// How a routing-endpoint request is refused: the KIND of refusal it earns, which each handler
/// answers through its own error channel — the Query API common errors for a request whose own
/// values are at fault, and the modelled `InvalidSubnet` for a subnet no routing endpoint can be
/// placed in.
#[derive(Debug)]
pub enum RoutingRefusal {
    /// A value outside what its own member publishes.
    InvalidParameterValue(String),
    /// Members of one request that cannot hold together.
    InvalidParameterCombination(String),
    /// "The requested subnet is invalid" — the modelled fault both front doors declare.
    InvalidSubnet(String),
}

/// The placement a routing endpoint answers in, resolved against the services that own subnets
/// and security groups: what a handler stores on the group's
/// [`RoutingEndpointRecord`].
#[derive(Debug)]
pub struct ResolvedRoutingEndpoint {
    pub vpc_subnet_ids: Vec<String>,
    pub vpc_security_group_ids: Vec<String>,
    pub network_type: String,
    pub vpc_id: Option<String>,
    pub parameters: ::std::collections::BTreeMap<String, String>,
}

/// Resolve the routing endpoint `requested` names in `region`, or the refusal it earns.
///
/// Every value the endpoint is stored with is bounded here, because all of them are STORED and
/// reported back: the subnet set by [`MAX_SUBNETS_PER_DB_SUBNET_GROUP`], the parameters by the
/// bound the model's own map states ([`MAX_ROUTING_ENDPOINT_PARAMETERS`]), and each free-form
/// name and value by [`check_free_form`]. Nothing is written by this function: a request it
/// refuses leaves the store exactly as it was.
pub async fn resolve_routing_endpoint(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    requested: RequestedRoutingEndpoint,
) -> Result<ResolvedRoutingEndpoint, RoutingRefusal> {
    let RequestedRoutingEndpoint {
        vpc_subnet_ids,
        mut vpc_security_group_ids,
        network_type,
        parameters,
    } = requested;
    check_request_list_len(
        ROUTING_SUBNETS_MEMBER,
        vpc_subnet_ids.len(),
        MAX_SUBNETS_PER_DB_SUBNET_GROUP,
    )
    .map_err(RoutingRefusal::InvalidParameterValue)?;
    check_security_group_memberships(ROUTING_SECURITY_GROUPS_MEMBER, &vpc_security_group_ids)
        .map_err(RoutingRefusal::InvalidParameterValue)?;
    check_request_list_len(
        ROUTING_PARAMETERS_MEMBER,
        parameters.len(),
        MAX_ROUTING_ENDPOINT_PARAMETERS,
    )
    .map_err(RoutingRefusal::InvalidParameterValue)?;
    for (name, value) in &parameters {
        check_free_form(ROUTING_PARAMETERS_MEMBER, name)
            .map_err(RoutingRefusal::InvalidParameterValue)?;
        check_free_form(ROUTING_PARAMETERS_MEMBER, value)
            .map_err(RoutingRefusal::InvalidParameterValue)?;
    }
    // "The IDs of the subnets in which to create the routing endpoint": a value that is not a
    // subnet id names no subnet, which is the modelled `InvalidSubnet`.
    for subnet_id in &vpc_subnet_ids {
        if let Err(message) = check_subnet_id(subnet_id) {
            return Err(RoutingRefusal::InvalidSubnet(message));
        }
    }
    // "Specify subnets in at least two Availability Zones of the same VPC": a set naming fewer
    // than two subnets cannot cover two zones, whichever subnets they are. The COUNT is a
    // statement about the request's own parameters — no identifier is resolved and none is at
    // fault — so it is decided here, ahead of the resolution below.
    if vpc_subnet_ids.len() < MIN_ROUTING_ENDPOINT_SUBNETS {
        return Err(RoutingRefusal::InvalidParameterCombination(
            too_few_routing_subnets_message(vpc_subnet_ids.len()),
        ));
    }
    // WHICH VPC and WHICH Availability Zone each named subnet belongs to are the facts of the
    // service that OWNS subnets, so they are read off its records. A hop that could not be
    // answered establishes nothing, so it refuses nothing.
    let zones = subnet_zones(ctx, region, &vpc_subnet_ids).await;
    // A subnet is EC2's resource, so whether one EXISTS is EC2's answer: an identifier it
    // answered it holds no subnet for names no subnet of the account, and a routing endpoint
    // cannot answer in one.
    if let Some(subnet_id) = last_absent_subnet(&vpc_subnet_ids, &zones) {
        return Err(RoutingRefusal::InvalidSubnet(
            subnet_does_not_exist_message(&subnet_id),
        ));
    }
    // "... of the same VPC": a set spanning several names no VPC to place the endpoint in,
    // which is what the modelled `InvalidSubnet` also covers ("multiple subnets were requested
    // that are not all in a common VPC").
    let vpcs = zones.vpcs(vpc_subnet_ids.iter().map(String::as_str));
    if vpcs.len() > 1 {
        return Err(RoutingRefusal::InvalidSubnet(
            subnets_span_several_vpcs_message(vpcs.iter().map(String::as_str)),
        ));
    }
    // ... and in at least two zones of it. A subnet EC2 answered for no zone may lie in any of
    // them, so it is no evidence of a shortfall and is counted as a zone that could be missing
    // one.
    let covered = zones.covered(vpc_subnet_ids.iter().map(String::as_str));
    let unknown = zones.unresolved(vpc_subnet_ids.iter().map(String::as_str));
    if covered.len().saturating_add(unknown) < MIN_ROUTING_ENDPOINT_SUBNETS {
        return Err(RoutingRefusal::InvalidParameterCombination(
            too_few_routing_zones_message(covered.iter().map(String::as_str)),
        ));
    }
    // An endpoint that answers on IPv6 can only be placed in subnets that are addressed in
    // IPv6, which is what `EndpointNetworkType` publishes for every endpoint of this service
    // that carries it; WHETHER a subnet carries an IPv6 block is read off the same records.
    if endpoint_network_type_needs_ipv6(network_type.as_deref()) {
        if let Some(subnet_id) = zones.first_without_ipv6_cidr(&vpc_subnet_ids) {
            return Err(RoutingRefusal::InvalidParameterCombination(
                not_a_dual_stack_subnet_message(&subnet_id),
            ));
        }
    }
    let vpc_id = vpcs.into_iter().next();
    // "The IDs of the VPC security groups to associate with the routing endpoint. The default
    // is the default security group for the VPC": a request that names none does not leave the
    // endpoint outside every security group. WHICH group that is is the owner of security
    // groups' own fact, read off its records like the VPC above, so the identifier the group
    // reports is one EC2 minted. A VPC this service could not establish has no default group to
    // read, and the endpoint then reports the groups the request named — none.
    if vpc_security_group_ids.is_empty() {
        if let Some(vpc_id) = vpc_id.as_deref() {
            vpc_security_group_ids = default_vpc_security_group(ctx, region, vpc_id)
                .await
                .into_iter()
                .collect();
        }
    }
    Ok(ResolvedRoutingEndpoint {
        vpc_subnet_ids,
        vpc_security_group_ids,
        // `NetworkType`: "Default: IPV4".
        network_type: network_type.unwrap_or_else(|| NETWORK_TYPE_IPV4.to_string()),
        vpc_id,
        parameters,
    })
}
