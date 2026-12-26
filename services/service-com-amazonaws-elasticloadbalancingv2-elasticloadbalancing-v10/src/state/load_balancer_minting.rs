// SPDX-License-Identifier: CC0-1.0

//! The MINT of one load balancer: the values this service derives for every load balancer it
//! holds, whoever asked for it.
//!
//! A load balancer's identity is not in the request. Its id, the ARN that carries that id, the
//! name it publishes, the address this emulator serves it at and the node interfaces it holds in
//! the account's EC2 inventory are all this service's own, and they are derived HERE — once — so
//! the two callers that create a load balancer cannot derive them differently:
//!
//! * `CreateLoadBalancer`, the caller's own create;
//! * [`super::service_managed_load_balancers`], the seam another Amazon Web Services service
//!   creates one through on the account's behalf.
//!
//! What each caller brings is the CONFIGURATION — the name, the scheme, the subnets, the
//! security groups, the address family, the tags — and the socket it opened for the load
//! balancer before taking this store's lock. What it gets back is the ARN the account now holds
//! that load balancer under.

use ::std::time::SystemTime;

use super::{
    load_balancer_dns_name, load_balancer_type_code, ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State,
    LoadBalancerEndpoint, LoadBalancerFamily, LoadBalancerRecord, SERVICE_NAMESPACE,
};

/// Hold `candidate` in `store` as a load balancer of the account, and answer the ARN it is held
/// under.
///
/// `endpoint` is the socket the caller opened for it ([`super::open_load_balancer_endpoint`]),
/// and `zone` the zone a name of this emulator's own may sit in
/// ([`super::announced_zone`]) — both settled before this store's lock was taken, because
/// opening a socket is asynchronous.
///
/// The caller is responsible for the ONE thing this cannot decide: whether the account may hold a
/// further load balancer at all ([`super::LOAD_BALANCER_QUOTA`]) and whether the name is free,
/// which the two creates answer differently — the caller's own with the modelled quota and
/// duplicate-name errors, the service seam by making no load balancer.
pub fn mint_load_balancer<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    store: &mut ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State,
    mut candidate: LoadBalancerRecord,
    family: LoadBalancerFamily,
    endpoint: Option<LoadBalancerEndpoint>,
    zone: &str,
) -> String {
    let id = store.mint_id();
    let type_code = load_balancer_type_code(&candidate.lb_type);
    candidate.arn = ::emulator_server::emulator_arn(
        SERVICE_NAMESPACE,
        &candidate.region,
        &format!("loadbalancer/{type_code}/{}/{id}", candidate.name),
    );
    // The value this load balancer PUBLISHES as its `DNSName` ("the public DNS name of the load
    // balancer"), which is the one value a client is handed to reach it by.
    //
    // A load balancer every client of which is one INSIDE the emulated network publishes the NAME
    // Elastic Load Balancing's own form gives a load balancer of this FAMILY and SCHEME
    // ([`load_balancer_dns_name`]): an `internal` load balancer's nodes "have only private IP
    // addresses", so it "can route requests only from clients with access to the VPC for the load
    // balancer" (`LoadBalancer$Scheme`) — every such client is one this emulator serves and
    // resolves names for, so the published value is a host name with no port, exactly as the
    // member is documented, and the address this emulator serves the load balancer at is kept
    // beside it ([`super::LoadBalancerRecord::served_authority`]).
    //
    // Any OTHER load balancer publishes the `host:port` of the socket opened for it
    // ([`super::LoadBalancerEndpoint::authority`]): a client of one sits outside this process, it
    // OPENS A CONNECTION to the value it is handed, and a name this emulator minted over a zone of
    // its own is resolved by nothing out there — so the socket's own `host:port` is the only value
    // that names such a load balancer at an address its clients can dial. A load balancer this
    // emulator could open no socket for publishes the name either way: there is no address of this
    // process to hand out, so a value of the modelled shape is all the member can carry.
    //
    // The name is kept beside the published value in every case
    // ([`super::LoadBalancerRecord::published_host`]), and it is what every resolver of this
    // emulator answers with this load balancer's nodes ([`super::published_names`]) and what its
    // listeners serve a request addressed to ([`crate::service::data_plane`]).
    let published = load_balancer_dns_name(
        &candidate.name,
        candidate.scheme.as_deref(),
        family,
        &store.dns_id(family, &id),
        &candidate.region,
        zone,
    );
    candidate.published_host = published.clone();
    candidate.dns_name = match &endpoint {
        Some(endpoint) if !publishes_its_name(candidate.scheme.as_deref()) => {
            endpoint.authority().to_string()
        }
        _ => published.clone(),
    };
    // The address this emulator SERVES it at, which is the address a NAME of this emulator's own
    // resolves to: the address the core BOUND the socket on, and nothing at all for an engine
    // that vends no listeners. It is the core's own reading rather than the published spelling,
    // because a resolver answers an address this machine is reached at and never a host some
    // caller stated ([`super::LoadBalancerEndpoint::dialable_authority`]).
    candidate.served_authority = endpoint
        .as_ref()
        .map(|endpoint| endpoint.dialable_authority().to_string())
        .unwrap_or_default();
    candidate.id = id;
    // A load balancer is reached at an ADDRESS inside each subnet it is attached to, and those
    // addresses belong to elastic network interfaces of the account's EC2 inventory: one
    // service-managed interface per subnet, placed where every reader of that inventory sees it
    // ([`super::service_interfaces`]).
    candidate.network_interface_ids = super::place_load_balancer_interfaces(engine, &candidate);

    store
        .name_to_lb_arn
        .insert(candidate.name.clone(), candidate.arn.clone());
    let arn = candidate.arn.clone();
    store.load_balancers.insert(arn.clone(), candidate);
    // The socket now has a load balancer to serve, and its handle is held for as long as that
    // load balancer is: dropping it closes the port. The address it answers on was recorded as
    // one this emulator serves when the socket was opened, so a client of the emulator's own
    // that dials exactly what the control plane answered reaches this load balancer.
    if let Some(endpoint) = endpoint {
        endpoint.serves(&arn);
        store.load_balancer_endpoints.insert(arn.clone(), endpoint);
    }
    arn
}

/// Whether a load balancer of `scheme` publishes as its `DNSName` the NAME Elastic Load
/// Balancing's form gives it rather than the address this emulator serves it at.
///
/// `internal` is the one scheme every client of which is INSIDE the emulated network
/// ([`super::reached_only_from_inside`], the one reading of that question): such a load
/// balancer's requests are resolved by the published name by this service's own data plane
/// ([`crate::service::data_plane`]) and its name is answered with the load balancer's nodes by
/// this emulator's resolvers ([`super::published_names`]), so the member carries a host name with
/// no port, exactly as it is documented. A load balancer of any other scheme is reached by
/// clients outside this process, which resolve no name this emulator minted, so it publishes the
/// address it is served at instead.
///
/// Read HERE, once, so the two creates of a load balancer cannot publish different kinds of value
/// for one scheme ([`mint_load_balancer`] is the one writer of the member).
fn publishes_its_name(scheme: Option<&str>) -> bool {
    super::reached_only_from_inside(scheme)
}

/// The instant a load balancer minted at `now` is owed its move to `active`
/// ([`super::SETTLE_AFTER`]) — the one reading of that span, so a load balancer the caller
/// created and one a service created reach `active` alike.
pub fn load_balancer_active_at(now: SystemTime) -> SystemTime {
    now + super::SETTLE_AFTER
}
