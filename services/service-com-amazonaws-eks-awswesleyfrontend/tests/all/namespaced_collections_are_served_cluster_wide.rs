// SPDX-License-Identifier: CC0-1.0

//! WHERE a namespaced collection of the cluster's own API server is served.
//!
//! RULE: **every collection this API server serves under a namespace is served OUTSIDE
//! one as well — at `/api/v1/{resource}` for the core group and
//! `/apis/{group}/{version}/{resource}` for any other — and that answer is the same
//! `<Kind>List`, carrying the objects of EVERY namespace the cluster holds, narrowed by
//! the same label and field selectors a namespaced list takes. A resource no namespace
//! serves a collection of stays the not-found it was.**
//!
//! That is the reading a client makes when it has no namespace to name: `kubectl get pods
//! --all-namespaces`, a controller's initial list, and a client asking which pods a NODE
//! runs — which is a question about the cluster rather than about one namespace, so a
//! server that answers it only per namespace cannot be asked it at all.
//!
//! The rows differ along what the rule generalises over: the API GROUP the collection
//! belongs to (the core group and the workloads group), the RESOURCE (pods, config maps,
//! services, deployments), and whether the client narrows the answer with a selector over
//! the objects' own fields.
//!
//! The estate is the shared one `kubernetes_cluster_resources.rs` stands up — a published
//! cluster with a node group whose instances have joined as nodes — so the pods the rows
//! create are placed on a node and the field selector over `spec.nodeName` has something
//! to select. Every settled state is reached by LOOKING AGAIN; nothing here sleeps a span
//! out or asserts on elapsed time.

use serde_json::{json, Value};

use crate::kubernetes_api::{dial, dial_until, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// The namespace every cluster holds, and the one the rows create beside it: a collection
/// served across namespaces has to carry both.
const FIRST_NAMESPACE: &str = "default";
const SECOND_NAMESPACE: &str = "collections";

/// The node group whose instance the rows' pods are placed on.
const NODEGROUP: &str = "collection-workers";

/// One row: the collection under test, where its group serves it, and the `kind` the list
/// it answers with carries.
struct Row {
    case: &'static str,
    /// The path of the collection INSIDE a namespace, with `{namespace}` to fill in.
    namespaced: &'static str,
    /// The path of the same collection outside any namespace.
    cluster_wide: &'static str,
    kind: &'static str,
    /// The manifest one object of the collection is created from, by name.
    manifest: fn(&str) -> Value,
}

/// The pod manifest a row creates: one container whose program ends at once, so nothing
/// is waited on beyond the placement the field selector reads.
fn pod(name: &str) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": name, "labels": { "suite": "collections" } },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": "app",
                "image": "public.ecr.aws/docker/library/busybox:1.36",
                "command": ["sh", "-c", "echo listed"],
            }],
        },
    })
}

fn config_map(name: &str) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": { "name": name, "labels": { "suite": "collections" } },
        "data": { "key": "value" },
    })
}

fn service(name: &str) -> Value {
    json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": name, "labels": { "suite": "collections" } },
        "spec": { "selector": { "suite": "collections" }, "ports": [{ "port": 80 }] },
    })
}

fn deployment(name: &str) -> Value {
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": name, "labels": { "suite": "collections" } },
        "spec": {
            "replicas": 1,
            "selector": { "matchLabels": { "app": name } },
            "template": {
                "metadata": { "labels": { "app": name } },
                "spec": {
                    "containers": [{
                        "name": "app",
                        "image": "public.ecr.aws/docker/library/busybox:1.36",
                        "command": ["sh", "-c", "echo listed"],
                    }],
                },
            },
        },
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "the core group's pods",
        namespaced: "/api/v1/namespaces/{namespace}/pods",
        cluster_wide: "/api/v1/pods",
        kind: "PodList",
        manifest: pod,
    },
    Row {
        case: "the core group's config maps",
        namespaced: "/api/v1/namespaces/{namespace}/configmaps",
        cluster_wide: "/api/v1/configmaps",
        kind: "ConfigMapList",
        manifest: config_map,
    },
    Row {
        case: "the core group's services",
        namespaced: "/api/v1/namespaces/{namespace}/services",
        cluster_wide: "/api/v1/services",
        kind: "ServiceList",
        manifest: service,
    },
    Row {
        case: "another group's deployments",
        namespaced: "/apis/apps/v1/namespaces/{namespace}/deployments",
        cluster_wide: "/apis/apps/v1/deployments",
        kind: "DeploymentList",
        manifest: deployment,
    },
];

/// The `<namespace>/<name>` pairs a list answer carries, which is how an object of one
/// namespace is told from one of another.
fn listed(answer: &Value) -> Vec<String> {
    answer["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|item| {
            format!(
                "{}/{}",
                item["metadata"]["namespace"].as_str().unwrap_or_default(),
                item["metadata"]["name"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

/// Create `manifest` in `namespace` over the collection's own namespaced path.
async fn create(config: &Kubeconfig, case: &str, path: &str, namespace: &str, manifest: &Value) {
    let created = dial(
        config,
        case,
        "POST",
        &path.replace("{namespace}", namespace),
        Some(manifest),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the object must be created in {namespace:?}, got {created:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — a namespaced collection is served across every namespace as
// well as inside each one, with the same kind and the same selectors.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_namespaced_collection_is_served_across_every_namespace_too() {
    let cluster = "cluster-wide-collections";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, NODEGROUP).await;
    register_nodes(
        &engine,
        cluster,
        NODEGROUP,
        &[instance(
            "i-0c1c1c1c1c1c1c1c1",
            "us-west-2a",
            "t3.medium",
            "10.0.1.21",
        )],
    );
    let made = dial(
        &config,
        "setup",
        "POST",
        "/api/v1/namespaces",
        Some(&json!({
            "apiVersion": "v1",
            "kind": "Namespace",
            "metadata": { "name": SECOND_NAMESPACE },
        })),
    )
    .await;
    assert_eq!(
        made.status, 201,
        "setup: the second namespace must be created, got {made:?}"
    );

    for row in ROWS {
        let Row {
            case,
            namespaced,
            cluster_wide,
            kind,
            manifest,
        } = row;
        let (case, namespaced, cluster_wide, kind) = (*case, *namespaced, *cluster_wide, *kind);

        let first = format!("{}-one", kind.to_ascii_lowercase());
        let second = format!("{}-two", kind.to_ascii_lowercase());
        create(&config, case, namespaced, FIRST_NAMESPACE, &manifest(&first)).await;
        create(
            &config,
            case,
            namespaced,
            SECOND_NAMESPACE,
            &manifest(&second),
        )
        .await;

        // The collection OUTSIDE a namespace is the same list, carrying the objects of
        // both namespaces.
        let across = dial(&config, case, "GET", cluster_wide, None).await;
        assert_eq!(
            (across.status, across.body["kind"].as_str()),
            (200, Some(kind)),
            "case {case:?}: the collection outside a namespace answers the same kind, got \
             {across:?}"
        );
        let held = listed(&across.body);
        for expected in [
            format!("{FIRST_NAMESPACE}/{first}"),
            format!("{SECOND_NAMESPACE}/{second}"),
        ] {
            assert!(
                held.contains(&expected),
                "case {case:?}: expected {expected:?} among the objects of every namespace, \
                 got {held:?}"
            );
        }

        // And the collection INSIDE one namespace still carries only that namespace's own.
        let inside = dial(
            &config,
            case,
            "GET",
            &namespaced.replace("{namespace}", SECOND_NAMESPACE),
            None,
        )
        .await;
        let only = listed(&inside.body);
        assert!(
            only.contains(&format!("{SECOND_NAMESPACE}/{second}"))
                && !only.contains(&format!("{FIRST_NAMESPACE}/{first}")),
            "case {case:?}: the collection inside a namespace carries that namespace's own \
             objects, got {only:?}"
        );

        // The selectors a namespaced list takes narrow the wider answer the same way.
        let selected = dial(
            &config,
            case,
            "GET",
            &format!("{cluster_wide}?labelSelector=suite%3Dcollections"),
            None,
        )
        .await;
        let labelled = listed(&selected.body);
        assert!(
            labelled.contains(&format!("{SECOND_NAMESPACE}/{second}")),
            "case {case:?}: a label selector narrows the wider answer rather than emptying \
             it, got {selected:?}"
        );
        let unmatched = dial(
            &config,
            case,
            "GET",
            &format!("{cluster_wide}?labelSelector=suite%3Dnothing"),
            None,
        )
        .await;
        assert_eq!(
            listed(&unmatched.body),
            Vec::<String>::new(),
            "case {case:?}: a selector nothing satisfies carries no object, got {unmatched:?}"
        );
    }

    // The question a client asks about a NODE rather than about a namespace: which pods of
    // the cluster that node runs, selected over the pods' own `spec.nodeName`. The pods
    // created above are placed by the scheduler, so the answer is reached by looking
    // again.
    let nodes = dial(&config, "the node's pods", "GET", "/api/v1/nodes", None).await;
    let node = nodes.body["items"][0]["metadata"]["name"]
        .as_str()
        .unwrap_or_else(|| panic!("the node group's instance must have joined, got {nodes:?}"))
        .to_string();
    let on_the_node = dial_until(
        &config,
        "the node's pods",
        "the pods of the cluster placed on the node",
        &format!(
            "/api/v1/pods?fieldSelector=spec.nodeName%3D{}",
            node.replace('.', "%2E")
        ),
        |read| read.status == 200 && !listed(&read.body).is_empty(),
    )
    .await;
    let placed = listed(&on_the_node.body);
    assert!(
        placed
            .iter()
            .all(|name| name.starts_with(&format!("{FIRST_NAMESPACE}/"))
                || name.starts_with(&format!("{SECOND_NAMESPACE}/"))
                || name.starts_with("kube-system/")),
        "the pods selected by node are the cluster's own, got {placed:?}"
    );

    // A CLUSTER-SCOPED collection is not served under a namespace: the wider path is its
    // only one, so nothing here turns a path this server does not serve into an answer.
    let under = dial(
        &config,
        "a cluster-scoped collection under a namespace",
        "GET",
        &format!("/api/v1/namespaces/{SECOND_NAMESPACE}/nodes"),
        None,
    )
    .await;
    assert!(
        under.status >= 400 && under.body["items"].is_null(),
        "a cluster-scoped collection is not served under a namespace, got {under:?}"
    );
}
