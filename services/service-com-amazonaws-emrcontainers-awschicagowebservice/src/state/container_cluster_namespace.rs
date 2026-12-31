// SPDX-License-Identifier: CC0-1.0

//! Whether the KUBERNETES NAMESPACE a virtual cluster would be registered on exists on
//! the container cluster, and the wording of the two refusals about that pair.
//!
//! "A single virtual cluster maps to a single Kubernetes namespace" and a virtual
//! cluster "is a Kubernetes namespace that Amazon EMR is registered with", so a
//! registration names a pair: the container cluster
//! (`ContainerProvider$id`) and one namespace of it (`EksInfo$namespace`). Two facts
//! about that pair decide whether the registration is admitted, and each has ONE
//! wording:
//!
//! 1. the namespace has to EXIST on that container cluster — a namespace is the
//!    cluster's own object, not a resource of this service, so a name no namespace of
//!    the cluster carries registers nothing at all ([`resolve_provider_namespace`]);
//! 2. the pair carries at most ONE live virtual cluster, so a second registration of a
//!    namespace already mapped is refused
//!    ([`namespace_already_registered_message`]).
//!
//! The namespaces are held by the service that OWNS the container cluster — Amazon EKS,
//! `ContainerProviderType`'s one value — in its own store in the shared engine, which is
//! also what its cluster's Kubernetes API server answers a namespace read out of. So
//! they are READ there ([`::service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_jobs::cluster_holds_namespace`])
//! rather than kept a second time here, and a namespace a client creates through that
//! cluster's API is a namespace this admission then finds.
//!
//! Every refusal built on this is grounded in what that store HELD. An answer that
//! could not be obtained at all — no Amazon EKS mounted in this process, no cluster of
//! that name served there — is evidence of nothing, so it refuses nothing:
//! `services/common/src/network.rs` is the contract this follows, in its "gates on
//! existence only" reading, and [`super::container_cluster_admission`] is the same
//! reading of the cluster's own existence.

/// What the owner of container clusters holds about one `EksInfo$namespace` of one
/// `ContainerProvider$id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceResolution {
    /// The container cluster holds a namespace of that name.
    Held,
    /// The container cluster is served here and holds no namespace of that name: the
    /// ONE answer a registration is refused on.
    NotHeld,
    /// Nothing was learned — there was no Amazon EKS to ask, or it serves no cluster
    /// of that name. A refusal here would be assumed rather than grounded, so the
    /// registration proceeds exactly as it did before anything asked.
    Unresolved,
}

/// Whether the container cluster `container_cluster_id` of `region` holds the
/// Kubernetes namespace `namespace`, as the service that owns that cluster holds it.
///
/// ONE read, about ONE namespace of ONE cluster.
pub fn resolve_provider_namespace<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    container_cluster_id: &str,
    namespace: &str,
) -> NamespaceResolution {
    let held = ::service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_jobs::cluster_holds_namespace(
        engine,
        region,
        container_cluster_id,
        namespace,
    );
    match held {
        Some(true) => NamespaceResolution::Held,
        Some(false) => NamespaceResolution::NotHeld,
        None => {
            // At `warn`: a deployment that mounts this service without Amazon EKS is one
            // where this gate does not run, and this is why.
            ::tracing::warn!(
                %region,
                "the container cluster a registration named serves no namespaces here, so \
                 the namespace it claims could not be resolved"
            );
            NamespaceResolution::Unresolved
        }
    }
}

/// The `message` a registration refused for a namespace the container cluster does not
/// hold carries.
///
/// Everything but the namespace is FIXED text, including the trailing space, and the
/// one variable part is the `EksInfo$namespace` the request named, as the request
/// spelled it — held to what the member carrying the message can hold
/// ([`super::message_about`]), since a `KubernetesNamespace` may be longer than the
/// room the sentence leaves it.
pub fn namespace_not_found_message(namespace: &str) -> String {
    super::message_about(
        "Required resource ",
        namespace,
        " not found on the cluster. This could be due EMR on EKS not having access to this \
         specific namespace in the cluster. Make sure the namespace is set up properly: \
         https://docs.aws.amazon.com/emr/latest/EMR-on-EKS-DevelopmentGuide/setting-up-cluster-access.html. ",
    )
}

/// The `message` a registration refused because the pair already carries a live virtual
/// cluster carries.
///
/// The fixed text is worded around the PAIR the request named — the container cluster
/// and the namespace, in that order — and names nothing else: the virtual cluster that
/// holds the namespace is not disclosed, so the refusal tells a caller which
/// registration it attempted rather than what the account already has. Held to the
/// message bound around its two variable parts, like every other refusal of this
/// service ([`super::bounded_message`]).
pub fn namespace_already_registered_message(container_cluster_id: &str, namespace: &str) -> String {
    super::bounded_message(format!(
        "Unable to create VirtualCluster for clusterId={container_cluster_id} and \
         namespace={namespace}. A virtual cluster already exists for this cluster and \
         namespace."
    ))
}
