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
