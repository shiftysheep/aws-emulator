// SPDX-License-Identifier: CC0-1.0

//! WHICH namespaces an access policy associated over a `namespace` scope reaches, read
//! where the decision is made: the cluster's own Kubernetes API server.
//!
//! RULE under test: **an `AccessScope$namespaces` entry that ends in `*` names every
//! namespace whose name STARTS with the text before it, and an entry carrying no `*`
//! names exactly that namespace — so a principal granted a namespaced policy over
//! `<prefix>*` is admitted in every namespace matching the prefix and refused in the
//! ones that do not match. The wildcard is a prefix and nothing more: a `*` anywhere
//! but at the end is an ordinary character of a namespace name, which no namespace
//! carries.**
//!
//! Prefix wildcards are the standard way to scope one association across a family of
//! namespaces, and the decision is a Kubernetes AUTHORIZATION decision rather than an
//! API error: a grant the control plane reports but the API server does not honour is a
//! silent authorization failure, so every row is asserted against the API server's own
//! answer (200 where the scope reaches, 403 Forbidden where it does not).
//!
//! The rows differ along what the rule generalises over: whether the entry carries a
//! wildcard at all, how long the prefix before it is (one that selects a single
//! namespace, one that selects a family, and the bare `*` that selects every one), where
//! the `*` sits (at the end, and in the middle, where it is literal), and whether the
//! prefix matches anything at all. The namespaces probed are the four Kubernetes creates
//! with every cluster
//! (`service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::INITIAL_NAMESPACES`),
//! so each row is read against the same four names.
//!
//! The identity each row dials as holds NOTHING but the association under test: the
//! cluster is created without the creator's bootstrap admin permissions, so a namespace
//! the scope does not reach is refused rather than admitted by some other grant.
//!
//! The harnesses are the crate's own: the wire client in `tests/all/wire.rs`, and the
//! kubeconfig-built Kubernetes client in `tests/all/kubernetes_api.rs`.

use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::INITIAL_NAMESPACES;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    access_policy_arn, ACCESS_SCOPE_TYPE_NAMESPACE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active, Kubeconfig};
use crate::wire::{call, emulator, encode_label, Answer};

/// The access policy AWS publishes as granting read-only access, which is the one these
/// rows associate: what it admits in a namespace it reaches is a read of that
/// namespace's objects.
const VIEW_POLICY: &str = "AmazonEKSViewPolicy";

/// One row: the namespaces the association is scoped to, and the namespaces that scope
/// then reaches.
struct Scope {
    case: &'static str,
    cluster: &'static str,
    /// The `AccessScope$namespaces` entries the association carries.
    scoped_to: &'static [&'static str],
    /// The namespaces of [`INITIAL_NAMESPACES`] the grant must reach; every other one
    /// of them must be refused.
    reaches: &'static [&'static str],
}

/// The rows. Every `reaches` list is a subset of the namespaces Kubernetes creates with
/// a cluster, so a row states which of those four the scope admits.
const SCOPES: &[Scope] = &[
    Scope {
        case: "a name with no wildcard at all",
        cluster: "scope-exact",
        scoped_to: &["kube-system"],
        reaches: &["kube-system"],
    },
    Scope {
        case: "a trailing wildcard whose prefix selects one namespace",
        cluster: "scope-one-prefix",
        scoped_to: &["kube-sys*"],
        reaches: &["kube-system"],
    },
    Scope {
        case: "a trailing wildcard whose prefix selects a family",
        cluster: "scope-family",
        scoped_to: &["kube-*"],
        reaches: &["kube-system", "kube-public", "kube-node-lease"],
    },
    Scope {
        case: "the bare wildcard, which every name starts with",
        cluster: "scope-every",
        scoped_to: &["*"],
        reaches: &INITIAL_NAMESPACES,
    },
    Scope {
        case: "a trailing wildcard on a whole name, which matches that name",
        cluster: "scope-whole-name",
        scoped_to: &["default*"],
        reaches: &["default"],
    },
    Scope {
        case: "a wildcard in the middle, which is an ordinary character",
        cluster: "scope-literal-star",
        scoped_to: &["kube-*em"],
        reaches: &[],
    },
    Scope {
        case: "a prefix no namespace starts with",
        cluster: "scope-no-match",
        scoped_to: &["nothing-here*"],
        reaches: &[],
    },
    Scope {
        case: "two entries, each reaching its own namespace",
        cluster: "scope-two-entries",
        scoped_to: &["kube-pub*", "default"],
        reaches: &["kube-public", "default"],
    },
];

/// `CreateCluster` for a cluster whose access entries the access-entry authorizer
/// serves and whose CREATOR gets no bootstrap admin permissions, so the dialling
/// identity holds only what a row associates.
async fn create_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    let body = serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
        "accessConfig": {
            "authenticationMode": "API",
            "bootstrapClusterCreatorAdminPermissions": false,
        },
    });
    call(router, REGION, "POST", "/clusters", &body.to_string()).await
}

/// `CreateAccessEntry` for the IAM principal the dialling credential speaks for, then
/// `AssociateAccessPolicy` of the read-only policy over `namespaces`.
async fn grant_scoped_view(
    router: &MultiServiceRouter,
    cluster: &str,
    principal_arn: &str,
    namespaces: &[&str],
) {
    let entry = call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        &serde_json::json!({ "principalArn": principal_arn }).to_string(),
    )
    .await;
    assert_eq!(
        entry.status, 200,
        "setup {cluster}: expected 200 from CreateAccessEntry, got {entry:?}"
    );
    let body = serde_json::json!({
        "policyArn": access_policy_arn(VIEW_POLICY),
        "accessScope": {
            "type": ACCESS_SCOPE_TYPE_NAMESPACE,
            "namespaces": namespaces,
        },
    });
    let associated = call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/access-entries/{}/access-policies",
            encode_label(cluster),
            encode_label(principal_arn)
        ),
        &body.to_string(),
    )
    .await;
    assert_eq!(
        associated.status, 200,
        "setup {cluster}: expected 200 from AssociateAccessPolicy, got {associated:?}"
    );
    // The control plane reports the scope it stored, which is what the rows below hold
    // the API server's decision to.
    assert_eq!(
        associated.body["associatedAccessPolicy"]["accessScope"]["namespaces"],
        serde_json::json!(namespaces),
        "setup {cluster}: the association must report the namespaces it was scoped to, got \
         {associated:?}"
    );
}

/// RULE: the namespaces a scope reaches are the ones its entries match, a trailing `*`
/// matching every name with that prefix — read through the API server's own decision.
#[tokio::test]
async fn a_scoped_grant_reaches_the_namespaces_its_entries_match() {
    let router = emulator();
    let principal_arn = ::service_common::caller_principal::ambient_user_arn();

    // Every cluster is created BEFORE any of them is waited for, so the clock-owed
    // provisioning spans overlap instead of running one after another.
    for scope in SCOPES {
        let created = create_cluster(&router, scope.cluster).await;
        assert_eq!(
            created.status, 200,
            "setup {}: expected 200 from CreateCluster, got {created:?}",
            scope.cluster
        );
    }

    let mut configs: Vec<Kubeconfig> = Vec::with_capacity(SCOPES.len());
    for scope in SCOPES {
        let described = poll_until_active(&router, REGION, scope.cluster).await;
        configs.push(kubeconfig_of(scope.cluster, &described));
        grant_scoped_view(&router, scope.cluster, &principal_arn, scope.scoped_to).await;
    }

    for (scope, config) in SCOPES.iter().zip(&configs) {
        for namespace in INITIAL_NAMESPACES {
            let reaches = scope.reaches.contains(&namespace);
            let case = format!("{} reading {namespace}", scope.case);
            let answer = dial(
                config,
                &case,
                "GET",
                &format!("/api/v1/namespaces/{namespace}/configmaps"),
                None,
            )
            .await;
            let expected = if reaches { 200 } else { 403 };
            assert_eq!(
                answer.status, expected,
                "case {case:?}: scope {:?} expected HTTP {expected}, got {answer:?}",
                scope.scoped_to
            );
            if reaches {
                assert_eq!(
                    answer.body["kind"],
                    serde_json::json!("ConfigMapList"),
                    "case {case:?}: an admitted read answers the collection, got {answer:?}"
                );
            } else {
                assert_eq!(
                    answer.body["reason"],
                    serde_json::json!("Forbidden"),
                    "case {case:?}: a refused read is Forbidden, got {answer:?}"
                );
            }
        }
    }
}

/// RULE (the boundary of the same scope): a `namespace`-scoped grant reaches nothing
/// that addresses NO namespace, whatever its entries match — a wildcard widens the
/// grant across namespaces, never out of them.
#[tokio::test]
async fn a_scoped_grant_reaches_nothing_outside_a_namespace() {
    let router = emulator();
    let principal_arn = ::service_common::caller_principal::ambient_user_arn();
    let cluster = "scope-cluster-wide-read";

    let created = create_cluster(&router, cluster).await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateCluster, got {created:?}"
    );
    let described = poll_until_active(&router, REGION, cluster).await;
    let config = kubeconfig_of(cluster, &described);
    // The widest entry a scope can carry: every namespace.
    grant_scoped_view(&router, cluster, &principal_arn, &["*"]).await;

    // The cluster-scoped reads the same policy grants where it is associated to the
    // whole cluster, which a namespace-scoped association does not reach.
    for path in ["/api/v1/nodes", "/api/v1/persistentvolumes"] {
        let case = format!("a namespace-scoped grant reading {path}");
        let answer = dial(&config, &case, "GET", path, None).await;
        assert_eq!(
            answer.status, 403,
            "case {case:?}: expected HTTP 403, got {answer:?}"
        );
    }
}
