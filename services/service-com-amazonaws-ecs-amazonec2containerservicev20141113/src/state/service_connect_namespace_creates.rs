// SPDX-License-Identifier: CC0-1.0

//! The Cloud Map namespace create Amazon ECS FILES for a cluster default naming a name nothing
//! holds, and the span before that namespace is there to be read.
//!
//! # The rule this module implements
//!
//! `ClusterServiceConnectDefaultsRequest$namespace` says of a reference nothing answers to: "If
//! you enter a new name, a Cloud Map namespace will be created" — a namespace Amazon ECS asks
//! CLOUD MAP for rather than one it holds itself. Creating a namespace is that service's own
//! asynchronous operation (its creates answer with an `OperationId` and the namespace follows),
//! so the call that accepts the cluster does not wait for it: the cluster STORES the ARN of the
//! namespace being created — the identifier every later reader of the cluster resolves it by —
//! while Cloud Map answers for that namespace only once the create has settled.
//!
//! So a client that reads the reference back out of the cluster and asks Cloud Map for it
//! straight away is told there is no such namespace, which is the signal that the default is not
//! usable yet; the same read once the create has settled answers with the namespace, named as
//! the request named it.
//!
//! The create is owed by the CLOCK and by no call — nothing is requested between the cluster
//! write and the namespace appearing — so the pass that materialises it
//! ([`settle_service_connect_namespaces`]) is run by the doors that write a Service Connect
//! configuration and by this store's clock pump, each applying only what was already due at the
//! instant it looks, so two reads at one instant answer identically.
//!
//! A create still in flight is also what a SECOND reference to the same new name resolves to
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::filed_service_connect_namespace`]):
//! the name is created once, so a second cluster defaulting to it joins the namespace the first
//! one asked for rather than asking for another of that name.
//!
//! LOCK ORDER: as in [`super::service_connect_cloud_map`], no two store locks are ever held at
//! once — this store's is taken for what it has filed and RELEASED before Cloud Map's is taken
//! for the write, which is what keeps a cycle between the two stores unreachable.

use super::*;

use ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state as cloud_map;

/// How long the Cloud Map namespace create Amazon ECS files for a cluster's Service Connect
/// default takes to settle.
///
/// EMULATOR-CHOSEN — neither service publishes a duration for it — and deliberately non-zero:
/// the create is asynchronous, so a client that reads the stored reference back and asks Cloud
/// Map for that namespace straight after the cluster write still finds the namespace not there,
/// exactly as it would of the real pair of services.
pub const SERVICE_CONNECT_NAMESPACE_CREATE_SPAN: Duration = Duration::from_secs(3);

/// How many namespace creates this store holds IN FLIGHT at once.
///
/// This module's OWN ceiling, not an AWS quota: an entry stands for a create that has been filed
/// and not settled yet, and the clock takes every entry out within one span, so nothing a
/// realistic client does comes near it. It is the backstop that keeps a caller filing creates
/// without end from growing the map without end, and it is far above the namespaces one account
/// may hold anyway ([`cloud_map::MAX_NAMESPACES`]).
const MAX_SERVICE_CONNECT_NAMESPACE_CREATES: usize = 1_000;

/// The `OperationType` Cloud Map files for a namespace create, so the namespace Amazon ECS asked
/// for carries the same `CREATE_NAMESPACE` operation record a caller's own create files.
const CREATE_NAMESPACE_OPERATION: &str = "CREATE_NAMESPACE";

/// The `OperationTargetType` that operation names the namespace under.
const NAMESPACE_OPERATION_TARGET: &str = "NAMESPACE";

/// The `NamespaceType` of the namespace Amazon ECS asks for: the API-only kind, the one
/// `CreateHttpNamespace` makes, which is what Service Connect discovers through
/// `DiscoverInstances`.
const CLOUD_MAP_NAMESPACE_TYPE_HTTP: &str = "HTTP";

/// ONE Cloud Map namespace create Amazon ECS has filed for a cluster's Service Connect default
/// and that Cloud Map has not answered for yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConnectNamespaceCreate {
    /// The `Id` the namespace is being created under, which is the identifier the ARN the
    /// cluster stores carries.
    pub id: String,
    /// The `Name` the create asks for: the reference the cluster write named, which is also what
    /// a default `dnsName` is qualified with.
    pub name: String,
    /// The namespace's `Arn`, the value the cluster stores as its Service Connect default.
    pub arn: String,
    /// The instant the create was filed at, which is the namespace's own `CreateDate`: the
    /// namespace was created when Amazon ECS asked for it, not when the pass that materialises
    /// it happened to look.
    pub filed_at: SystemTime,
}

impl ServiceConnectNamespaceCreate {
    /// The instant this create settles at, after which Cloud Map answers for the namespace
    /// ([`SERVICE_CONNECT_NAMESPACE_CREATE_SPAN`]).
    ///
    /// Derived from the instant it was filed at, so it is the same instant however often it is
    /// asked for and whoever asks.
    #[must_use]
    pub fn settles_at(&self) -> SystemTime {
        self.filed_at + SERVICE_CONNECT_NAMESPACE_CREATE_SPAN
    }

    /// The namespace this create is OF, as a resolved reference reports it — a namespace whose
    /// create is still in flight.
    fn namespace(&self) -> ServiceConnectNamespace {
        ServiceConnectNamespace {
            id: self.id.clone(),
            name: self.name.clone(),
            arn: self.arn.clone(),
            pending_create: true,
        }
    }
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// File the Cloud Map namespace create `namespace` names, due to settle
    /// [`SERVICE_CONNECT_NAMESPACE_CREATE_SPAN`] from `now`.
    ///
    /// A create already filed for that namespace is NOT re-filed: the same create being asked
    /// for again — a repeat of the cluster write, or a second cluster defaulting to the same new
    /// name — is one create, so the instant it settles at stays the instant the first call put
    /// it on the clock rather than being pushed back by every later caller.
    pub fn file_service_connect_namespace_create(
        &mut self,
        namespace: &ServiceConnectNamespace,
        now: SystemTime,
    ) {
        if self
            .service_connect_namespace_creates
            .contains_key(&namespace.id)
        {
            return;
        }
        if self.service_connect_namespace_creates.len() >= MAX_SERVICE_CONNECT_NAMESPACE_CREATES {
            return;
        }
        self.service_connect_namespace_creates.insert(
            namespace.id.clone(),
            ServiceConnectNamespaceCreate {
                id: namespace.id.clone(),
                name: namespace.name.clone(),
                arn: namespace.arn.clone(),
                filed_at: now,
            },
        );
    }

    /// The namespace `reference` names among the creates still IN FLIGHT, or `None` when it
    /// names none of them.
    ///
    /// The same reading of "which namespace does this reference name" the store that owns
    /// namespaces makes ([`super::resolved_namespace`]): naming one namespace by its name, by its
    /// ARN or by the id that ARN ends with is naming the same namespace ([`namespace_key`]), so a
    /// client that reads the ARN back off the cluster and a second cluster write that names the
    /// name both resolve to the one create.
    pub fn filed_service_connect_namespace(
        &self,
        reference: &str,
    ) -> Option<ServiceConnectNamespace> {
        let key = namespace_key(reference);
        self.service_connect_namespace_creates
            .values()
            .find(|filed| filed.id == key || filed.name == key)
            .map(ServiceConnectNamespaceCreate::namespace)
    }

    /// The earliest instant at which a filed namespace create settles, if any — one of the
    /// instants the clock pump waits for, since the namespace appears whether or not anybody
    /// calls again.
    pub fn next_service_connect_namespace_create_due_at(&self) -> Option<SystemTime> {
        self.service_connect_namespace_creates
            .values()
            .map(ServiceConnectNamespaceCreate::settles_at)
            .min()
    }

    /// The creates whose instant has passed at `now`, TAKEN out of the store: each of them is
    /// about to be written into Cloud Map's own records, after which this store holds nothing
    /// about it ([`settle_service_connect_namespaces`]).
    fn settled_service_connect_namespace_creates(
        &mut self,
        now: SystemTime,
    ) -> Vec<ServiceConnectNamespaceCreate> {
        let settled: Vec<String> = self
            .service_connect_namespace_creates
            .values()
            .filter(|filed| filed.settles_at() <= now)
            .map(|filed| filed.id.clone())
            .collect();
        settled
            .into_iter()
            .filter_map(|id| self.service_connect_namespace_creates.remove(&id))
            .collect()
    }
}

/// Create in CLOUD MAP's own store every namespace whose create has settled at `now`.
///
/// What the clock owes a cluster whose Service Connect default named a name nothing held: the
/// namespace Amazon ECS asked for appears under the id the cluster already stores the ARN of, so
/// every reader of that cluster resolves one namespace and Cloud Map's own reads answer for it.
///
/// Safe to call from a REPORTING operation: it applies only what the stored instant had already
/// made due, so a caller reading before that instant still finds the namespace missing and two
/// reads at one instant answer identically.
///
/// Called with NO guard of this service's store held (this module's LOCK ORDER note). An engine
/// carrying no Cloud Map store has nowhere to create a namespace, so nothing is taken off the
/// clock for it: the creates stay filed until there is a store to write them into.
pub fn settle_service_connect_namespaces<Eng: Send + Sync + 'static>(engine: &Eng, now: SystemTime) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let Some(cloud_map_state) = cloud_map::service_state(engine) else {
        return;
    };
    let settled = {
        let mut guard = state.lock();
        guard.settled_service_connect_namespace_creates(now)
    };
    if settled.is_empty() {
        return;
    }
    let mut store = cloud_map_state.lock();
    // Every transition that store's own clock already owes, applied before the create is made:
    // a namespace whose delete has settled is gone, so the name this create asks for is judged
    // against what Cloud Map really holds now.
    store.advance(now);
    for create in &settled {
        create_filed_namespace(&mut store, create, now);
    }
}

/// Write ONE filed create into Cloud Map's records, as that service's own create would.
///
/// Nothing is written for a create Cloud Map cannot carry out, exactly as that service would
/// refuse it: a namespace already held under this id is this create having already been made,
/// and a NAME another namespace has taken in the meantime is the create being refused for the
/// name it asked for (`NamespaceAlreadyExists`, "The namespace that you're trying to create
/// already exists"), which leaves the cluster's stored reference naming a namespace that is not
/// there — the state a reference whose create failed is in. A store holding its quota of
/// namespaces has no room for another.
fn create_filed_namespace(
    store: &mut cloud_map::ComAmazonawsServicediscoveryRoute53autonamingV20170314State,
    create: &ServiceConnectNamespaceCreate,
    now: SystemTime,
) {
    if store.namespaces.contains_key(&create.id)
        || store.namespace_ids_by_name.contains_key(&create.name)
        || store.namespaces.len() >= cloud_map::MAX_NAMESPACES
    {
        return;
    }
    // The namespace carries the id of the operation its create filed, exactly as one created
    // over Cloud Map's own API does: a later create of the same name is answered against that
    // operation rather than against nothing.
    let operation_id = store.record_operation(
        CREATE_NAMESPACE_OPERATION,
        now,
        [(NAMESPACE_OPERATION_TARGET.to_string(), create.id.clone())],
    );
    let record = cloud_map::NamespaceRecord {
        id: create.id.clone(),
        arn: create.arn.clone(),
        name: create.name.clone(),
        namespace_type: CLOUD_MAP_NAMESPACE_TYPE_HTTP.to_string(),
        // Nothing describes a namespace Amazon ECS created for a cluster: the caller named it
        // and nothing else.
        description: None,
        create_date: create.filed_at,
        // This create is Amazon ECS's own rather than a client call being made idempotent, so it
        // carries no `CreatorRequestId`.
        creator_request_id: None,
        // An HTTP namespace is discovered under its own name and holds no hosted zone.
        http_name: Some(create.name.clone()),
        hosted_zone_id: None,
        soa_ttl: None,
        create_operation_id: Some(operation_id),
        tags: Vec::new(),
    };
    store
        .namespace_ids_by_name
        .insert(create.name.clone(), create.id.clone());
    store.namespaces.insert(create.id.clone(), record);
}
