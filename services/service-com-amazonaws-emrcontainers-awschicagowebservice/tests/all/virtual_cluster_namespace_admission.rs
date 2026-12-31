// SPDX-License-Identifier: CC0-1.0

//! The KUBERNETES NAMESPACE a `CreateVirtualCluster` registers ON: resolved against the
//! cluster that holds it before anything is registered, and held to one virtual cluster.
//!
//! Every call goes through the production path: this service is mounted in the real
//! `MultiServiceRouter` by the harness [`crate::virtual_cluster_job_run_loop::Emr`], with
//! Amazon EKS and Amazon EC2 mounted BESIDE it on the one shared engine
//! ([`Emr::with_container_clusters`]) exactly as the assembled emulator mounts them, and
//! driven with restJson1 HTTP requests. Every container cluster a row names was created
//! through Amazon EKS's OWN API, so the namespaces a case is judged against are the ones
//! that service really holds for that cluster.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A virtual cluster "is a Kubernetes namespace that Amazon EMR is registered with",
//!    so the namespace `containerProvider.info.eksInfo.namespace` names has to EXIST on
//!    that container cluster: a registration naming one the cluster does not hold
//!    registers nothing and is refused with the modelled `ValidationException` (HTTP
//!    400), worded around the namespace the request named. A namespace the cluster does
//!    hold is registered and reads back `RUNNING` on it — including a namespace that was
//!    created on the cluster after an identical request had been refused for it.
//! 2. "A single virtual cluster maps to a single Kubernetes namespace", so the
//!    `(containerProvider.id, namespace)` pair carries at most one live virtual cluster:
//!    a second registration of a pair already mapped is refused with the same error
//!    class, worded around the PAIR the request named and naming no virtual cluster of
//!    the account.

use std::time::SystemTime;

use serde_json::json;

use crate::managed_endpoint_connection::create_container_cluster;
use crate::virtual_cluster_job_run_loop::{field, text, Answer, Emr, REGION};

/// `POST /virtualclusters` registering `name` on `namespace` of `container_cluster`.
async fn register(
    emr: &Emr,
    name: &str,
    token: &str,
    container_cluster: &str,
    namespace: &str,
) -> Answer {
    emr.send(
        "POST",
        "/virtualclusters",
        Some(json!({
            "name": name,
            "clientToken": token,
            "containerProvider": {
                "id": container_cluster,
                "type": "EKS",
                "info": {"eksInfo": {"namespace": namespace}},
            },
        })),
    )
    .await
}

/// The names `ListVirtualClusters` reports for the clusters registered against
/// `container_cluster`.
async fn registered_against(emr: &Emr, container_cluster: &str, case: &str) -> Vec<String> {
    let answer = emr
        .send(
            "GET",
            &format!("/virtualclusters?containerProviderId={container_cluster}"),
            None,
        )
        .await;
    let body = answer.ok(case).clone();
    field(&body, "/virtualClusters", case)
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: virtualClusters is not a list: {body}"))
        .iter()
        .map(|cluster| text(cluster, "/name", case))
        .collect()
}

/// Create the namespace `namespace` on the container cluster `container_cluster`,
/// through the writer the service that OWNS that cluster serves its own
/// `POST /api/v1/namespaces` out of.
///
/// This is the only thing a case stages outside an AWS API: a Kubernetes namespace is
/// not an AWS resource and no AWS operation creates one, so it is created where it
/// lives.
fn create_namespace(emr: &Emr, container_cluster: &str, namespace: &str) {
    let store = emr.container_cluster_store();
    let mut guard = store.lock();
    let plane = guard
        .kubernetes_api
        .get_mut(&(REGION.to_string(), container_cluster.to_string()))
        .expect("setup: Amazon EKS serves the container cluster created above");
    plane
        .objects
        .create_namespace(
            &json!({"metadata": {"name": namespace}}),
            SystemTime::now(),
        )
        .expect("setup: the cluster must create the namespace");
}

/// The namespaces the container cluster `container_cluster` holds, as the service that
/// owns it holds them.
fn cluster_namespaces(emr: &Emr, container_cluster: &str) -> Vec<String> {
    let store = emr.container_cluster_store();
    let guard = store.lock();
    guard
        .kubernetes_api
        .get(&(REGION.to_string(), container_cluster.to_string()))
        .expect("setup: Amazon EKS serves the container cluster created above")
        .objects
        .namespaces
        .keys()
        .cloned()
        .collect()
}

/// AWS's sentence for a namespace the container cluster does not hold: fixed text around
/// the namespace the request named, trailing space and all.
fn absent_namespace_sentence(namespace: &str) -> String {
    format!(
        "Required resource {namespace} not found on the cluster. This could be due EMR on EKS \
         not having access to this specific namespace in the cluster. Make sure the namespace \
         is set up properly: \
         https://docs.aws.amazon.com/emr/latest/EMR-on-EKS-DevelopmentGuide/setting-up-cluster-access.html. "
    )
}

/// AWS's sentence for a `(container cluster, namespace)` pair that already carries a live
/// virtual cluster.
fn pair_taken_sentence(container_cluster: &str, namespace: &str) -> String {
    format!(
        "Unable to create VirtualCluster for clusterId={container_cluster} and \
         namespace={namespace}. A virtual cluster already exists for this cluster and namespace."
    )
}

/// RULE 1: a namespace the container cluster does not hold registers nothing; one it
/// holds is registered and reads back on it.
#[tokio::test]
async fn a_registration_resolves_its_namespace_against_the_container_cluster() {
    let emr = Emr::with_container_clusters();
    let container_cluster = "eks-namespaces";
    create_container_cluster(&emr, container_cluster, 2).await;
    // The namespaces Kubernetes creates WITH a cluster, read off the cluster rather than
    // written here: every one of them is a namespace a registration must be admitted on,
    // and the suite asserts the rule on each — not only on the `default` the issue cited.
    let held = cluster_namespaces(&emr, container_cluster);
    assert!(
        held.len() >= 2,
        "setup: a container cluster holds the namespaces Kubernetes creates with it, got \
         {held:?}"
    );

    // Every namespace here satisfies `KubernetesNamespace` (len 1..63, pattern
    // ^[a-z0-9]([-a-z0-9]*[a-z0-9])?$: smithy_query, shape `EksInfo`), so each one reaches
    // the handler and is judged by the rule rather than by the constraint walk. The rows
    // differ along how an absent name differs from a held one — nothing like it, a prefix,
    // a suffix, a near miss — and in their length.
    let absent: [(&str, &str); 5] = [
        ("a namespace nothing ever created", "emr-absent"),
        ("a prefix of a namespace the cluster holds", "kube"),
        ("a namespace the cluster holds with a suffix", "default-two"),
        ("a near miss of a namespace the cluster holds", "defaul"),
        ("the shortest namespace the model allows", "a"),
    ];
    for (index, (case, namespace)) in absent.into_iter().enumerate() {
        assert!(
            !held.iter().any(|name| name == namespace),
            "case {case:?}: the row is about a namespace the cluster does NOT hold, got {held:?}"
        );
        let refused = register(
            &emr,
            &format!("absent-{index}"),
            &format!("tok-absent-{index}"),
            container_cluster,
            namespace,
        )
        .await;
        refused.refused(case, 400, "ValidationException");
        assert_eq!(
            text(&refused.body, "/message", case),
            absent_namespace_sentence(namespace),
            "case {case:?}: expected AWS's absent-namespace sentence, got {}",
            refused.body
        );
        let registered = registered_against(&emr, container_cluster, case).await;
        assert!(
            !registered.iter().any(|name| name == &format!("absent-{index}")),
            "case {case:?}: a refused registration registers nothing, got {registered:?}"
        );
    }

    // EVERY namespace the cluster DOES hold is registrable, one virtual cluster each.
    for (index, namespace) in held.iter().enumerate() {
        let case = format!("the namespace {namespace:?} the cluster holds");
        let name = format!("held-{index}");
        let created = register(
            &emr,
            &name,
            &format!("tok-held-{index}"),
            container_cluster,
            namespace,
        )
        .await;
        let id = text(created.ok(&case), "/id", &case);
        let described = emr.describe_cluster(&id).await;
        let body = described.ok(&case).clone();
        assert_eq!(
            (
                field(&body, "/virtualCluster/state", &case).clone(),
                field(
                    &body,
                    "/virtualCluster/containerProvider/info/eksInfo/namespace",
                    &case,
                )
                .clone(),
            ),
            (json!("RUNNING"), json!(namespace)),
            "case {case:?}: the registered cluster reads back RUNNING on its namespace, got {body}"
        );
    }

    // THE POSITIVE CONTROL: a namespace created on the cluster AFTER an identical request
    // was refused for it is a namespace that same request is then admitted on.
    let namespace = "emr-created-later";
    let body = json!({
        "name": "created-later",
        "clientToken": "tok-created-later",
        "containerProvider": {
            "id": container_cluster,
            "type": "EKS",
            "info": {"eksInfo": {"namespace": namespace}},
        },
    });
    let refused = emr
        .send("POST", "/virtualclusters", Some(body.clone()))
        .await;
    refused.refused("a namespace not created yet", 400, "ValidationException");
    create_namespace(&emr, container_cluster, namespace);
    let admitted = emr.send("POST", "/virtualclusters", Some(body)).await;
    let id = text(
        admitted.ok("the identical request once the namespace exists"),
        "/id",
        "the identical request once the namespace exists",
    );
    let described = emr.describe_cluster(&id).await;
    let read = described
        .ok("the identical request once the namespace exists")
        .clone();
    assert_eq!(
        (
            field(&read, "/virtualCluster/state", "created later").clone(),
            field(
                &read,
                "/virtualCluster/containerProvider/info/eksInfo/namespace",
                "created later",
            )
            .clone(),
        ),
        (json!("RUNNING"), json!(namespace)),
        "the identical request must be admitted once the namespace exists, got {read}"
    );
}

/// RULE 2: the `(container cluster, namespace)` pair carries at most one live virtual
/// cluster, and the refusal is AWS's sentence about that pair.
#[tokio::test]
async fn a_second_registration_of_one_namespace_is_refused_about_the_pair() {
    let emr = Emr::with_container_clusters();
    create_container_cluster(&emr, "eks-pair-one", 2).await;
    create_container_cluster(&emr, "eks-pair-two", 2).await;
    for cluster in ["eks-pair-one", "eks-pair-two"] {
        create_namespace(&emr, cluster, "emr-shared");
    }

    // The rows differ along the pair's two components and along which namespace of the
    // cluster is taken, so the wording is asserted about more than one pair.
    let rows: [(&str, &str, &str); 3] = [
        ("the namespace every cluster is created with", "eks-pair-one", "default"),
        ("a namespace created on the cluster", "eks-pair-one", "emr-shared"),
        (
            "the same namespace on another container cluster",
            "eks-pair-two",
            "emr-shared",
        ),
    ];
    for (index, (case, container_cluster, namespace)) in rows.into_iter().enumerate() {
        let first = register(
            &emr,
            &format!("holder-{index}"),
            &format!("tok-holder-{index}"),
            container_cluster,
            namespace,
        )
        .await;
        let holder = text(first.ok(case), "/id", case);
        let second = register(
            &emr,
            &format!("second-{index}"),
            &format!("tok-second-{index}"),
            container_cluster,
            namespace,
        )
        .await;
        second.refused(case, 400, "ValidationException");
        let message = text(&second.body, "/message", case);
        assert_eq!(
            message,
            pair_taken_sentence(container_cluster, namespace),
            "case {case:?}: expected AWS's sentence about the pair, got {}",
            second.body
        );
        // The refusal does not DISCLOSE the virtual cluster already holding the pair.
        assert!(
            !message.contains(&holder),
            "case {case:?}: the refusal must not name the holding virtual cluster {holder:?}, \
             got {message:?}"
        );
        let registered = registered_against(&emr, container_cluster, case).await;
        assert!(
            !registered
                .iter()
                .any(|name| name == &format!("second-{index}")),
            "case {case:?}: a refused registration registers nothing, got {registered:?}"
        );
    }
}

/// The two refusals this suite asserts are the service's own ONE wording for each fact,
/// so a message a case reads back is the message the state module words — not a sentence
/// this suite and the handler happen to agree on.
#[test]
fn the_refusal_wordings_are_the_ones_the_service_words() {
    // (the case, the container cluster, the namespace)
    let rows: [(&str, &str, &str); 3] = [
        ("a short pair", "c", "a"),
        ("the pair of the issue's own shapes", "eks-cluster", "default"),
        (
            "a pair whose parts carry the characters the models allow",
            "EKS_cluster-1",
            "emr-name-9",
        ),
    ];
    for (case, container_cluster, namespace) in rows {
        assert_eq!(
            service_com_amazonaws_emrcontainers_awschicagowebservice::state::namespace_not_found_message(
                namespace
            ),
            absent_namespace_sentence(namespace),
            "case {case:?}: the absent-namespace wording is the service's own"
        );
        assert_eq!(
            service_com_amazonaws_emrcontainers_awschicagowebservice::state::namespace_already_registered_message(
                container_cluster,
                namespace
            ),
            pair_taken_sentence(container_cluster, namespace),
            "case {case:?}: the taken-pair wording is the service's own"
        );
    }
}
