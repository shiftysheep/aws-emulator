// SPDX-License-Identifier: CC0-1.0

//! The Cloud Map NAMESPACE a cluster's `serviceConnectDefaults` names, provisioned for a name
//! nothing holds — and how this store reads two spellings of one namespace as one namespace.
//!
//! # The rule this module implements
//!
//! `ClusterServiceConnectDefaultsRequest$namespace` is "The namespace name or full Amazon
//! Resource Name (ARN) of the Cloud Map namespace that's used when you create a service and
//! don't specify a Service Connect configuration ... If you enter an existing namespace name
//! or ARN, then that namespace will be used. Any namespace type is supported. ... If you
//! enter a new name, a Cloud Map namespace will be created", and `Cluster
//! $serviceConnectDefaults` reports "the namespace ... used when you create a service".
//!
//! So a cluster's default is a reference to a Cloud Map NAMESPACE, resolved at the call:
//!
//! * a reference that names a namespace Cloud Map holds — by its name, by the `HttpName` its
//!   instances are discovered under, or by the id a namespace ARN ends with — is that
//!   namespace;
//! * a NAME nothing holds is created, as the HTTP namespace Service Connect discovers
//!   through `DiscoverInstances` ([`provision_service_connect_namespace`]);
//! * an ARN nothing holds names a namespace that is not there to be defaulted to, and is
//!   refused ([`ServiceConnectDefaultRefusal`]).
//!
//! Either way the cluster STORES the namespace's ARN, so every reader of the cluster is given
//! an identifier that resolves in Cloud Map — and a service of that cluster that names no
//! namespace of its own joins it, which is what its stored configuration then names
//! ([`stored_service_connect_configuration`]). The Cloud Map SERVICE each `services[]` entry of
//! such a service is discovered as is the neighbouring module's
//! ([`super::service_connect_registry`]).
//!
//! Because the cluster holds the namespace's ARN while a service's own configuration may name
//! the same namespace by NAME, this store remembers what it learned when it resolved one
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::remember_namespace_name`]): the
//! namespace's id and its name. That is what lets the two spellings be read as ONE namespace,
//! and what a default `dnsName` is qualified with, with no cross-store read under this store's
//! guard.
//!
//! LOCK ORDER: every function here takes the CLOUD MAP store's lock holding no guard of this
//! service's store, exactly as the service-registry reconcile does
//! ([`super::service_discovery`]), so a cycle between the two stores stays unreachable.

use super::*;

/// The `NamespaceType` of the namespace Amazon ECS creates for a cluster default: the API-only
/// kind, the one `CreateHttpNamespace` makes.
const CLOUD_MAP_NAMESPACE_TYPE_HTTP: &str = "HTTP";

/// The `OperationType` Cloud Map files for a namespace create, so the namespace Amazon ECS
/// creates carries the same `CREATE_NAMESPACE` operation record a caller's own create files.
const CREATE_NAMESPACE_OPERATION: &str = "CREATE_NAMESPACE";

/// The `OperationTargetType` that operation names the namespace under.
const NAMESPACE_OPERATION_TARGET: &str = "NAMESPACE";

/// The prefix of a Cloud Map namespace id, as that service mints one.
const NAMESPACE_ID_PREFIX: &str = "ns";

/// How many (namespace id -> name) pairs this store remembers. EMULATOR-CHOSEN, and bounded
/// for the reason every map here is: the memory lives in the process for its lifetime, so a
/// caller creating namespaces without end cannot grow it without end. One entry per namespace
/// a cluster or a service of this store has joined is far inside it.
const MAX_REMEMBERED_NAMESPACES: usize = 1_000;

/// A Cloud Map namespace a Service Connect reference resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConnectNamespace {
    /// The namespace's own `Id`.
    pub id: String,
    /// Its `Name`, which is what a default `dnsName` is qualified with.
    pub name: String,
    /// Its `Arn`, which is what a cluster stores as its Service Connect default.
    pub arn: String,
}

/// What resolving a cluster's `serviceConnectDefaults.namespace` answered.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ServiceConnectDefault {
    /// The namespace the reference names — one Cloud Map already held, or the one this call
    /// created for a name nothing held.
    Namespace(ServiceConnectNamespace),
    /// Cloud Map holds no namespace the reference names, and the reference is an ARN: it
    /// names one particular namespace rather than asking for a namespace of that name, so
    /// there is nothing to create for it.
    Missing,
    /// Cloud Map holds its quota of namespaces, so the name could not be created.
    Full,
    /// The Cloud Map store is unreachable (the engine is not the shared in-memory one).
    Unavailable,
}

/// Why a cluster cannot take the `serviceConnectDefaults.namespace` a request named, each
/// variant carrying the sentence the refusal reports — rendered into the calling operation's
/// own modelled error by [`crate::refuse_service_connect_default`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceConnectDefaultRefusal {
    /// The value is outside the FORM a namespace reference takes, so it names no namespace in
    /// any account ([`namespace_pattern_message`]).
    Form(String),
    /// Nothing in this account holds the namespace the reference names — the condition both
    /// cluster writes model `NamespaceNotFoundException` for, "The specified namespace wasn't
    /// found" ([`namespace_not_found_message`]).
    Missing(String),
    /// Cloud Map holds this emulator's quota of namespaces, so the name could not be created.
    Full(String),
    /// The Cloud Map store is unreachable, so the reference could not be resolved at all.
    Unavailable(String),
}

/// What a cluster-mutating request's `serviceConnectDefaults` leaves the cluster defaulting
/// to: the namespace `requested` names, `None` for a request that carries no default or clears
/// it, and the refusal a reference no namespace can be made of earns.
///
/// The ONE resolution of a cluster's Service Connect default, so `CreateCluster` and
/// `UpdateCluster` resolve it identically:
///
/// * `ClusterServiceConnectDefaultsRequest$namespace` documents two forms, "The namespace name
///   or full Amazon Resource Name (ARN) of the Cloud Map namespace", so a value that is
///   neither is refused for its FORM before anything is resolved
///   ([`is_namespace_reference`]);
/// * "If you update the cluster with an empty string `\"\"` for the namespace name, the
///   cluster configuration for Service Connect is removed", so an empty namespace resolves
///   nothing and clears the default;
/// * otherwise the reference is resolved against Cloud Map, CREATING the HTTP namespace a name
///   nothing holds asks for ([`provision_service_connect_namespace`]).
///
/// Called with NO guard of this service's store held (this module's header).
pub fn service_connect_default_namespace<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    requested: Option<&str>,
) -> Result<Option<ServiceConnectNamespace>, ServiceConnectDefaultRefusal> {
    let Some(reference) = requested.filter(|reference| !reference.is_empty()) else {
        return Ok(None);
    };
    if !is_namespace_reference(reference) {
        return Err(ServiceConnectDefaultRefusal::Form(
            namespace_pattern_message(reference),
        ));
    }
    match provision_service_connect_namespace(engine, region, reference) {
        ServiceConnectDefault::Namespace(namespace) => Ok(Some(namespace)),
        ServiceConnectDefault::Missing => Err(ServiceConnectDefaultRefusal::Missing(
            namespace_not_found_message(reference),
        )),
        ServiceConnectDefault::Full => Err(ServiceConnectDefaultRefusal::Full(format!(
            "the Cloud Map namespace {reference} could not be created: this emulator holds its \
             quota of namespaces"
        ))),
        ServiceConnectDefault::Unavailable => Err(ServiceConnectDefaultRefusal::Unavailable(
            "the Cloud Map store is unavailable".to_string(),
        )),
    }
}

/// Refuse a cluster-mutating request whose `serviceConnectDefaults.namespace` cannot be taken,
/// as the modelled error that condition earns ([`crate::state::ServiceConnectDefaultRefusal`]):
/// the `NamespaceNotFoundException` both cluster writes model for a reference no namespace of
/// this account answers to, the `InvalidParameterException` that names the value and the
/// pattern for one outside the member's own form, the `ClientException` for a namespace this
/// emulator has no room to create, and the `ServerException` for a store it could not reach.
///
/// `$error` is the operation's own modelled-error enum, so both cluster writes answer this one
/// condition alike while keeping their own error type — spelled as a macro for the same reason
/// [`crate::refuse_cluster_scope`] is.
#[macro_export]
macro_rules! refuse_service_connect_default {
    ($error:ident, $refusal:expr) => {
        match $refusal {
            $crate::state::ServiceConnectDefaultRefusal::Form(message) => {
                $error::InvalidParameterException($crate::ops::types::InvalidParameterException {
                    message: Some(message),
                })
            }
            $crate::state::ServiceConnectDefaultRefusal::Missing(message) => {
                $error::NamespaceNotFoundException($crate::ops::types::NamespaceNotFoundException {
                    message: Some(message),
                })
            }
            $crate::state::ServiceConnectDefaultRefusal::Full(message) => {
                $error::ClientException($crate::ops::types::ClientException {
                    message: Some(message),
                })
            }
            $crate::state::ServiceConnectDefaultRefusal::Unavailable(message) => {
                $error::ServerException($crate::ops::types::ServerException {
                    message: Some(message),
                })
            }
        }
    };
}

/// The namespace the Service Connect reference `reference` names, CREATING the HTTP namespace
/// a name nothing holds asks for.
///
/// `region` is the Region the call was signed for, which the ARN of a namespace created here
/// carries.
///
/// Called with NO guard of this service's store held (this module's header): it takes the
/// Cloud Map store's lock, applies every transition that store's clock already owes — so a
/// namespace whose delete has settled is gone before the reference is resolved against it —
/// and hands back an owned answer.
fn provision_service_connect_namespace<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    reference: &str,
) -> ServiceConnectDefault {
    let Some(state) =
        ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::service_state(
            engine,
        )
    else {
        return ServiceConnectDefault::Unavailable;
    };
    let now = SystemTime::now();
    let mut store = state.lock();
    store.advance(now);
    if let Some(found) = resolved_namespace(&store, reference) {
        return ServiceConnectDefault::Namespace(found);
    }
    // An ARN names ONE namespace: the one it carries the id of. Nothing of this account holds
    // it, so there is no namespace to default to and none to create under that identifier.
    if is_namespace_arn(reference) {
        return ServiceConnectDefault::Missing;
    }
    if store.namespaces.len()
        >= ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::MAX_NAMESPACES
    {
        return ServiceConnectDefault::Full;
    }
    let id = store.next_id(
        NAMESPACE_ID_PREFIX,
        ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::RESOURCE_ID_DIGITS,
    );
    // The namespace carries the id of the operation its create filed, exactly as one created
    // over Cloud Map's own API does: a later create of the same name is answered against that
    // operation rather than against nothing.
    let operation_id = store.record_operation(
        CREATE_NAMESPACE_OPERATION,
        now,
        [(NAMESPACE_OPERATION_TARGET.to_string(), id.clone())],
    );
    let arn = ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::service_arn(
        region,
        &format!("namespace/{id}"),
    );
    let record =
        ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::NamespaceRecord {
            id: id.clone(),
            arn: arn.clone(),
            name: reference.to_string(),
            namespace_type: CLOUD_MAP_NAMESPACE_TYPE_HTTP.to_string(),
            // Nothing describes a namespace Amazon ECS created for a cluster: the caller
            // named it and nothing else.
            description: None,
            create_date: now,
            // This create is Amazon ECS's own rather than a client call being made
            // idempotent, so it carries no `CreatorRequestId`.
            creator_request_id: None,
            // An HTTP namespace is discovered under its own name and holds no hosted zone.
            http_name: Some(reference.to_string()),
            hosted_zone_id: None,
            soa_ttl: None,
            create_operation_id: Some(operation_id),
            tags: Vec::new(),
        };
    store
        .namespace_ids_by_name
        .insert(reference.to_string(), id.clone());
    store.namespaces.insert(id.clone(), record);
    ServiceConnectDefault::Namespace(ServiceConnectNamespace {
        id,
        name: reference.to_string(),
        arn,
    })
}

/// The stored Cloud Map namespace `reference` names, or `None` when that store holds none.
///
/// The ONE reading of "which namespace does this reference name", shared by the caller that
/// holds the Cloud Map store's guard and by [`cloud_map_namespace_ids`], which takes it for its
/// own batch: every `namespace` member documents two forms — "The namespace name or full Amazon
/// Resource Name (ARN) of the Cloud Map namespace" — and the id an ARN ends with is a third
/// spelling of the same thing ([`namespace_key`]), so a name is matched against the namespace's
/// own `Name` and against the `HttpName` its instances are discovered under, and an ARN or a
/// bare id against the id the record is held by.
pub(crate) fn resolved_namespace(
    store: &::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::ComAmazonawsServicediscoveryRoute53autonamingV20170314State,
    reference: &str,
) -> Option<ServiceConnectNamespace> {
    let key = namespace_key(reference);
    let held = store.namespaces.get(key).or_else(|| {
        store
            .namespaces
            .values()
            .find(|held| held.name == key || held.http_name.as_deref() == Some(key))
    })?;
    Some(ServiceConnectNamespace {
        id: held.id.clone(),
        name: held.name.clone(),
        arn: held.arn.clone(),
    })
}

/// The `serviceConnectConfiguration` a service STORES, given the Service Connect default of
/// the cluster it runs in.
///
/// `CreateCluster$serviceConnectDefaults` is "a default Service Connect namespace. After you
/// set a default Service Connect namespace, any new services with Service Connect turned on
/// that are created in the cluster are added as client services in the namespace ... You can
/// set the namespace of each service individually in the ServiceConnectConfiguration to
/// override this default parameter" — so a configuration that turns Service Connect on and
/// names no namespace of its own JOINS the cluster's default, and the configuration the
/// service stores names the namespace it joined. That is what every reader of the service is
/// given, its deployment's `serviceConnectConfiguration` included, so a client is told which
/// namespace the service is in rather than having to resolve the cluster's default itself.
///
/// `cluster_default` is the cluster's stored default — the namespace's ARN
/// ([`service_connect_default_namespace`]) — and `None` for a cluster that holds none, which
/// leaves the configuration naming no namespace exactly as it was sent. A configuration with
/// Service Connect turned OFF joins no namespace, so nothing is filled in for it either.
pub fn stored_service_connect_configuration(
    requested: Option<&ServiceConnectConfiguration>,
    cluster_default: Option<&str>,
) -> Option<ServiceConnectConfiguration> {
    let mut configuration = requested.cloned()?;
    let names_one = configuration
        .namespace
        .as_deref()
        .is_some_and(|namespace| !namespace.is_empty());
    if configuration.enabled && !names_one {
        configuration.namespace = cluster_default.map(str::to_string);
    }
    Some(configuration)
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Remember that the Cloud Map namespace `id` is named `name`.
    ///
    /// A cluster stores its Service Connect default as the namespace's ARN, while a service's
    /// own configuration may name the same namespace by NAME — and the name is also what a
    /// default `dnsName` is qualified with ("the default value of `discoveryName.namespace` is
    /// used"). This store cannot read Cloud Map's records while its own guard is held (this
    /// module's header), so what it learned when it resolved the namespace is kept here, which
    /// is what lets [`Self::namespace_identity_key`] see the two spellings as one namespace.
    pub fn remember_namespace_name(&mut self, id: String, name: String) {
        if self.service_connect_namespace_names.get(&id) == Some(&name) {
            return;
        }
        if self.service_connect_namespace_names.len() >= MAX_REMEMBERED_NAMESPACES
            && !self.service_connect_namespace_names.contains_key(&id)
        {
            return;
        }
        self.service_connect_namespace_names.insert(id, name);
    }

    /// The identity a namespace reference is COMPARED by: the id of the namespace it resolves
    /// to where this store has learned it ([`Self::remember_namespace_name`]), and otherwise
    /// the reference's own key ([`namespace_key`]).
    ///
    /// Naming one namespace by its name, by its ARN or by the id that ARN ends with is naming
    /// the same namespace, so two services of one namespace that spelled it differently are in
    /// ONE namespace however each of them wrote it.
    pub fn namespace_identity_key(&self, reference: &str) -> String {
        let key = namespace_key(reference);
        self.service_connect_namespace_names
            .iter()
            .find(|(_, name)| name.as_str() == key)
            .map_or_else(|| key.to_string(), |(id, _)| id.clone())
    }

    /// The NAME of the namespace a reference names, where it is known: the reference itself
    /// when it is a name, and the learned name of the namespace an ARN names.
    ///
    /// `None` for an ARN of a namespace this store has learned nothing about — the short form
    /// is then what a published name resolves by ([`super::service_connect`]).
    pub fn namespace_display_name(&self, reference: &str) -> Option<String> {
        if !is_namespace_arn(reference) {
            return Some(reference.to_string());
        }
        self.service_connect_namespace_names
            .get(namespace_key(reference))
            .cloned()
    }
}
