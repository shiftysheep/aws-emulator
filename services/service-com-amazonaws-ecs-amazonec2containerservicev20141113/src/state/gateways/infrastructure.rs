// SPDX-License-Identifier: CC0-1.0

//! The INFRASTRUCTURE a gateway MANAGES: the Application Load Balancers it has allocated for
//! the services that use it, and the pass that creates and releases them.
//!
//! # When a gateway has infrastructure at all
//!
//! `CreateGateway`: "The load balancers and other infrastructure that a gateway manages aren't
//! created until a service in an associated cluster begins using the gateway." A service of an
//! associated cluster uses a gateway exactly while it holds a GATEWAY ROUTE on it
//! ([`super::super::gateway_routes`]) — the route IS "the association between a service and a
//! gateway and the service-specific infrastructure that the gateway manages for it" — so:
//!
//! * a gateway whose first route has been created has allocated the load balancer the route's
//!   traffic arrives on. The route is [`GATEWAY_ROUTE_CREATE_IN_PROGRESS`] while that work is
//!   under way and [`GATEWAY_ROUTE_ACTIVE`] when it is done, so the load balancer is in place
//!   from the instant the first route of the gateway reports itself created, which is an
//!   instant the CLOCK fixes rather than a caller;
//! * a gateway that holds no route again has none of it: `DisassociateGatewayFromCluster` —
//!   "No infrastructure changes are made until the affected services are updated" — so the
//!   infrastructure goes when the routes that were carried over it do.
//!
//! The gateway's type decides WHAT it allocates. This service's one gateway type is the
//! host-based SHARED Application Load Balancer (`HostSharedAlbConfiguration`: "The
//! configuration for a gateway that uses shared Application Load Balancers with host-based
//! routing"), so the services behind one gateway SHARE its load balancers — that is what makes
//! them shared — and the gateway allocates one for the routes it carries, up to the ceiling its
//! own configuration states (`maxAlbCount`: "The maximum number of Application Load Balancers
//! that the gateway manages"). How many it has allocated is what `currentAlbCount` reports.
//!
//! # Where that infrastructure LIVES
//!
//! Not here. `DescribeGatewayResources` reports only ARNs — "for the current state of a
//! resource, describe it with the corresponding Amazon Web Services service (Elastic Load
//! Balancing, Amazon EC2, or Amazon Web Services Certificate Manager)" — so the resource each
//! ARN names has to be one the service that OWNS it answers for:
//!
//! * the load balancer and its listener are Elastic Load Balancing's, written through that
//!   service's own writer seam
//!   ([`::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::provision_service_managed_load_balancer`]),
//!   so the ARN this service reports is a load balancer that service's own
//!   `DescribeLoadBalancers` returns;
//! * the security group attached to it is Amazon EC2's, written through that service's own
//!   writer seam ([`::service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State::insert_security_group`]),
//!   so the id this service reports is a group that service's own `DescribeSecurityGroups`
//!   returns. The gateway MANAGES that group — `GatewayElbNetworkConfiguration$inboundSecurityGroup`:
//!   "When you specify a security group, the gateway doesn't create inbound rules on the
//!   security group it manages" — so the group it creates carries the listener's own inbound
//!   rule only where the account supplied no group of its own to control inbound traffic.
//!
//! Nothing is created on an engine that holds neither store: there is then no load balancer to
//! allocate and none this service could have allocated, so the gateway reports no infrastructure
//! rather than an ARN nothing resolves.
//!
//! # LOCK ORDER
//!
//! The pass takes THIS store's lock, releases it, writes the Amazon EC2 and Elastic Load
//! Balancing stores through their own seams, and then takes this one's again to record what
//! they created — so no two store locks are ever held at once here, the same contract
//! [`super::super::awsvpc_interfaces`] has.

use ::std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;

use super::{
    ComAmazonawsEcsAmazonec2containerservicev20141113State, GATEWAY_LISTENER_PORT,
    GATEWAY_LISTENER_PROTOCOL,
};

/// The prefix of the `Name` the load balancers a gateway manages are held under in Elastic Load
/// Balancing, with the gateway's own id after it.
///
/// A load balancer's name is its own ("the name must be unique per Region per account", up to 32
/// characters of letters, digits and hyphens), and this one is not a value any request carries:
/// the gateway allocated it, so the name is derived from the gateway's own identifier
/// ([`super::GatewayRecord::id`]) — not from its NAME, which another gateway can take over once
/// this one is deleted.
pub const GATEWAY_LOAD_BALANCER_NAME_PREFIX: &str = "ecs-gw-";

/// How many characters of the gateway's id that name carries: the first group of the identifier
/// this service mints for a gateway, which is the group its counter is spelled in, so one
/// account's gateways never derive one name.
const GATEWAY_ID_NAME_WIDTH: usize = 8;

/// The `Name` the load balancer a gateway allocated is held under.
#[must_use]
pub fn gateway_load_balancer_name(gateway_id: &str) -> String {
    let id: String = gateway_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(GATEWAY_ID_NAME_WIDTH)
        .collect();
    format!("{GATEWAY_LOAD_BALANCER_NAME_PREFIX}{id}")
}

/// The `GroupName` of the security group a gateway manages for those load balancers, and the
/// `Description` it carries — neither is a value a request supplies, so both are derived from
/// the load balancer the group governs.
fn gateway_security_group_name(load_balancer_name: &str) -> String {
    format!("{load_balancer_name}-inbound")
}

/// The address range the gateway's own inbound rule admits: an `internet-facing` gateway is
/// "publicly accessible from the internet" (`AccessType`), and the group it manages is what lets
/// the listener be reached at all.
const ANY_IPV4_ADDRESS: &str = "0.0.0.0/0";

/// The protocol that rule names, as Amazon EC2 spells TCP in `IpPermission$IpProtocol`.
const TCP_PROTOCOL: &str = "tcp";

/// ONE Application Load Balancer a gateway has allocated, and the resources of it this service
/// reports — each the ARN or the id of a resource the service that owns it holds.
#[derive(Debug, Clone)]
pub struct GatewayManagedAlb {
    /// The load balancer itself, as Elastic Load Balancing minted its ARN.
    pub load_balancer_arn: String,
    /// The listener on it, and `None` for a load balancer that service holds none for.
    pub listener_arn: Option<String>,
    /// The security group attached to the load balancer, as Amazon EC2 minted its id.
    pub security_group: Option<String>,
    /// That group when the GATEWAY created it, which is then released with the load balancer;
    /// `None` when the group is one the account supplied, which the gateway does not own.
    pub managed_security_group: Option<String>,
    /// The certificate this load balancer's listener PRESENTS, as AWS Certificate Manager minted
    /// its ARN — the one the gateway obtained for the host it publishes.
    ///
    /// Held HERE rather than on each route: the host is the load balancer's own published name,
    /// so one certificate covers every route carried over it, and it lives exactly as long as the
    /// load balancer does. `None` where no AWS Certificate Manager is mounted to hold one.
    pub certificate_arn: Option<String>,
}

impl GatewayManagedAlb {
    /// The `ElbGatewayResources` a gateway read reports this load balancer through, carrying the
    /// gateway routes `route_arns` that use it.
    ///
    /// `ElbGatewayResources$gatewayRouteArns` is "the Amazon Resource Names (ARNs) of the gateway
    /// routes that use this load balancer for ingress", which the services behind a host-based
    /// shared load balancer all do.
    pub fn view(&self, route_arns: Vec<String>) -> crate::ops::types::ElbGatewayResources {
        crate::ops::types::ElbGatewayResources {
            load_balancer_arn: Some(self.load_balancer_arn.clone()),
            listener_arn: self.listener_arn.clone(),
            security_group: self.security_group.clone(),
            gateway_route_arns: Some(route_arns),
        }
    }
}

/// The `GatewayRouteAlbResources` a ROUTE read reports the load balancers `albs` through: the
/// same load balancer, listener and security group the gateway read reports for those
/// records ([`GatewayManagedAlb::view`]), each named as the service that OWNS it names it.
///
/// A route of a host-based shared gateway is carried over the load balancers the GATEWAY
/// manages — `GatewayRouteAlbResources` is "the Application Load Balancer resources that a
/// gateway manages for a route" — so both reports are projected from the one record this store
/// keeps for each of them, and two reads of one gateway's infrastructure cannot name different
/// resources.
///
/// The security group is reported as the ARN the member asks for
/// (`GatewayRouteLoadBalancerSecurityGroup$arn`: "The Amazon Resource Name (ARN) of the security
/// group"), read off Amazon EC2's own record of the group, beside the rules on it
/// (`$ruleArns`: "The Amazon Resource Names (ARNs) of the security group rules") — the INBOUND
/// rules, which are the ones a gateway manages on the group its listener is reached through
/// (`GatewayElbNetworkConfiguration$inboundSecurityGroup`). A group that inventory does not
/// hold is reported by neither, since there is no resource for either ARN to name.
///
/// Called with NO guard of this store held: it takes the Amazon EC2 inventory's lock, which is
/// the lock order the rest of this module keeps (see the module's LOCK ORDER note).
///
/// The members this emulator reports nothing for are the ones it holds no resource for: a
/// gateway's listener carries a per-route rule only once the ROUTE's own infrastructure has been
/// created ([`super::route_resources`]), which is what `managed` carries, and the test listener
/// rules (`testListenerRuleArns`) belong to a progressive deployment this emulator runs none of —
/// "for the current state of a resource, describe it with the corresponding Amazon Web Services
/// service", so an ARN reported here is one that service answers for. The CERTIFICATE is the load
/// balancer's own ([`GatewayManagedAlb::certificate_arn`]), since the host it covers is the name
/// that load balancer publishes.
pub fn gateway_route_alb_resources<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    albs: &[GatewayManagedAlb],
    managed: Option<&super::GatewayRouteManagedResources>,
) -> Vec<crate::ops::types::GatewayRouteAlbResources> {
    albs.iter()
        .map(|alb| {
            // The route's own resources are reported against the load balancer they were
            // created on, so a gateway that has since allocated another reports that one's
            // resources and not the gone one's.
            let of_this_alb =
                managed.filter(|managed| managed.load_balancer_arn == alb.load_balancer_arn);
            crate::ops::types::GatewayRouteAlbResources {
                load_balancer_arn: Some(alb.load_balancer_arn.clone()),
                listener_arn: alb.listener_arn.clone(),
                load_balancer_security_groups: Some(
                    alb.security_group
                        .iter()
                        .filter_map(|group| security_group_resources(engine, group))
                        .collect(),
                ),
                acm_certificate_arn: alb.certificate_arn.clone(),
                listener_rule_arn: of_this_alb
                    .and_then(|managed| managed.listener_rule_arn.clone()),
                test_listener_rule_arns: None,
                service_security_group_arn: of_this_alb
                    .and_then(|managed| managed.service_security_group_arn.clone()),
            }
        })
        .collect()
}

/// What Amazon EC2 holds for the group `group_id` names: the group's own ARN and the ARNs of the
/// inbound rules on it, as that service's `DescribeSecurityGroups` and
/// `DescribeSecurityGroupRules` report them — and `None` where no such group is held, so a
/// report names no group that inventory would resolve nothing for.
fn security_group_resources<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    group_id: &str,
) -> Option<crate::ops::types::GatewayRouteLoadBalancerSecurityGroup> {
    let state = ec2::service_state(engine)?;
    let store = state.lock();
    let arn = store
        .security_groups
        .get(group_id)
        .and_then(|held| held.security_group_arn.clone())?;
    let mut rule_arns: Vec<String> = store
        .security_group_rules
        .values()
        .filter(|held| held.rule.group_id.as_deref() == Some(group_id))
        .filter(|held| !held.rule.is_egress.unwrap_or(false))
        .filter_map(|held| held.rule.security_group_rule_arn.clone())
        .collect();
    rule_arns.sort();
    Some(crate::ops::types::GatewayRouteLoadBalancerSecurityGroup {
        arn: Some(arn),
        rule_arns: Some(rule_arns),
    })
}

/// A load balancer a gateway OWES: which gateway it is for and what that gateway's configuration
/// decides about it, read off this store before the services that own the resources are written.
#[derive(Debug, Clone)]
struct OwedGatewayAlb {
    gateway_name: String,
    load_balancer_name: String,
    region: String,
    scheme: String,
    subnets: Vec<String>,
    /// The group the ACCOUNT supplied to control inbound traffic, and `None` for a gateway whose
    /// configuration names none.
    inbound_security_group: Option<String>,
    ip_address_type: String,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The gateways of this account that hold a route and have allocated no load balancer for
    /// it yet, in gateway-name order so a pass over several of them is deterministic.
    ///
    /// ONE load balancer: the services behind a gateway of this type SHARE the load balancers it
    /// manages (`HostSharedAlbConfiguration`: "a gateway that uses shared Application Load
    /// Balancers with host-based routing"), each reached at the host its own route's rule
    /// matches, so the routes a gateway carries are carried over the one it has allocated — and
    /// that one is within every ceiling a gateway can run under, since `maxAlbCount` is "the
    /// maximum number of Application Load Balancers that the gateway manages", its documented
    /// default is 10 and a configuration naming fewer than one is refused
    /// ([`super::gateway_max_alb_count_violation`]).
    fn gateway_albs_owed(&self) -> Vec<OwedGatewayAlb> {
        let mut owed: Vec<OwedGatewayAlb> = self
            .gateways
            .values()
            .filter(|gateway| gateway.managed_albs.is_empty())
            .filter(|gateway| self.gateway_is_in_use(&gateway.name))
            .map(|gateway| {
                let network = gateway.configuration.network_configuration.clone();
                OwedGatewayAlb {
                    gateway_name: gateway.name.clone(),
                    load_balancer_name: gateway_load_balancer_name(&gateway.id),
                    // The gateway's own Region, which its ARN carries: the load balancers it
                    // manages are in the Region the gateway was created in.
                    region: ::service_common::arn::parse(&gateway.arn)
                        .map(|parsed| parsed.region.to_string())
                        .unwrap_or_default(),
                    scheme: gateway
                        .configuration
                        .scheme
                        .clone()
                        .unwrap_or_else(|| super::DEFAULT_GATEWAY_SCHEME.to_string()),
                    subnets: network
                        .as_ref()
                        .and_then(|network| network.subnets.clone())
                        .unwrap_or_default(),
                    inbound_security_group: network
                        .as_ref()
                        .and_then(|network| network.inbound_security_group.clone()),
                    ip_address_type: network
                        .and_then(|network| network.ip_address_type)
                        .unwrap_or_else(|| super::DEFAULT_GATEWAY_IP_ADDRESS_TYPE.to_string()),
                }
            })
            .collect();
        owed.sort_by(|left, right| left.gateway_name.cmp(&right.gateway_name));
        owed
    }

    /// Whether a service of an associated cluster is USING the gateway held under
    /// `gateway_name`: whether that gateway carries a route whose creation is complete.
    ///
    /// A route the gateway is still creating is the work of creating that infrastructure
    /// ([`GATEWAY_ROUTE_CREATE_IN_PROGRESS`]), so the load balancer is in place when the first
    /// route reports itself created and not while one is still being made.
    fn gateway_is_in_use(&self, gateway_name: &str) -> bool {
        self.gateway_routes
            .iter()
            .any(|((holder, _, _), route)| {
                holder == gateway_name && route.status == super::super::GATEWAY_ROUTE_ACTIVE
            })
    }

    /// Take off this store every load balancer a gateway has allocated and no longer carries a
    /// route over, together with the ones the gateways this account has DELETED left behind,
    /// and answer them for release.
    ///
    /// The records go here, under this store's own lock, so a reader that follows reports the
    /// gateway as managing nothing the instant the release is owed; the resources themselves are
    /// released by the pass below, with this lock dropped.
    fn gateway_albs_to_release(&mut self) -> Vec<GatewayManagedAlb> {
        let mut released: Vec<GatewayManagedAlb> =
            ::std::mem::take(&mut self.gateway_albs_awaiting_release);
        let unused: Vec<String> = self
            .gateways
            .values()
            .filter(|gateway| !gateway.managed_albs.is_empty())
            .filter(|gateway| !self.gateway_carries_a_route(&gateway.name))
            .map(|gateway| gateway.name.clone())
            .collect();
        for name in unused {
            if let Some(gateway) = self.gateways.get_mut(&name) {
                released.append(&mut gateway.managed_albs);
            }
        }
        released
    }

    /// Whether the gateway held under `gateway_name` carries any route at all, whatever status
    /// it is in — which is what keeps its infrastructure: a route still being created is a
    /// service that has begun using the gateway.
    fn gateway_carries_a_route(&self, gateway_name: &str) -> bool {
        self.gateway_routes
            .keys()
            .any(|(holder, _, _)| holder == gateway_name)
    }

    /// Record on its gateway the load balancer that was just created for it.
    ///
    /// Nothing is recorded for a gateway this store no longer holds, or one that has been given
    /// a load balancer while this write was being made: the caller then releases what it created
    /// rather than leaving a resource no gateway reports.
    fn record_gateway_alb(&mut self, gateway_name: &str, alb: GatewayManagedAlb) -> bool {
        let Some(gateway) = self.gateways.get_mut(gateway_name) else {
            return false;
        };
        if !gateway.managed_albs.is_empty() {
            return false;
        }
        gateway.managed_albs.push(alb);
        true
    }

    /// The load balancer attributes the gateways of this account STATE for the balancers they
    /// manage: one entry per allocated load balancer, with the attribute keys and values that
    /// gateway's own configuration decides ([`gateway_load_balancer_attributes`]).
    ///
    /// Read off this store under its own lock and applied below with that lock dropped, because
    /// the attributes belong to the service that OWNS the load balancer (see the module's LOCK
    /// ORDER note).
    fn gateway_alb_attributes_owed(&self) -> Vec<(String, Vec<(String, String)>)> {
        let mut owed: Vec<(String, Vec<(String, String)>)> = self
            .gateways
            .values()
            .flat_map(|gateway| {
                let stated = gateway_load_balancer_attributes(&gateway.configuration);
                gateway
                    .managed_albs
                    .iter()
                    .map(move |alb| (alb.load_balancer_arn.clone(), stated.clone()))
            })
            .collect();
        owed.sort_by(|left, right| left.0.cmp(&right.0));
        owed
    }
}

/// The load balancer attributes a gateway's `configuration` states for every balancer it
/// manages.
///
/// `UpdateGateway`: "the changes are applied to each load balancer the gateway manages" — so a
/// setting the gateway's own configuration carries about the HTTP its balancers serve is a
/// setting of those balancers, and the balancer reports it where Elastic Load Balancing reports
/// such a setting, in its own attribute collection.
///
/// `HostSharedAlbConfiguration$httpDesync` is the desync mitigation mode the gateway's load
/// balancers run under, which is Elastic Load Balancing's
/// `routing.http.desync_mitigation_mode` — the two name one setting, carry the same three
/// values (`monitor`, `defensive`, `strictest`) and share the `defensive` default
/// ([`super::DEFAULT_GATEWAY_HTTP_DESYNC`]), so the mode the gateway runs is the mode its
/// balancers carry, in both directions: a create that states one puts it there and an update
/// that states another moves it.
///
/// A configuration that states no mode states nothing to apply, and the balancer keeps the
/// value that service's own default gives it.
pub fn gateway_load_balancer_attributes(
    configuration: &crate::ops::types::DescribeGatewayAlbConfiguration,
) -> Vec<(String, String)> {
    configuration
        .http_desync
        .iter()
        .map(|mode| {
            (
                DESYNC_MITIGATION_MODE_ATTRIBUTE.to_string(),
                mode.to_string(),
            )
        })
        .collect()
}

/// `LoadBalancerAttribute$Key`'s `routing.http.desync_mitigation_mode`: "Determines how the load
/// balancer handles requests that might pose a security risk to your application. The possible
/// values are `monitor`, `defensive`, and `strictest`" — the Elastic Load Balancing setting a
/// gateway's `httpDesync` names.
pub const DESYNC_MITIGATION_MODE_ATTRIBUTE: &str = "routing.http.desync_mitigation_mode";

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Queue for release the load balancers the gateway `removed` had allocated, for a gateway
    /// whose own record has just been taken away ([`super::GatewayRecord`]).
    ///
    /// The gateway is gone, so there is nothing left to read the allocation off: the entries are
    /// held here until the pass below releases the resources themselves.
    pub(super) fn release_gateway_albs_of(&mut self, removed: &mut super::GatewayRecord) {
        self.gateway_albs_awaiting_release
            .append(&mut removed.managed_albs);
    }
}

/// Create and release the infrastructure the gateways of this account owe, as of `now`.
///
/// Called with NO guard of this store held, by the gateway operations that report or act on
/// that infrastructure: it takes this store's lock itself and releases it before the Amazon EC2
/// and Elastic Load Balancing stores are written (see the module's LOCK ORDER note).
///
/// Both halves are owed to the CLOCK rather than to the caller: the load balancer is owed from
/// the instant the gateway's first route reports itself created, and the release from the
/// instant the last route over it is gone — each of them true at this instant whether or not
/// anybody called.
pub async fn settle_gateway_infrastructure<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    now: SystemTime,
) {
    let Some(state) = super::super::service_state(engine) else {
        return;
    };
    // The address this emulator is REACHED at, read off the request being served: it is what a
    // route is published at for a gateway whose load balancer this emulator could open no socket
    // of its own for ([`super::route_resources::route_service_url`]). Read through the one
    // composition of that question for an address this emulator PERSISTS and hands to later
    // callers — a route's `serviceUrl` is stored on the route and read back by every caller that
    // describes it — so a host the request merely STATED is taken only where this process answers
    // on it.
    let reached = ::service_common::data_plane_addressing::announced_bound_emulator_authority(
        ctx.parts(),
        ctx.endpoint().as_str(),
    );
    let (owed, released) = {
        let mut store = state.lock();
        (store.gateway_albs_owed(), store.gateway_albs_to_release())
    };
    if owed.is_empty() && released.is_empty() {
        // No load balancer is owed or owed back, which says nothing about the settings each
        // gateway states for the ones already allocated, nor about the per-ROUTE resources on
        // them: a route that has just reported itself created is owed its own
        // ([`super::route_resources`]).
        let attributes = state.lock().gateway_alb_attributes_owed();
        apply_gateway_alb_attributes(engine, &attributes);
        super::settle_gateway_route_resources(engine, &reached, now).await;
        return;
    }
    // The load balancers nothing uses any more go FIRST, so an account at the load balancer
    // quota can allocate for the gateway that has just come into use.
    for alb in &released {
        release_gateway_alb(engine, alb, now);
    }
    for wanted in &owed {
        let Some(allocated) = provision_gateway_alb(engine, ctx, wanted, now).await else {
            continue;
        };
        let recorded = state
            .lock()
            .record_gateway_alb(&wanted.gateway_name, allocated.clone());
        if !recorded {
            // The gateway it was created for is gone, or has been given its ceiling since: the
            // resources are released rather than left with nothing reporting them.
            release_gateway_alb(engine, &allocated, now);
        }
    }
    // And the settings each gateway STATES for the load balancers it manages, applied to the
    // balancers this account now holds for it: owed both by the create that allocated one and
    // by an update that changed what the gateway states, which is the same reconcile either way
    // ([`gateway_load_balancer_attributes`]). Read with this store's lock taken and released,
    // and applied with no guard of it held.
    let attributes = state.lock().gateway_alb_attributes_owed();
    apply_gateway_alb_attributes(engine, &attributes);
    // The per-ROUTE infrastructure sits on the load balancers above, so it is settled after
    // them and in the same pass: a route carrying traffic over a load balancer that has just
    // been allocated is owed its own rule, certificate and ingress rule from that instant
    // ([`super::route_resources`]).
    super::settle_gateway_route_resources(engine, &reached, now).await;
}

/// Write onto each load balancer the attributes its gateway states for it, through the seam
/// Elastic Load Balancing publishes for the services that manage balancers on an account's
/// behalf.
///
/// Called with NO guard of this store held (see the module's LOCK ORDER note), and a no-op for
/// an account whose gateways state nothing.
fn apply_gateway_alb_attributes<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    owed: &[(String, Vec<(String, String)>)],
) {
    for (load_balancer_arn, attributes) in owed {
        if attributes.is_empty() {
            continue;
        }
        elb::set_service_managed_load_balancer_attributes(engine, load_balancer_arn, attributes);
    }
}

/// Create ONE gateway's load balancer — its security group in Amazon EC2's inventory and the
/// load balancer and listener in Elastic Load Balancing — and answer what those services now
/// hold, or `None` when neither could be created.
async fn provision_gateway_alb<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    wanted: &OwedGatewayAlb,
    now: SystemTime,
) -> Option<GatewayManagedAlb> {
    // The group the GATEWAY manages for its load balancers, which carries the listener's own
    // inbound rule only where the account supplied no group of its own.
    let managed_security_group = create_gateway_security_group(engine, wanted);
    let security_groups: Vec<String> = managed_security_group
        .iter()
        .chain(wanted.inbound_security_group.iter())
        .cloned()
        .collect();
    let provisioned = elb::provision_service_managed_load_balancer(
        engine,
        ctx,
        &elb::ServiceManagedLoadBalancerSpec {
            name: wanted.load_balancer_name.clone(),
            region: wanted.region.clone(),
            scheme: wanted.scheme.clone(),
            subnets: wanted.subnets.clone(),
            security_groups,
            ip_address_type: wanted.ip_address_type.clone(),
            // "The port that the load balancer listener uses is 443. The gateway supports only
            // HTTPS at port 443" — the one listener every gateway of this type runs.
            listener_port: GATEWAY_LISTENER_PORT,
            listener_protocol: GATEWAY_LISTENER_PROTOCOL.to_string(),
            // A gateway of this service's one type manages host-based SHARED Application Load
            // Balancers, which is the family that seam names for such a service.
            lb_type: elb::SERVICE_MANAGED_LOAD_BALANCER_TYPE.to_string(),
            // The listener routes by RULE — one per service behind the gateway — so a request
            // matching none of them is answered by the listener itself rather than forwarded.
            default_target_group_arn: None,
        },
        now,
    )
    .await;
    let Some(provisioned) = provisioned else {
        // Elastic Load Balancing holds no load balancer, so the group the gateway created for
        // it governs nothing: it goes back rather than being left in the account's inventory.
        if let Some(group) = &managed_security_group {
            remove_gateway_security_group(engine, group);
        }
        return None;
    };
    // The certificate the gateway's listener PRESENTS for the host it publishes: the host is the
    // load balancer's own published name, so the certificate is obtained once the load balancer
    // exists and is held beside it ([`super::route_resources::published_load_balancer_address`]).
    let certificate_arn = super::published_load_balancer_address(
        engine,
        &provisioned.load_balancer_arn,
    )
    .and_then(|published| {
        ::service_com_amazonaws_acm_certificatemanager::state::provision_service_managed_certificate(
            engine,
            &::service_com_amazonaws_acm_certificatemanager::state::ServiceManagedCertificateSpec {
                domain_name: published.name,
                region: wanted.region.clone(),
            },
            now,
        )
    });
    Some(GatewayManagedAlb {
        load_balancer_arn: provisioned.load_balancer_arn,
        listener_arn: provisioned.listener_arn,
        // "The ID of the security group attached to the load balancer": the group the gateway
        // manages, and — for a gateway whose own group could not be created — whichever group
        // Elastic Load Balancing reports the load balancer attached to.
        security_group: managed_security_group
            .clone()
            .or_else(|| provisioned.security_groups.first().cloned()),
        managed_security_group,
        certificate_arn,
    })
}

/// Release one allocated load balancer: the load balancer and its listener in Elastic Load
/// Balancing, and the security group the gateway created for it in Amazon EC2's inventory.
fn release_gateway_alb<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    alb: &GatewayManagedAlb,
    now: SystemTime,
) {
    elb::release_service_managed_load_balancer(engine, &alb.load_balancer_arn, now);
    // The certificate its listener presented covers the host THIS load balancer published, so it
    // goes with it.
    if let Some(certificate_arn) = &alb.certificate_arn {
        ::service_com_amazonaws_acm_certificatemanager::state::release_service_managed_certificate(
            engine,
            certificate_arn,
        );
    }
    // Only the group the GATEWAY created: one the account supplied is the account's own and
    // outlives the load balancer it governed.
    if let Some(group) = &alb.managed_security_group {
        remove_gateway_security_group(engine, group);
    }
}

/// Create the security group a gateway manages for the load balancer `wanted` describes, in the
/// VPC that load balancer's subnets are in, and answer its `GroupId`.
///
/// `None` when none could be created: no Amazon EC2 is mounted, the inventory holds no subnet to
/// read the VPC off, or it has no room for a further group. The load balancer is then attached
/// to whatever groups the account supplied, which is what Elastic Load Balancing reports it
/// attached to.
fn create_gateway_security_group<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    wanted: &OwedGatewayAlb,
) -> Option<String> {
    let state = ec2::service_state(engine)?;
    let mut store = state.lock();
    // The VPC the gateway's load balancers run in, which is the one its subnets are in: a group
    // belongs to a VPC, so there is no group to create for a placement that resolves to none.
    let vpc_id = wanted.subnets.iter().find_map(|subnet| {
        store
            .subnets
            .get(subnet.as_str())
            .and_then(|held| held.vpc_id.clone())
    })?;
    if !store.has_security_group_capacity() {
        return None;
    }
    let group_name = gateway_security_group_name(&wanted.load_balancer_name);
    Some(
        store.insert_security_group(ec2::SecurityGroupSpec {
            vpc_id,
            description: format!(
                "Managed by Amazon ECS for gateway load balancer {}",
                wanted.load_balancer_name
            ),
            group_name,
            region: wanted.region.clone(),
            tags: Vec::new(),
            // "When you specify a security group, the gateway doesn't create inbound rules on
            // the security group it manages": the rule that admits the listener's own traffic is
            // the gateway's to create only where the account supplied no group to control
            // inbound traffic with.
            ip_permissions: match wanted.inbound_security_group {
                Some(_) => Vec::new(),
                None => vec![listener_inbound_rule()],
            },
            // Outbound traffic of a load balancer's nodes is what reaches the targets behind it;
            // a group AWS creates carries the all-traffic egress rule a new group has.
            ip_permissions_egress: Vec::new(),
        }),
    )
}

/// The inbound rule that admits the gateway listener's own traffic: the one port and protocol a
/// gateway of this type serves.
fn listener_inbound_rule() -> ::service_com_amazonaws_ec2_amazonec2::ops::types::IpPermission {
    use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;

    ec2_types::IpPermission {
        ip_protocol: Some(TCP_PROTOCOL.to_string()),
        from_port: Some(GATEWAY_LISTENER_PORT),
        to_port: Some(GATEWAY_LISTENER_PORT),
        ip_ranges: Some(vec![ec2_types::IpRange {
            description: None,
            cidr_ip: Some(ANY_IPV4_ADDRESS.to_string()),
        }]),
        ..ec2_types::IpPermission::default()
    }
}

/// Give back one group the gateway created, from the inventory it was created in.
fn remove_gateway_security_group<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    group_id: &str,
) {
    let Some(state) = ec2::service_state(engine) else {
        return;
    };
    let _removed = state.lock().remove_security_group(group_id);
}
