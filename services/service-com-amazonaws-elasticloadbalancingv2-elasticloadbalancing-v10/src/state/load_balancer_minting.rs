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
    // EVERY load balancer publishes the `host:port` of the socket opened for it
    // ([`super::LoadBalancerEndpoint::authority`]), whatever its scheme: the member is the one
    // address a client is handed, that client OPENS A CONNECTION to the value as it stands, and a
    // name this emulator minted over a zone of its own is resolved by nothing on the machine that
    // client runs on — so the socket's own `host:port` is the only value that names a load
    // balancer at an address its clients reach. An `internal` load balancer is no exception: its
    // nodes "have only private IP addresses", so it "can route requests only from clients with
    // access to the VPC for the load balancer" (`LoadBalancer$Scheme`), and this emulator serves
    // every such client at that very socket too
    // ([`::service_common::dialable_data_planes`]) — the scheme decides which addresses its nodes
    // answer at ([`super::published_names`]), not which kind of value the member carries.
    //
    // A load balancer this emulator could open no socket for publishes the NAME Elastic Load
    // Balancing's own form gives a load balancer of this FAMILY and SCHEME
    // ([`load_balancer_dns_name`]): there is no address of this process to hand out, so a value of
    // the modelled shape is all the member can carry.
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
        Some(endpoint) => endpoint.authority().to_string(),
        None => published.clone(),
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
    // The values this load balancer is PUBLISHED at, read off the record before it is stored:
    // what a client is handed, the name kept beside it, and the address this emulator serves it
    // at ([`super::LoadBalancerEndpoint::announce_published_addresses`]).
    let published_at: Vec<String> = vec![
        candidate.dns_name.clone(),
        candidate.published_host.clone(),
        candidate.served_authority.clone(),
    ];
    store.load_balancers.insert(arn.clone(), candidate);
    // The socket now has a load balancer to serve, and its handle is held for as long as that
    // load balancer is: dropping it closes the port. The address it answers on was recorded as
    // one this emulator serves when the socket was opened, so a client of the emulator's own
    // that dials exactly what the control plane answered reaches this load balancer.
    if let Some(mut endpoint) = endpoint {
        endpoint.serves(&arn);
        // And WHICH SERVICE answers at each published value is recorded beside it, so another
        // service's data plane does not read its own resource out of the path of a request that
        // was addressed to this load balancer.
        endpoint.announce_published_addresses(engine, &published_at);
        store.load_balancer_endpoints.insert(arn.clone(), endpoint);
    }
    arn
}

/// The instant a load balancer minted at `now` is owed its move to `active` — the one
/// reading of that span, so a load balancer the caller created and one a service created
/// reach `active` alike.
///
/// The span is the CREATE'S OWN WORK, so the move is owed from the instant that work began.
/// `LoadBalancerState$Code` documents the lifecycle: "The initial state of the load balancer
/// is `provisioning`. After the load balancer is fully set up and ready to route traffic, its
/// state is `active`" — and everything that sets a load balancer of this emulator up happens
/// inside the call that creates it: the node interfaces are placed in the account's EC2
/// inventory ([`super::place_load_balancer_interfaces`]), the socket it is served at is opened
/// and bound to it ([`super::open_load_balancer_endpoint`]), and its record is complete when
/// that call answers. There is nothing left for the clock to wait for, so holding the move
/// back past that instant would report a load balancer as not yet set up that this emulator
/// has already set up, and a client that waits for readiness the documented way — the
/// load-balancer-available waiter, or any poll of `State.Code` — would wait out a span this
/// emulator never spends.
///
/// The INITIAL state is still what the create reports: the record is stored `provisioning`
/// and the create answers out of the same locked section that stored it, so the transient
/// state the model documents is exactly what the creating caller is handed, and the first
/// read after it materialises the move the clock already owes
/// ([`super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State::settle`]).
/// Everything keyed on a load balancer that is not up yet keeps its meaning: the due instant
/// is stored on the record, and a load balancer whose move is still owed serves no traffic
/// ([`crate::service::data_plane`]).
pub fn load_balancer_active_at(now: SystemTime) -> SystemTime {
    now
}
