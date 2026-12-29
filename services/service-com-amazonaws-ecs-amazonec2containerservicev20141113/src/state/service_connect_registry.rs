// SPDX-License-Identifier: CC0-1.0

//! The Cloud Map services Amazon ECS CREATES for a service that enables Service Connect, and
//! the `serviceConnectResources` its deployment publishes them as.
//!
//! `ServiceConnectService$discoveryName` is "the name of the new Cloud Map service that Amazon
//! ECS creates for this Amazon ECS service", defaulted to the entry's `portName` when the
//! entry states none ([`super::service_connect_discovery_name`]), and
//! `Deployment$serviceConnectResources` is "the list of Service Connect resources that are
//! associated with this deployment. Each list entry maps a discovery name to a Cloud Map
//! service name", where `ServiceConnectServiceResource$discoveryArn` is "the Amazon Resource
//! Name (ARN) for the service in Cloud Map that matches the discovery name for this Service
//! Connect resource".
//!
//! So enabling Service Connect is not a configuration a service merely CARRIES: it is a write
//! into Cloud Map. One Cloud Map service per `services[]` entry is created in the namespace the
//! configuration names, and the pair (discovery name, that service's ARN) is what the
//! service's deployment reports — so a client that reads the deployment back can resolve each
//! `discoveryArn` through Cloud Map's own `GetService` and find the entry in the namespace's
//! `ListServices`.
//!
//! The Cloud Map service a Service Connect entry gets registers no DNS records: "a task can
//! resolve the `dnsName` for each of the `clientAliases` of a service. However a task can't
//! resolve the discovery names", so what Service Connect publishes is reached through the
//! namespace's API rather than through a resolver, which is Cloud Map's `HTTP` service type.
//!
//! The ARN is not minted here: a Cloud Map service's identifier is a FUNCTION of its namespace
//! and its name in that crate ([`::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::derived_service_id`]),
//! so the ARN Amazon ECS publishes on the deployment is the one Cloud Map's own reads answer
//! with.
//!
//! LOCK ORDER: [`settle_service_connect_resources`] takes this store's lock to read what the
//! services ask for, DROPS it, takes the Cloud Map store's lock to create what is missing, and
//! only then takes this store's lock again to record what was published — the same
//! one-directional discipline [`super::service_discovery`] follows, which is what keeps a
//! cycle between the two stores unreachable.

use super::*;

/// The Cloud Map alias of this file's one neighbour store.
use ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state as cloud_map;

/// `Service$Type` a Cloud Map service created for a Service Connect entry carries: `HTTP` is
/// the type of a service that registers no DNS records, which is what a discovery name is
/// (this module's header), and it is the type Cloud Map's own `CreateService` gives a service
/// created with no `DnsConfig`.
const CLOUD_MAP_SERVICE_TYPE_HTTP: &str = "HTTP";

/// ONE Cloud Map service one `services[]` entry of one ECS service asks Amazon ECS for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConnectRegistration {
    /// The ECS service that asks for it: the (cluster name, service name) key this store
    /// holds that service under.
    pub service_key: (String, String),
    /// `ServiceConnectConfiguration$namespace`: "the namespace name or full Amazon Resource
    /// Name (ARN) of the Cloud Map namespace", as the configuration (or the cluster's Service
    /// Connect default) states it — resolved to a namespace id by the Cloud Map store that
    /// owns it ([`super::cloud_map_namespace_ids`]).
    pub namespace_reference: String,
    /// The name of the Cloud Map service, which is also the `discoveryName` the deployment
    /// reports it under ([`super::service_connect_discovery_name`]).
    pub discovery_name: String,
    /// The Region of the ECS service's own ARN — "the namespace must be in the same Amazon Web
    /// Services Region as the Amazon ECS service", so it is the Region the Cloud Map service's
    /// ARN is written in too.
    pub region: String,
}

/// The Service Connect resources one ECS service's deployment publishes, keyed by the
/// (cluster name, service name) key this store holds that service under.
pub type ServiceConnectResources = HashMap<(String, String), Vec<ServiceConnectServiceResource>>;

/// What the ACTIVE services of this store ask Service Connect for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceConnectDemand {
    /// One per Cloud Map service a published `services[]` entry asks for.
    pub registrations: Vec<ServiceConnectRegistration>,
    /// The ACTIVE services that ask for NOTHING — one that does not use Service Connect, one
    /// that disabled it, and one that enables it without publishing an entry (a CLIENT of the
    /// namespace). Such a service publishes no resource, which is as derivable as a published
    /// one, so what it published before is withdrawn.
    pub publishing_nothing: Vec<(String, String)>,
}

/// What ONE settle derived: the resources each ECS service's deployment publishes, for the
/// services it could derive the WHOLE list for.
///
/// A service whose every entry resolved to a Cloud Map service is in here with exactly those
/// resources, and one that asks for nothing with an empty list. A service only PART of whose
/// entries resolved — the namespace it names is held by nothing, or the namespace holds its
/// quota of services — is absent: this settle cannot say what that service publishes, so it
/// says nothing about it rather than withdrawing what it published.
#[derive(Debug, Clone, Default)]
pub struct SettledServiceConnectResources {
    pub resources: ServiceConnectResources,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Every Cloud Map service the services of this store ask Service Connect for, as of the
    /// state it holds now.
    ///
    /// One per `services[]` entry of every ACTIVE service whose configuration enables Service
    /// Connect and resolves to a namespace
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::service_namespace`]): a
    /// service that does not use Service Connect asks for nothing, and one that enables it
    /// without publishing an entry is a CLIENT of the namespace and creates nothing.
    ///
    /// Two entries of ONE service that resolve to the same discovery name name ONE Cloud Map
    /// service ("this must be unique within the Cloud Map namespace"), so it is asked for once.
    ///
    /// Bounded by this store: at most [`MAX_SERVICE_CONNECT_SERVICES`] entries of one
    /// configuration are read, over the services it holds ([`MAX_SERVICES`]).
    ///
    /// A service that is NOT `ACTIVE` is not considered at all: a deleted or draining service
    /// asks for nothing and publishes what it published, so nothing here speaks for it.
    pub fn service_connect_demand(&self) -> ServiceConnectDemand {
        let mut demand = ServiceConnectDemand::default();
        for (key, service) in &self.services {
            if service.status != SERVICE_ACTIVE {
                continue;
            }
            let asked_before = demand.registrations.len();
            self.each_service_connect_registration(key, service, |registration| {
                demand.registrations.push(registration);
            });
            if demand.registrations.len() == asked_before {
                demand.publishing_nothing.push(key.clone());
            }
        }
        demand
    }

    /// Hand each Cloud Map service ONE service's published entries ask for to `visit`.
    fn each_service_connect_registration(
        &self,
        key: &(String, String),
        service: &ServiceRecord,
        mut visit: impl FnMut(ServiceConnectRegistration),
    ) {
        let (Some(namespace_reference), Some(configuration), Some(region)) = (
            self.service_namespace(service),
            service.service_connect_configuration.as_ref(),
            arn_region(&service.arn),
        ) else {
            return;
        };
        let mut asked = HashSet::new();
        for entry in configuration
            .services
            .iter()
            .flatten()
            .take(MAX_SERVICE_CONNECT_SERVICES)
        {
            let discovery_name = service_connect_discovery_name(entry);
            if discovery_name.is_empty() || !asked.insert(discovery_name.to_string()) {
                continue;
            }
            visit(ServiceConnectRegistration {
                service_key: key.clone(),
                namespace_reference: namespace_reference.clone(),
                discovery_name: discovery_name.to_string(),
                region: region.clone(),
            });
        }
    }

    /// Record on each service of `settled` the Service Connect resources its deployment now
    /// publishes.
    ///
    /// Exactly what `settled` holds for it: a service whose configuration no longer asks for a
    /// resource — one that disabled Service Connect, or took an entry off — publishes it no
    /// longer, so the list is REPLACED rather than added to. A service `settled` says nothing
    /// about keeps what it published ([`SettledServiceConnectResources`]).
    pub fn record_service_connect_resources(&mut self, settled: &SettledServiceConnectResources) {
        for (key, resources) in &settled.resources {
            if let Some(service) = self.services.get_mut(key) {
                service.service_connect_resources = resources.clone();
            }
        }
    }
}

/// The fixed text Amazon ECS refuses a Service Connect configuration whose discovery name the
/// namespace already holds a Cloud Map service under with, followed by that namespace's ARN
/// ([`taken_discovery_name_refusal`]).
pub const DISCOVERY_NAME_TAKEN_MESSAGE_PREFIX: &str = "SC service is already used by ";

/// The discovery names ONE Service Connect configuration asks Amazon ECS to publish, in the
/// order its entries state them and with a repeat counted once.
///
/// Each is the name of the Cloud Map service that entry asks for — the entry's own
/// `discoveryName`, and otherwise its `portName`
/// ([`super::service_connect_discovery_name`]) — and an entry that names neither asks for
/// nothing. A configuration with Service Connect turned OFF publishes nothing at all, so it
/// asks for no name either.
///
/// Bounded by this store, as every read of a configuration's `services[]` is
/// ([`MAX_SERVICE_CONNECT_SERVICES`]).
#[must_use]
pub fn requested_discovery_names(
    configuration: Option<&ServiceConnectConfiguration>,
) -> Vec<String> {
    let Some(configuration) = configuration.filter(|configuration| configuration.enabled) else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for entry in configuration
        .services
        .iter()
        .flatten()
        .take(MAX_SERVICE_CONNECT_SERVICES)
    {
        let name = service_connect_discovery_name(entry);
        if name.is_empty() || names.iter().any(|held| held == name) {
            continue;
        }
        names.push(name.to_string());
    }
    names
}

/// What ONE service of this store asks Service Connect to publish in ONE namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConnectNameClaim {
    /// The (cluster name, service name) key this store holds that service under.
    pub service_key: (String, String),
    /// Whether that service is `ACTIVE`: a deleted one holds nothing in the namespace, since
    /// the Cloud Map service it asked for was Amazon ECS's to create and Amazon ECS's to take
    /// away with it.
    pub active: bool,
    /// The namespace its configuration names, in the spelling that configuration states it in
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::service_namespace`]).
    pub namespace_reference: String,
    /// The names it asks for there ([`requested_discovery_names`]).
    pub discovery_names: Vec<String>,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// What every service of this store asks Service Connect to publish, whatever its status.
    ///
    /// A service that asks for nothing is left out. The claims of the services that are NOT
    /// `ACTIVE` are carried too, marked as such: they are what says a Cloud Map service of
    /// that name in that namespace is one Amazon ECS created for an ECS service rather than
    /// one a client created of its own ([`taken_discovery_name_refusal`]).
    #[must_use]
    pub fn service_connect_name_claims(&self) -> Vec<ServiceConnectNameClaim> {
        self.services
            .iter()
            .filter_map(|(key, service)| {
                let namespace_reference = self.service_namespace(service)?;
                let discovery_names =
                    requested_discovery_names(service.service_connect_configuration.as_ref());
                (!discovery_names.is_empty()).then(|| ServiceConnectNameClaim {
                    service_key: key.clone(),
                    active: service.status == SERVICE_ACTIVE,
                    namespace_reference,
                    discovery_names,
                })
            })
            .collect()
    }
}

/// The refusal a service whose Service Connect configuration asks to publish a discovery name
/// its namespace already holds a Cloud Map service under earns, or `None` when every name it
/// asks for is the service's to take.
///
/// `ServiceConnectService$discoveryName` is "the name of the new Cloud Map service that Amazon
/// ECS creates for this Amazon ECS service. This must be unique within the Cloud Map
/// namespace" — so the name has to be FREE in that namespace for Amazon ECS to create the
/// service, and a configuration naming one that is taken is refused before anything is written
/// for it, with the namespace it is taken in named.
///
/// What counts as taken is the Cloud Map namespace's own membership, read from the store that
/// owns it: a name it holds a service under is taken, EXCEPT where that service is one Amazon
/// ECS created for this very ECS service (which is what lets a repeated create and an update
/// that restates the same configuration publish the same Cloud Map service again) or for an
/// ECS service that is no longer `ACTIVE` (whose Cloud Map service went with it, so the name
/// is free for the next service to take). A name no ECS service of this store accounts for is
/// a Cloud Map service a client created directly, and Amazon ECS cannot create a second
/// service of that name either.
///
/// `region`, `cluster_name` and `service_name` identify the service the configuration is being
/// written to, and `requested` is the configuration the request carries — a request carrying
/// none, or one with Service Connect turned off, asks for no name and is never refused here.
/// The namespace is the configuration's own, and otherwise the cluster's Service Connect
/// default ([`super::stored_service_connect_configuration`]), exactly as the stored
/// configuration resolves it.
///
/// LOCK ORDER as this module's header states it: this store's lock, RELEASED, then Cloud Map's
/// — never both at once. `None` where either store is unreachable, or where the namespace the
/// configuration names is held by nothing: there is then no membership to be taken in.
pub fn taken_discovery_name_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    cluster_name: &str,
    service_name: &str,
    requested: Option<&ServiceConnectConfiguration>,
) -> Option<String> {
    let asked = requested_discovery_names(requested);
    if asked.is_empty() {
        return None;
    }
    let service_key = (cluster_name.to_string(), service_name.to_string());
    // Under THIS store's lock alone: the namespace the configuration joins, and what the
    // account's services already ask for in it. Only owned values leave it.
    let (namespace_reference, claims) = {
        let state = service_state(engine)?;
        let store = state.lock();
        let namespace_reference = requested
            .and_then(|configuration| configuration.namespace.as_deref())
            .filter(|namespace| !namespace.is_empty())
            .map(str::to_string)
            .or_else(|| {
                store
                    .cluster(region, cluster_name)
                    .and_then(|cluster| cluster.service_connect_defaults.as_ref())
                    .and_then(|defaults| defaults.namespace.clone())
            })?;
        (namespace_reference, store.service_connect_name_claims())
    };
    // And under Cloud Map's lock alone, with ours released: which namespace each reference
    // names, and what that namespace holds a service under.
    let state = cloud_map::service_state(engine)?;
    let store = state.lock();
    let namespace = resolved_namespace(&store, &namespace_reference)?;
    let mut claimed_by_others = HashSet::new();
    let mut accounted_for = HashSet::new();
    for claim in &claims {
        if resolved_namespace(&store, &claim.namespace_reference)
            .is_none_or(|held| held.id != namespace.id)
        {
            continue;
        }
        for name in &claim.discovery_names {
            if claim.active && claim.service_key != service_key {
                claimed_by_others.insert(name.clone());
            }
            accounted_for.insert(name.clone());
        }
    }
    asked
        .iter()
        .any(|name| {
            // Taken: another ACTIVE service of this namespace publishes it, or no service of
            // this store accounts for it at all — and the namespace really does hold a Cloud
            // Map service under it.
            (claimed_by_others.contains(name) || !accounted_for.contains(name))
                && store.colliding_service(&namespace.id, name).is_some()
        })
        .then(|| format!("{DISCOVERY_NAME_TAKEN_MESSAGE_PREFIX}{}", namespace.arn))
}

/// Create the Cloud Map services the Service Connect configurations of this store's services
/// ask for, and record each on the service whose deployment publishes it.
///
/// Called by the operation that WRITES such a configuration (`CreateService`,
/// `UpdateService`): the Cloud Map services Amazon ECS creates for a Service Connect
/// deployment are created by the call that starts that deployment, so a read reports what is
/// already there rather than provisioning anything of its own.
///
/// Nothing happens when the Cloud Map store is unreachable (the engine is not the shared
/// in-memory one): there is then no namespace to create a service in, so there is nothing to
/// publish — which is why this answers nothing rather than failing the request that called it.
///
/// LOCK ORDER as this module's header states it: this store, then Cloud Map's, then this store
/// again, with at most one held at a time.
pub fn settle_service_connect_resources<Eng: Send + Sync + 'static>(engine: &Eng) {
    // The namespace create Amazon ECS filed for a cluster default that named a name nothing held
    // settles FIRST, so a service that joined that namespace is registered in it as soon as the
    // namespace is there ([`super::settle_service_connect_namespaces`]). Only what the stored
    // instant has already made due is applied, so this decides WHEN nothing.
    settle_service_connect_namespaces(engine, SystemTime::now());
    let Some(state) = service_state(engine) else {
        return;
    };
    let demand = state.lock().service_connect_demand();
    let Some(settled) = provision_service_connect_services(engine, &demand) else {
        return;
    };
    let mut guard = state.lock();
    guard.record_service_connect_resources(&settled);
}

/// Create in Cloud Map's OWN store the service each registration asks for, and answer with the
/// resource each ECS service's deployment publishes for it.
///
/// A name the namespace ALREADY holds a service under is that service: Service Connect names
/// the Cloud Map service after the discovery name, so the entry names the one that is there
/// rather than a second service of the same name — which is also what makes an update that
/// restates the same configuration publish the same ARNs.
///
/// A registration whose namespace that store holds no record of, and one the namespace holds
/// its quota of services for, publishes nothing: there is no Cloud Map service to report an ARN
/// of. Its ECS service is then left OUT of the answer altogether rather than reported as
/// publishing the rest, since what that service publishes is not something this settle could
/// derive ([`SettledServiceConnectResources`]).
///
/// `None` when the Cloud Map store is unreachable, which is not the same answer as "nothing is
/// published": nothing was read, so nothing of what the services already publish is withdrawn.
fn provision_service_connect_services<Eng: Send + Sync + 'static>(
    engine: &Eng,
    demand: &ServiceConnectDemand,
) -> Option<SettledServiceConnectResources> {
    let wanted = demand.registrations.as_slice();
    let mut published = ServiceConnectResources::new();
    // The namespace each configuration names, resolved by the store that owns namespaces —
    // taken with NO guard held, as the header states ([`cloud_map_namespace_ids`]).
    let namespaces = cloud_map_namespace_ids(
        engine,
        wanted
            .iter()
            .map(|registration| registration.namespace_reference.clone()),
    )?;
    let state = cloud_map::service_state(engine)?;
    let now = SystemTime::now();
    let mut store = state.lock();
    for registration in wanted {
        let Some(namespace_id) = namespaces
            .get(&registration.namespace_reference)
            .cloned()
            .flatten()
        else {
            continue;
        };
        let held = store
            .colliding_service(&namespace_id, &registration.discovery_name)
            .map(|service| service.arn.clone());
        let arn = match held {
            Some(arn) => arn,
            None => {
                if usize::try_from(store.service_count(&namespace_id)).unwrap_or(usize::MAX)
                    >= cloud_map::MAX_SERVICES_PER_NAMESPACE
                {
                    // The namespace holds its quota of services, so this entry has nowhere to
                    // be created; the ones already there are left alone.
                    continue;
                }
                let id = cloud_map::derived_service_id(&namespace_id, &registration.discovery_name);
                let arn = cloud_map::service_arn(&registration.region, &format!("service/{id}"));
                store.service_ids_by_namespace_and_name.insert(
                    (namespace_id.clone(), registration.discovery_name.clone()),
                    id.clone(),
                );
                store.services.insert(
                    id.clone(),
                    cloud_map::ServiceRecord {
                        id,
                        arn: arn.clone(),
                        name: registration.discovery_name.clone(),
                        namespace_id: namespace_id.clone(),
                        // Amazon ECS describes none of what it creates here: the service's
                        // account of itself is its name in its namespace.
                        description: None,
                        // No DNS record is registered for a Service Connect discovery name
                        // (this module's header), so the service carries no `DnsConfig` and is
                        // of the type a service without one has.
                        dns_config: None,
                        health_check_config: None,
                        health_check_custom_config: None,
                        service_type: CLOUD_MAP_SERVICE_TYPE_HTTP.to_string(),
                        create_date: now,
                        // Nothing supplied a `CreatorRequestId`: this create is Amazon ECS's
                        // own, not a client call being made idempotent.
                        creator_request_id: None,
                        tags: Vec::new(),
                        instances: BTreeMap::new(),
                        instances_revision: cloud_map::NO_INSTANCES_REVISION,
                        deregistered_instances: VecDeque::new(),
                        attributes: BTreeMap::new(),
                    },
                );
                arn
            }
        };
        published
            .entry(registration.service_key.clone())
            .or_default()
            .push(ServiceConnectServiceResource {
                discovery_name: Some(registration.discovery_name.clone()),
                discovery_arn: Some(arn),
            });
    }
    // A service publishes what this settle derived only when EVERY entry it asked for resolved
    // to a Cloud Map service; one that asks for nothing publishes nothing, and one whose list
    // came out short is left for the next settle to derive.
    let mut settled = SettledServiceConnectResources::default();
    for key in &demand.publishing_nothing {
        settled.resources.insert(key.clone(), Vec::new());
    }
    for (key, resources) in published {
        let asked = wanted
            .iter()
            .filter(|registration| registration.service_key == key)
            .count();
        if resources.len() == asked {
            settled.resources.insert(key, resources);
        }
    }
    Some(settled)
}
