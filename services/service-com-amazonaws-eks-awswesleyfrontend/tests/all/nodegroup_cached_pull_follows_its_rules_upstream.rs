// SPDX-License-Identifier: CC0-1.0

//! WHICH upstream a managed node group's pod is served its cached image from, and whether
//! that choice decides anything about the deploy-and-pull flow reaching a verdict.
//!
//! The RULE under test: **a managed node group settles into a data plane of its own
//! instances with nothing but the clock — `DescribeNodegroup` reports the terminal status
//! and the cluster's Kubernetes API serves one node per instance the group holds, each
//! carrying `{type: Ready, status: "True"}` — and the kubelet of such a node fetches a
//! pod's image before it starts the container, a reference under a pull through cache
//! rule's `ecrRepositoryPrefix` being served by caching the upstream image ("a way to cache
//! images from an upstream registry source in your Amazon ECR private registry",
//! `CreatePullThroughCacheRule`). WHICH upstream that is, is the rule's own two members and
//! nothing else: `upstreamRegistryUrl` names the registry the image comes from and
//! `upstreamRepositoryPrefix` the namespace under it the rule matches with ("when this
//! field isn't specified, Amazon ECR will use the `ROOT`"). So the first pull under a rule
//! materialises the mirrored repository under that rule's prefix, holding the tag that was
//! asked for, and the container reports the digest the registry resolved and runs its
//! program to a terminal phase — for EVERY upstream registry a rule may cache from,
//! not only the one a given stack happens to name.**
//!
//! The rows differ along what the rule generalises over: the UPSTREAM REGISTRY the rule
//! caches from — every one that serves an anonymous pull, so no row needs a credential of
//! its own — and whether the rule names an `upstreamRepositoryPrefix` at all. Both the
//! registry's URL and the set of registries that serve anonymously are read from Amazon
//! ECR's own published tables rather than written here, and the suite asserts it carries a
//! row for each of them, so a table that grows cannot leave this rule tested on a subset.
//! Everything else is held still: one cluster, one node group, one node role carrying the
//! two AWS-managed policies AWS documents for a node role, and one container program.
//!
//! What this adds to the suites beside it: `nodegroup_deploy_and_pull_reaches_a_verdict.rs`
//! drives the whole session for ONE upstream (the public gallery, which is what the stacks
//! this ground was reported from declare), and `node_role_decides_the_cached_image_pull.rs`
//! varies the GRANT in force on the node role; this suite varies the rule's upstream, which
//! is the member that says where a cached image comes from.
//!
//! Amazon ECR and IAM are mounted beside this service on the ONE shared engine through the
//! harness `nodegroup_node_pulls_its_cached_image.rs` already owns, because the registry
//! that answers the pull is that service's and the documents in force on the node role are
//! IAM's. The instance the node group's Auto Scaling group launched is written the way the
//! Amazon EC2 services report one, the one part of this estate no store of this emulator
//! owns. Every wait is for a CONDITION, re-read until it holds or a generous deadline
//! passes; nothing here measures elapsed time.

use serde_json::json;
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state::{
    ANONYMOUS_UPSTREAM_REGISTRIES, DOCUMENTED_UPSTREAM_REGISTRY_URLS,
};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::{
    POD_PHASE_FAILED, POD_PHASE_SUCCEEDED,
};

use crate::kubernetes_api::dial;
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_deploy_and_pull_reaches_a_verdict::imported_digest;
use crate::nodegroup_node_pulls_its_cached_image::{
    cluster_with_a_ready_node, described_repositories, described_tags, ecr, emulator, node_role,
    proxy_registry_host, CONTAINER, ECR_READ_POLICY, WORKER_NODE_POLICY,
};

/// The one-shot program every row's container declares: it writes a line and exits zero
/// under a restart policy that starts nothing again, so the pod reaches a terminal phase
/// once — and only once — its image has been fetched.
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The cluster, the node role and the instance this suite's one node group runs on: the
/// estate is held still so that nothing but the cache rule tells the rows apart.
const CLUSTER: &str = "cached-upstreams";
const NODE_ROLE: &str = "eksCachedUpstreamNodeRole";
const INSTANCE_ID: &str = "i-0e5e5e5e5e5e5e5e5";
const INSTANCE_ADDRESS: &str = "10.0.5.55";

/// One row: the rule it registers and the reference its pod pulls through it.
struct Row {
    case: &'static str,
    /// The upstream registry the rule caches from, as `UpstreamRegistry` spells it. Its URL
    /// is read from [`DOCUMENTED_UPSTREAM_REGISTRY_URLS`], Amazon ECR's own table of the
    /// hosts the `upstreamRegistryUrl` documentation gives per registry.
    upstream_registry: &'static str,
    /// The rule's `ecrRepositoryPrefix`, which is the namespace the mirrored repository is
    /// created under in this account's registry.
    prefix: &'static str,
    /// The rule's `upstreamRepositoryPrefix`, and `None` for a rule naming none — which
    /// caches from the upstream's own root.
    upstream_repository_prefix: Option<&'static str>,
    /// The repository path under the rule's prefix the pod's image names, and the release
    /// it asks for.
    path: &'static str,
    tag: &'static str,
    pod: &'static str,
}

/// The rows (see the module docs): one per upstream registry that serves an anonymous pull,
/// which [`covered_upstream_registries`] checks this list against.
const ROWS: &[Row] = &[
    Row {
        case: "the public gallery, cached from the upstream's own root",
        upstream_registry: "ecr-public",
        prefix: "gallery-mirror",
        upstream_repository_prefix: None,
        path: "amazonlinux/amazonlinux",
        tag: "latest",
        pod: "cached-gallery",
    },
    Row {
        case: "the Kubernetes registry, under a nested rule prefix",
        upstream_registry: "k8s",
        prefix: "k8s/mirror",
        upstream_repository_prefix: None,
        path: "pause",
        tag: "3.9",
        pod: "cached-k8s",
    },
    Row {
        case: "Quay, matched under an upstream repository prefix",
        upstream_registry: "quay",
        prefix: "quay-mirror",
        upstream_repository_prefix: Some("prometheus"),
        path: "node-exporter",
        tag: "v1.8.2",
        pod: "cached-quay",
    },
];

/// The URL of `registry` as Amazon ECR's own published table gives it
/// ([`DOCUMENTED_UPSTREAM_REGISTRY_URLS`]), so no host of an upstream registry is spelled
/// here.
fn upstream_url(registry: &str) -> &'static str {
    DOCUMENTED_UPSTREAM_REGISTRY_URLS
        .iter()
        .find(|(name, _)| *name == registry)
        .map(|(_, url)| *url)
        .unwrap_or_else(|| panic!("the registry's table must give a URL for {registry:?}"))
}

/// The upstream registries this suite must carry a row for: those that serve an ANONYMOUS
/// pull ([`ANONYMOUS_UPSTREAM_REGISTRIES`]) and whose URL that same service publishes
/// ([`DOCUMENTED_UPSTREAM_REGISTRY_URLS`]) — a rule caching from any other upstream is
/// reached with a credential, which is a question about the credential rather than about
/// the upstream.
fn covered_upstream_registries() -> Vec<&'static str> {
    ANONYMOUS_UPSTREAM_REGISTRIES
        .iter()
        .copied()
        .filter(|registry| {
            DOCUMENTED_UPSTREAM_REGISTRY_URLS
                .iter()
                .any(|(name, _)| name == registry)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — the rule's own upstream members decide WHERE a node group's
// pod is served its cached image from, and no upstream decides WHETHER the flow settles.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_upstream_a_cache_rule_names_serves_the_node_groups_pod() {
    // The rows must span the registries that serve anonymously, so this rule is never left
    // tested on only the upstream a given stack happens to name.
    for registry in covered_upstream_registries() {
        assert!(
            ROWS.iter()
                .any(|row| row.upstream_registry == registry),
            "the rows must carry an upstream that serves anonymously: {registry:?} has none"
        );
    }

    let (router, engine) = emulator();

    // THE ESTATE: the node role carrying the two AWS-managed policies AWS documents for one,
    // and one node group whose instance has joined the cluster as a Ready node.
    let role = node_role(&router, NODE_ROLE, &[WORKER_NODE_POLICY, ECR_READ_POLICY]).await;
    let (config, node_name) = cluster_with_a_ready_node(
        &router,
        &engine,
        CLUSTER,
        &role,
        INSTANCE_ID,
        INSTANCE_ADDRESS,
    )
    .await;

    // The address Amazon ECR itself hands a client to pull with, which is the authority a
    // pod's reference carries — read from that service rather than written here.
    let registry = proxy_registry_host(&router).await;
    let before = described_repositories(&router).await;
    assert!(
        before.is_empty(),
        "setup: the registry must hold no repository before any pull, got {before:?}"
    );

    for row in ROWS {
        let case = row.case;

        // THE RULE, registered through Amazon ECR's own operation, so what the pull is served
        // through is the rule that service holds.
        let mut request = json!({
            "ecrRepositoryPrefix": row.prefix,
            "upstreamRegistryUrl": upstream_url(row.upstream_registry),
        });
        if let Some(prefix) = row.upstream_repository_prefix {
            request["upstreamRepositoryPrefix"] = json!(prefix);
        }
        let (status, body) = ecr(&router, "CreatePullThroughCacheRule", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the cache rule must be created, got {status} {body}"
        );
        assert_eq!(
            body["upstreamRegistryUrl"],
            json!(upstream_url(row.upstream_registry)),
            "case {case:?}: the rule reports the upstream it caches from, got {body}"
        );

        let mirrored = format!("{}/{}", row.prefix, row.path);
        let held = described_repositories(&router).await;
        assert!(
            !held.contains(&mirrored),
            "case {case:?}: registering a rule caches nothing by itself, got {held:?}"
        );

        // THE WORKLOAD, scheduled on that node and pulled through the rule.
        let image = format!("{registry}/{mirrored}:{}", row.tag);
        let admitted = dial(
            &config,
            case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&json!({
                "metadata": { "name": row.pod },
                "spec": {
                    "restartPolicy": "Never",
                    "containers": [{
                        "name": CONTAINER,
                        "image": image,
                        "command": PROGRAM,
                    }],
                },
            })),
        )
        .await;
        assert_eq!(
            admitted.status, 201,
            "case {case:?}: expected 201 from the pod create, got {admitted:?}"
        );

        let concluded = pod_until(
            &config,
            case,
            row.pod,
            "the pod to reach a terminal phase",
            |read| {
                read.body["status"]["phase"] == json!(POD_PHASE_SUCCEEDED)
                    || read.body["status"]["phase"] == json!(POD_PHASE_FAILED)
            },
        )
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!(POD_PHASE_SUCCEEDED),
            "case {case:?}: the container's program exits zero, so the pod succeeds, got {}",
            concluded.body
        );
        assert_eq!(
            concluded.body["spec"]["nodeName"],
            json!(node_name),
            "case {case:?}: the pod ran on the node group's own node, got {}",
            concluded.body
        );

        // AND THE REGISTRY HOLDS WHAT THAT PULL IMPORTED: the mirrored repository under the
        // rule's prefix, carrying the release that was asked for — which is what shows the
        // pull reached an image rather than being reported as served.
        let after = described_repositories(&router).await;
        assert!(
            after.contains(&mirrored),
            "case {case:?}: the first pull must leave {mirrored:?} in the registry, got \
             {after:?}"
        );
        let tags = described_tags(&router, &mirrored).await;
        assert!(
            tags.contains(&row.tag.to_string()),
            "case {case:?}: the cached repository holds the release that was asked for, got \
             {tags:?}"
        );

        // And what the container reports having run is the manifest THAT registry resolved
        // for the tag the pod asked for, read from Amazon ECR itself rather than matched as
        // a shape: a pull nothing imported would report a digest the registry does not hold.
        let digest = imported_digest(&router, case, &mirrored, row.tag).await;
        let status = concluded.body["status"]["containerStatuses"][0].clone();
        assert_eq!(
            status["imageID"],
            json!(format!("{registry}/{mirrored}@{digest}")),
            "case {case:?}: the container reports the digest the registry resolved for \
             {image:?}, got {status}"
        );
    }

    // ONE mirrored repository per rule and nothing else: no row's pull reached into another
    // row's prefix, which is what shows each reference was resolved through the rule whose
    // prefix covers it.
    let mut held = described_repositories(&router).await;
    held.sort();
    let mut expected: Vec<String> = ROWS
        .iter()
        .map(|row| format!("{}/{}", row.prefix, row.path))
        .collect();
    expected.sort();
    assert_eq!(
        held, expected,
        "the registry holds exactly the repositories the rows' first pulls mirrored"
    );
}
