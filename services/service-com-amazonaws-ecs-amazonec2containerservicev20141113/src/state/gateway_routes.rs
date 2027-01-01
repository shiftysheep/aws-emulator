// SPDX-License-Identifier: CC0-1.0

//! The GATEWAY ROUTES this account holds: what a service's gateway CONNECTOR and a gateway's
//! cluster ASSOCIATION together bring into being, and the one projection every route read
//! reports it through.
//!
//! `GatewayRoute` is "the association between a service and a gateway and the service-specific
//! infrastructure that the gateway manages for the service's revisions", and a service attaches
//! itself to a gateway's ingress path through a connector — `GatewayConnector`: "A gateway
//! connector that attaches an Amazon ECS service to a gateway ingress path. The connector
//! specifies the service port that receives gateway-managed ingress traffic". So a route is not
//! a resource a call of its own creates: it EXISTS exactly while
//!
//! * a service of this account declares a gateway connector, and
//! * the cluster that service runs in is associated with a gateway
//!   ([`super::GatewayClusterAssociationRecord`]) — "After a cluster is associated with a
//!   gateway, services in that cluster can use the gateway for ingress" — and
//! * that gateway's ingress path is one the connector applies to
//!   (`GatewayConnectorFilters$accessTypes`: "The access types of the gateway ingress paths that
//!   the connector applies to").
//!
//! One connector can therefore hold routes on several gateways at once, which is why the
//! connections a revision reports are a LIST bounded by the gateways one cluster may be
//! associated with (`ECSManagedResources$gatewayConnections`, length ..5, against
//! [`super::MAX_GATEWAYS_PER_CLUSTER`]).
//!
//! Two passes keep the set of routes and the state it is derived from in step, and they are
//! deliberately different passes:
//!
//! * [`ComAmazonawsEcsAmazonec2containerservicev20141113State::settle_gateway_routes`] is called
//!   by the operations that bring a route into being — the create or update of a service that
//!   declares a connector, and the association of a gateway with a cluster — so the route is
//!   minted by the CALL that asks for it;
//! * [`ComAmazonawsEcsAmazonec2containerservicev20141113State::advance_gateway_routes`] runs on
//!   the clock pass, so it only materialises what was owed at that instant whether or not
//!   anybody called: the route whose creation has finished reports [`GATEWAY_ROUTE_ACTIVE`], and
//!   the route whose service or association is gone goes with it.
//!
//! The set is bounded by the resources it is derived from — the services this store holds
//! ([`super::MAX_SERVICES`]) times the gateways it holds ([`super::MAX_GATEWAYS`]) — so nothing
//! here can grow the store on its own.

use ::std::collections::{BTreeMap, HashSet};
use ::std::time::SystemTime;

use crate::ops::types::{
    GatewayConnector, GatewayRoute, GatewayRouteAlbResources, GatewayRouteResources,
    GatewayRouteSummary,
};

use super::{
    cluster_region_of_arn, uuid_from_sequence,
    ComAmazonawsEcsAmazonec2containerservicev20141113State, ARN_NAMESPACE, TRANSITION_SPAN,
};

/// The resource-type segment a gateway route's ARN carries.
pub const GATEWAY_ROUTE_RESOURCE_TYPE: &str = "gateway-route";

/// `InvalidParameterException$message` for a route listing's `service` filter that names a
/// service by NAME while the request holds the listing to no cluster.
///
/// `ListGatewayRoutes$service`: "Because services can span clusters, a service name isn't
/// necessarily unique and can match multiple services" — and this listing is of the ACCOUNT, so
/// a bare name leaves the services of every cluster in scope and singles out none of them. The
/// two identifiers that DO name one service are the ones the sentence names: a full service ARN,
/// which carries the cluster that hosts the service (`service/<cluster>/<name>`), or a name
/// beside the `cluster` the name is to be read in. RECORDED wording: the whole sentence is fixed
/// text, naming neither the member nor the value the request carried.
pub const AMBIGUOUS_SERVICE_FILTER_MESSAGE: &str =
    "The service identifier is ambiguous; supply a full service ARN or a service name together \
     with its cluster";

/// The refusal a route listing's `service` filter earns when it names a service ambiguously, or
/// `None` when it names ONE service — an ARN, or a name beside a cluster filter — and for a
/// request that filters by no service at all.
///
/// Decided from the REQUEST alone, so it is answered before any service is resolved: a filter
/// that names several services names none of them whatever this account holds, and a listing
/// served for it would report the routes of a service the caller never asked about.
pub fn ambiguous_service_filter_violation(
    service: Option<&str>,
    cluster: Option<&str>,
) -> Option<&'static str> {
    let service = service.map(str::trim).filter(|value| !value.is_empty())?;
    let named_by_the_filter = cluster
        .map(str::trim)
        .is_some_and(|cluster| !cluster.is_empty());
    let (hosted_by, _service_name) = super::cluster_and_service_from_reference(service);
    (hosted_by.is_none() && !named_by_the_filter).then_some(AMBIGUOUS_SERVICE_FILTER_MESSAGE)
}

/// `InvalidParameterException$message` for a `gatewayRouteArn` that is in no form a gateway
/// route's ARN takes — one the route read cannot address any route of any account by.
///
/// Fixed text about the ARN, carrying nothing of the request, exactly as this surface words an
/// invalid `gateway` identifier ([`super::GATEWAY_IDENTIFIER_INVALID_MESSAGE`]). RECORDED
/// behaviour, stated once here because the same sentence answers a request that carries no
/// `gatewayRouteArn` at all (`crate::service::refusal_wording::gateways`) and one that carries a
/// value no route ARN is spelled in.
pub const GATEWAY_ROUTE_ARN_INVALID_MESSAGE: &str = "The gateway route ARN is invalid";

/// `ResourceNotFoundException$message` for a well-formed `gatewayRouteArn` this account holds
/// no gateway route under — "The specified resource wasn't found", worded for this resource the
/// way this service words every other missing resource of its own ("Cluster not found.",
/// "Gateway not found.").
pub const GATEWAY_ROUTE_NOT_FOUND_MESSAGE: &str = "Gateway route not found.";

/// `GatewayRouteStatus` of a route that is there and carrying traffic —
/// `GatewayRouteStatus$ACTIVE`: "The gateway route is active and routing traffic."
pub const GATEWAY_ROUTE_ACTIVE: &str = "ACTIVE";

/// `GatewayRouteStatus` of a route whose infrastructure the gateway is still putting in place
/// — `GatewayRouteStatus$CREATE_IN_PROGRESS`: "The gateway route is being created."
///
/// The status a route is in from the call that brings it into being until the creation falls
/// due, because the gateway creates the service-specific infrastructure for it ("The load
/// balancers and other infrastructure that a gateway manages aren't created until a service in
/// an associated cluster begins using the gateway") rather than the call doing it.
pub const GATEWAY_ROUTE_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// The ARN of a gateway route:
/// `arn:aws:ecs:<region>:<account>:gateway-route/<gatewayName>/<gatewayId>/<id>`.
///
/// Named under the GATEWAY whose ingress path the route is on — the gateway's own resource path,
/// its name and the id that tells it from another gateway of that name ([`super::gateway_arn`]) —
/// and then an id of the route's own, exactly as this service names every other resource that
/// belongs to another under its parent's path (`service-revision/<cluster>/<service>/<id>`,
/// `task-set/<cluster>/<service>/<id>`). RECORDED shape of this ARN; the model puts no pattern on
/// `gatewayRouteArn`, and every segment here is a value of the request or of this store rather
/// than fixed text.
pub fn gateway_route_arn(region: &str, gateway_name: &str, gateway_id: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{GATEWAY_ROUTE_RESOURCE_TYPE}/{gateway_name}/{gateway_id}/{id}"),
    )
}

/// WHICH route this is: the gateway whose ingress path it is on, the service it routes traffic
/// to, and the service port the connector named.
///
/// The three facts that identify the relation a route IS, so a route is minted once for them and
/// found again by them however many calls read or write around it. The service is keyed by its
/// ARN, which carries its cluster, so one service name in two clusters is two services with
/// routes of their own.
pub type GatewayRouteKey = (String, String, String);

/// ONE gateway route: the relation between a service and a gateway, and the status the gateway's
/// work on it has reached.
#[derive(Debug, Clone)]
pub struct GatewayRouteRecord {
    pub arn: String,
    pub gateway_arn: String,
    pub cluster_arn: String,
    pub service_arn: String,
    /// `GatewayRouteSummary$serviceContainerPortName`: "The task definition container port name
    /// that the route targets on the service" — the port the connector names
    /// (`GatewayConnector$portName`).
    pub service_container_port_name: String,
    /// `GatewayRouteStatus` the route is in.
    pub status: String,
    /// The infrastructure the gateway has created FOR THIS ROUTE — its listener rule, the
    /// target group that rule forwards to, the certificate the listener presents for the host
    /// the route is reached at and the ingress rule the gateway manages on the service's own
    /// security group ([`super::GatewayRouteManagedResources`]).
    ///
    /// `None` until that work is done: the gateway creates it as part of creating the route,
    /// so a route still reporting [`GATEWAY_ROUTE_CREATE_IN_PROGRESS`] has none of it yet, and
    /// a route whose gateway has allocated no load balancer has nothing to put it on.
    pub managed_resources: Option<super::GatewayRouteManagedResources>,
    /// When the creation of the route's infrastructure falls due, for a route the gateway is
    /// still creating. The status is the CLOCK's from the instant the route exists
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::advance_gateway_routes`]), so
    /// a caller reading straight after the call that brought it into being still sees the
    /// transient status the real service reports.
    pub active_due_at: Option<SystemTime>,
}

impl GatewayRouteRecord {
    /// The `GatewayRouteSummary` a route LISTING reports this record through — "a summary of a
    /// gateway route that is returned by the `ListGatewayRoutes` operation": the route's own ARN,
    /// the three resources it relates, the port it targets and the status it is in, each read off
    /// the stored record so two reads of one route cannot disagree.
    pub fn summary(&self) -> GatewayRouteSummary {
        GatewayRouteSummary {
            gateway_route_arn: Some(self.arn.clone()),
            gateway_arn: Some(self.gateway_arn.clone()),
            cluster_arn: Some(self.cluster_arn.clone()),
            service_arn: Some(self.service_arn.clone()),
            service_container_port_name: Some(self.service_container_port_name.clone()),
            status: Some(self.status.clone()),
        }
    }

    /// The `GatewayRoute` the route's own READ reports this record through — "the association
    /// between a service and a gateway and the service-specific infrastructure that the gateway
    /// manages for the service's revisions" — carrying `resources`, the infrastructure the
    /// gateway has allocated for the traffic this route carries
    /// ([`super::gateway_route_alb_resources`]).
    ///
    /// The three facts about the relation itself are the ones the LISTING reports beside it
    /// ([`Self::summary`]), read off the same stored record, so the read and the listing cannot
    /// disagree about one route.
    ///
    /// `serviceUrl` is "the URL for accessing the service, including the `https://` scheme":
    /// the address the gateway publishes this route's service at, which is the address this
    /// emulator answers that gateway's load balancer at ([`super::route_resources`]). A route
    /// whose infrastructure is still being created has none yet, and reports no URL rather than
    /// an address nothing answers.
    pub fn view(&self, resources: Vec<GatewayRouteAlbResources>) -> GatewayRoute {
        GatewayRoute {
            gateway_route_arn: Some(self.arn.clone()),
            service_arn: Some(self.service_arn.clone()),
            service_container_port_name: Some(self.service_container_port_name.clone()),
            status: Some(self.status.clone()),
            service_url: self
                .managed_resources
                .as_ref()
                .map(|managed| managed.service_url.clone()),
            // Grouped by gateway TYPE, as every report of gateway-managed infrastructure is:
            // this service's one gateway type is the host-based shared Application Load
            // Balancer, which is the one member `GatewayRouteResources` declares.
            resources: Some(GatewayRouteResources::hostSharedAlb(resources)),
        }
    }
}

/// A route the state OWES: the key that identifies it and the resources it relates, before this
/// store has minted an ARN for it.
#[derive(Debug, Clone)]
struct OwedGatewayRoute {
    key: GatewayRouteKey,
    gateway_name: String,
    gateway_id: String,
    gateway_arn: String,
    cluster_arn: String,
    service_arn: String,
    port_name: String,
}

/// Whether the ingress path of a gateway whose access type is `access_type` is one `connector`
/// applies to.
///
/// `GatewayConnectorFilters$accessTypes`: "The access types of the gateway ingress paths that the
/// connector applies to", so a connector that names some applies to those and a connector that
/// names none applies to every ingress path of the gateways its cluster is associated with.
fn connector_covers(connector: &GatewayConnector, access_type: &str) -> bool {
    connector
        .filters
        .as_ref()
        .and_then(|filters| filters.access_types.as_ref())
        .filter(|wanted| !wanted.is_empty())
        .is_none_or(|wanted| wanted.iter().any(|named| named == access_type))
}

/// `InvalidParameterException$message` for a service whose gateway connector would carry ingress
/// traffic over no gateway at all, naming the CLUSTER the request addressed.
///
/// A connector "attaches an Amazon ECS service to a gateway ingress path", and the gateways whose
/// paths a service's connector can be attached to are the ones its CLUSTER is associated with —
/// "After a cluster is associated with a gateway, services in that cluster can use the gateway
/// for ingress" — so a connector in a cluster no such gateway is associated with attaches the
/// service to nothing. RECORDED behaviour: the call is refused rather than storing a service
/// whose connector could never route, and the sentence states the member that was submitted
/// (`gatewayConnectors`), the condition it ran into (the cluster has no gateway associated with
/// it) and the cluster it ran into it in. The cluster identifier is the ONE variable part: it is
/// the cluster the request named, since the refusal is about the one the call addressed.
pub fn unassociated_gateway_connector_message(cluster: &str) -> String {
    format!(
        "gatewayConnectors were specified but no gateways are associated with cluster {cluster}"
    )
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// The refusal a service that declares `connectors` in the cluster `cluster_arn` names earns
    /// when that cluster has no gateway ingress path for a connector to attach to at all, or
    /// `None` when it has one — including the `None` of a service that declares no connector.
    ///
    /// A connector "attaches an Amazon ECS service to a gateway ingress path", and the paths a
    /// service's connector can be attached to are the ones its CLUSTER is associated with ("After
    /// a cluster is associated with a gateway, services in that cluster can use the gateway for
    /// ingress") — so a connector in a cluster no gateway is associated with attaches the service
    /// to nothing. Decided off the associations this store holds, so associating a gateway with
    /// the cluster is what makes the same request serveable.
    ///
    /// The connector's own FILTERS are not asked about here: they select WHICH of the cluster's
    /// ingress paths the connector applies to (`GatewayConnectorFilters$accessTypes`), so a
    /// connector that applies to none of the paths the cluster happens to have today is a
    /// connector holding no route rather than a request Amazon ECS will not serve — which is what
    /// lets a service narrow its filters while its cluster's associations change under it.
    ///
    /// `requested_cluster` is the cluster reference the REQUEST carried, which the refusal names
    /// ([`unassociated_gateway_connector_message`]); a request that named none addressed the
    /// cluster by its default, so the sentence names the cluster this call resolved instead.
    pub fn unassociated_gateway_connector_refusal(
        &self,
        cluster_arn: &str,
        requested_cluster: Option<&str>,
        connectors: &[GatewayConnector],
    ) -> Option<String> {
        let associated = self
            .gateways
            .values()
            .any(|gateway| gateway.cluster_associations.contains_key(cluster_arn));
        (!connectors.is_empty() && !associated).then(|| {
            let named = requested_cluster
                .map(str::trim)
                .filter(|reference| !reference.is_empty())
                .unwrap_or(cluster_arn);
            unassociated_gateway_connector_message(named)
        })
    }

    /// The gateway route `arn` names together with the gateway that carries it, and `None` for
    /// an ARN this account holds no route under.
    ///
    /// A route is keyed by the relation it IS ([`GatewayRouteKey`]) rather than by its ARN, so
    /// the read that addresses one BY its ARN (`DescribeGatewayRoute$gatewayRouteArn`) resolves
    /// it here — over the routes this account holds, which the resources a route is derived from
    /// bound ([`Self::gateway_routes_owed`]).
    pub fn gateway_route(&self, arn: &str) -> Option<(&str, &GatewayRouteRecord)> {
        let arn = arn.trim();
        self.gateway_routes
            .iter()
            .find(|(_, route)| route.arn == arn)
            .map(|((gateway_name, _, _), route)| (gateway_name.as_str(), route))
    }

    /// Mint the id of ONE gateway route: the value that route's ARN ends with, spelled as the
    /// hyphenated 36-character identifier Amazon ECS spells an id of this kind in
    /// ([`uuid_from_sequence`]).
    ///
    /// The counter is what makes every route this account holds carry an id of its own, so a
    /// route re-made for the same service, gateway and port — after the connector was taken off
    /// and put back — is told from the one before it by its ARN.
    fn next_gateway_route_id(&mut self) -> String {
        self.next_gateway_route_seq += 1;
        uuid_from_sequence(self.next_gateway_route_seq)
    }

    /// Every route the state as it now stands owes, in a deterministic order, so the ids this
    /// store mints for a batch of them do not depend on how its maps happen to be laid out.
    fn gateway_routes_owed(&self) -> Vec<OwedGatewayRoute> {
        let mut owed: Vec<OwedGatewayRoute> = Vec::new();
        for service in self.services.values() {
            // A route carries ingress traffic to a service that is THERE: a service a delete is
            // draining away, or one a delete has taken out of the cluster, uses no gateway.
            if !service.is_active() {
                continue;
            }
            for connector in &service.gateway_connectors {
                for gateway in self.gateways.values() {
                    if !gateway
                        .cluster_associations
                        .contains_key(&service.cluster_arn)
                    {
                        continue;
                    }
                    if !connector_covers(connector, &gateway.access_type) {
                        continue;
                    }
                    owed.push(OwedGatewayRoute {
                        key: (
                            gateway.name.clone(),
                            service.arn.clone(),
                            connector.port_name.clone(),
                        ),
                        gateway_name: gateway.name.clone(),
                        gateway_id: gateway.id.clone(),
                        gateway_arn: gateway.arn.clone(),
                        cluster_arn: service.cluster_arn.clone(),
                        service_arn: service.arn.clone(),
                        port_name: connector.port_name.clone(),
                    });
                }
            }
        }
        owed.sort_by(|left, right| left.key.cmp(&right.key));
        owed
    }

    /// Bring the routes this store holds in line with the services and associations it now
    /// holds, as of `now`: the route a call has just brought into being is minted, and the one
    /// nothing holds any longer is gone.
    ///
    /// Called by the operations that CHANGE what a route is derived from — the create or update
    /// of a service that declares a gateway connector, and the association of a gateway with a
    /// cluster — so a route is minted by the call that asks for it rather than by whoever reads
    /// next.
    pub fn settle_gateway_routes(&mut self, now: SystemTime) {
        self.advance_gateway_routes(now);
        for route in self.gateway_routes_owed() {
            if self.gateway_routes.contains_key(&route.key) {
                continue;
            }
            let region = cluster_region_of_arn(&route.cluster_arn).to_string();
            let id = self.next_gateway_route_id();
            let record = GatewayRouteRecord {
                arn: gateway_route_arn(&region, &route.gateway_name, &route.gateway_id, &id),
                gateway_arn: route.gateway_arn,
                cluster_arn: route.cluster_arn,
                service_arn: route.service_arn,
                service_container_port_name: route.port_name,
                // The gateway creates the route's infrastructure, so a route begins where that
                // work does and reaches [`GATEWAY_ROUTE_ACTIVE`] once it falls due.
                status: GATEWAY_ROUTE_CREATE_IN_PROGRESS.to_string(),
                active_due_at: Some(now + TRANSITION_SPAN),
                // The infrastructure the gateway creates for the route arrives with that work,
                // through the pass that writes the services holding it
                // ([`super::settle_gateway_route_resources`]).
                managed_resources: None,
            };
            self.gateway_routes.insert(route.key, record);
        }
    }

    /// Materialise the route transitions the clock has already made due, as of `now`: a route
    /// whose creation has finished is `ACTIVE`, and a route nothing holds any longer is gone —
    /// both owed at this instant whether or not anybody called.
    ///
    /// A route exists only while the service's connector and the gateway's cluster association
    /// do, so the removal is owed from the instant either goes: `DisassociateGatewayFromCluster`
    /// removes "all of the gateway routes for the cluster", and a service that is being deleted
    /// takes its own route with it.
    pub fn advance_gateway_routes(&mut self, now: SystemTime) {
        if self.gateways.is_empty() && self.gateway_routes.is_empty() {
            return;
        }
        let owed: HashSet<GatewayRouteKey> = self
            .gateway_routes_owed()
            .into_iter()
            .map(|route| route.key)
            .collect();
        // A route nothing holds any longer takes its own infrastructure with it: the resources
        // the gateway created for it are queued for release here, under this store's own lock,
        // and given back by the pass that writes the services holding them
        // ([`super::settle_gateway_route_resources`]).
        let gone: Vec<GatewayRouteKey> = self
            .gateway_routes
            .keys()
            .filter(|key| !owed.contains(*key))
            .cloned()
            .collect();
        for key in gone {
            if let Some(mut removed) = self.gateway_routes.remove(&key) {
                self.release_gateway_route_resources_of(&mut removed);
            }
        }
        for route in self.gateway_routes.values_mut() {
            if let Some(due) = route.active_due_at {
                if due <= now {
                    route.active_due_at = None;
                    route.status = GATEWAY_ROUTE_ACTIVE.to_string();
                }
            }
        }
    }
}

/// The routes this account holds, keyed by the relation each one IS ([`GatewayRouteKey`]) — the
/// map [`ComAmazonawsEcsAmazonec2containerservicev20141113State`] carries, named here beside the
/// record it holds.
pub type GatewayRoutes = BTreeMap<GatewayRouteKey, GatewayRouteRecord>;
