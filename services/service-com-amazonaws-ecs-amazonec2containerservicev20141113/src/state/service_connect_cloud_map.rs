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
//! * a NAME nothing holds is one Amazon ECS asks Cloud Map to create, as the HTTP namespace
//!   Service Connect discovers through `DiscoverInstances` — an ASYNCHRONOUS create, so the
//!   call mints the identifier the cluster stores and the namespace follows on the clock
//!   ([`provision_service_connect_namespace`], [`super::service_connect_namespace_creates`]);
//! * an ARN nothing holds names a namespace that is not there to be defaulted to, and is
//!   refused ([`ServiceConnectDefaultRefusal`]).
//!
//! Either way the cluster STORES the namespace's ARN, so every reader of the cluster is given
//! the one identifier Cloud Map holds that namespace under — and a service of that cluster that
//! names no namespace of its own joins it, which is what its stored configuration then names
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

/// The prefix of a Cloud Map namespace id, as that service mints one.
const NAMESPACE_ID_PREFIX: &str = "ns";

/// The error code Cloud Map answers a namespace lookup that resolved nothing under —
/// `NamespaceNotFound`, "No namespace exists with the specified ID" — which that service
/// answers with no sentence of its own.
const CLOUD_MAP_NAMESPACE_NOT_FOUND_CODE: &str = "NamespaceNotFound";

/// The called service's name, as the SDK layer that relayed the lookup reports it — neither its
/// endpoint prefix nor the casing of its `sdkId`.
const CLOUD_MAP_RELAYED_SERVICE: &str = "ServiceDiscovery";

/// The HTTP status that lookup is refused with.
const CLOUD_MAP_RELAYED_STATUS: u16 = 400;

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
    /// Whether Cloud Map is still CREATING this namespace — the create Amazon ECS filed for a
    /// name nothing held, which has not settled yet
    /// ([`super::service_connect_namespace_creates`]). The cluster stores the ARN either way:
    /// the identifier is what the create was filed under, so every later reader resolves one
    /// namespace, and Cloud Map answers for it from the instant the create settles.
    pub pending_create: bool,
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
    /// found" ([`relayed_namespace_not_found_message`]).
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
            relayed_namespace_not_found_message(),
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

/// `NamespaceNotFoundException$message` for a cluster default whose reference Cloud Map holds no
/// namespace for: the refusal Amazon ECS was given, relayed.
///
/// Resolving a cluster's default is a CALL Amazon ECS makes to Cloud Map, so what it reports is
/// that call's own refusal rather than a sentence of its own: the answer carried no message, which
/// the SDK layer states as the code it answered under, followed by the envelope naming the call —
/// which service answered, with what status, under which request id and after how many attempts
/// ([`::service_common::relayed_refusal`], the workspace's one rendering of that envelope).
///
/// Nothing of the REQUEST is echoed: the reference named no namespace, and every part of the
/// message belongs to the relayed call. The request id belongs to that call, so a fresh one is
/// minted per refusal.
fn relayed_namespace_not_found_message() -> String {
    ::service_common::relayed_refusal::relayed_refusal_message(
        &format!("Service returned error code {CLOUD_MAP_NAMESPACE_NOT_FOUND_CODE}"),
        ::service_common::relayed_refusal::RelayedCall::once(
            CLOUD_MAP_RELAYED_SERVICE,
            CLOUD_MAP_RELAYED_STATUS,
        ),
    )
}

/// The namespace the Service Connect reference `reference` names, FILING the create of the HTTP
/// namespace a name nothing holds asks for.
///
/// `region` is the Region the call was signed for, which the ARN of a namespace created here
/// carries.
///
/// A name nothing holds is not created inside this call: Cloud Map creates a namespace
/// asynchronously, so what happens here is what the request to it does — the identifier the
/// namespace will be held under is minted and the create is filed on the clock
/// ([`super::service_connect_namespace_creates`]), which is why such a namespace is answered with
/// [`ServiceConnectNamespace::pending_create`] set. A name whose create is already in flight is
/// that same namespace, so one name is created once however many clusters default to it.
///
/// Called with NO guard of this service's store held (this module's header): it takes this
/// store's lock for the creates already in flight and RELEASES it, then takes the Cloud Map
/// store's lock, applies every transition that store's clock already owes — so a namespace whose
/// delete has settled is gone before the reference is resolved against it — and hands back an
/// owned answer.
fn provision_service_connect_namespace<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    reference: &str,
) -> ServiceConnectDefault {
    // What THIS store has already asked Cloud Map for, read under its lock alone and released
    // before Cloud Map's is taken.
    let filed = service_state(engine)
        .and_then(|state| state.lock().filed_service_connect_namespace(reference));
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
    // A create Amazon ECS has already filed for this reference is the namespace it names: the
    // namespace is on its way, under the identifier that create was filed with.
    if let Some(filed) = filed {
        return ServiceConnectDefault::Namespace(filed);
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
    // The identifier is Cloud Map's to mint, so it comes off that store's own counter: the ARN
    // the cluster stores names the namespace this create is filed for, and the record that create
    // settles into is held under it ([`super::settle_service_connect_namespaces`]).
    let id = store.next_id(
        NAMESPACE_ID_PREFIX,
        ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::RESOURCE_ID_DIGITS,
    );
    let arn = ::service_com_amazonaws_servicediscovery_route53autonaming_v20170314::state::service_arn(
        region,
        &format!("namespace/{id}"),
    );
    ServiceConnectDefault::Namespace(ServiceConnectNamespace {
        id,
        name: reference.to_string(),
        arn,
        pending_create: true,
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
        // The namespace is HELD by the store that owns it, so there is no create outstanding
        // for it.
        pending_create: false,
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
