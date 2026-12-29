// SPDX-License-Identifier: CC0-1.0

//! Whether the EC2 INSTANCES a request names exist, and which VPC each is in — both EC2's
//! to say.
//!
//! An instance is EC2's resource, not this service's: a registration holds an instance id,
//! and whether the account has an instance under that id is a fact of the service that
//! launches them. So every id a request names is resolved against EC2 before this service
//! acts on it, through the same seam the subnets and security groups a request names are
//! resolved through ([`super::resolve_subnet_placement`],
//! [`super::resolve_source_security_group`]) — the in-process callback, so this service
//! reaches EC2 through its API rather than reaching into its store.
//!
//! What a caller does with the answer: an id EC2 holds no instance for names no endpoint,
//! which is the modelled `InvalidEndPointException` (`InvalidInstance`), stated with the
//! EC2 fault relayed whole ([`super::relayed_network_refusal_message`]) where the operation
//! relays it and with the sentence Elastic Load Balancing words itself
//! ([`instance_not_found_message`]) where it words one. An id EC2 DOES hold an instance for
//! is this service's own business again: whether it is registered with the load balancer,
//! and what its health checks make of it, is decided here as before.
//!
//! With no EC2 to ask, nothing is known and so nothing is refused: a refusal is grounded in
//! what EC2 answered rather than assumed from silence.

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10 as elbv2;

pub use elbv2::state::network::InstanceInventory;

/// What EC2 says about the instance ids a request named, in the order it named them.
///
/// The ids come from the request and are bounded by [`super::MAX_INSTANCES_PER_REQUEST`]
/// before this is called, so the reads it makes are bounded too. A request naming no
/// instance resolves to [`InstanceInventory::Resolved`]: there is nothing to ask about.
pub async fn resolve_instances(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_ids: &[String],
) -> InstanceInventory {
    elbv2::state::network::resolve_instances(ctx, region, instance_ids).await
}

/// What EC2 says about the VPC each instance id a request named is in: the ids it reported
/// a VPC for, and which VPC that is.
///
/// A load balancer placed in a VPC serves only backends OF that VPC, and which VPC an
/// instance is in is EC2's to say — read through the same seam every other EC2-owned fact
/// this service needs is read through. An id EC2 reported no VPC for, and every id of a read
/// EC2 would not answer at all, is ABSENT from the map: a value nothing reported cannot
/// disagree with the load balancer's own, so nothing is refused on that silence.
///
/// The ids come from the request and are bounded by [`super::MAX_INSTANCES_PER_REQUEST`]
/// before this is called, so the reads it makes are bounded too.
pub async fn instance_vpcs(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_ids: &[String],
) -> ::std::collections::BTreeMap<String, String> {
    match elbv2::state::network::resolve_instance_targets(ctx, region, instance_ids).await {
        elbv2::state::network::InstanceTargets::Resolved(resolved) => resolved
            .into_iter()
            .filter_map(|(instance_id, vpc_id)| Some((instance_id, vpc_id?)))
            .collect(),
        _ => ::std::collections::BTreeMap::new(),
    }
}

/// The MESSAGE a registration naming an instance of ANOTHER VPC than the load balancer's is
/// refused with: one fixed sentence naming that instance.
///
/// A Classic load balancer reaches its backends over the network it is placed in, so an
/// instance of another VPC is one it can never reach; the only variable part of the sentence
/// is the instance id the request named, which is the value the caller has to correct.
pub fn instance_outside_load_balancer_vpc_message(instance_id: &str) -> String {
    format!("EC2 instance {instance_id} is not in the same VPC as ELB.")
}

/// The MESSAGE `DescribeInstanceHealth` states for an id EC2 holds no instance for: one
/// fixed sentence naming that id, which is the value the caller has to correct.
///
/// Elastic Load Balancing words this one itself rather than relaying the EC2 fault, and
/// says nothing about the load balancer the health was asked about: the verdict is that
/// there is no such EC2 instance to report the health of.
pub fn instance_not_found_message(instance_id: &str) -> String {
    format!("Could not find EC2 instance {instance_id}.")
}
