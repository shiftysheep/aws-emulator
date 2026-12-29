// SPDX-License-Identifier: CC0-1.0

//! What the ACCOUNT'S REGISTRY holds once a managed node group's node has run a pod whose
//! image came through an Amazon ECR pull through cache rule, read the way a client reads one
//! repository: by name.
//!
//! The RULE under test: **the repository a covered pull materialises ("a way to cache images
//! from an upstream registry source in your Amazon ECR private registry",
//! `CreatePullThroughCacheRule`) is a repository of this account's private registry in its
//! own right, so Amazon ECR's own keyed read answers for it — `DescribeRepositories`
//! narrowed by `repositoryNames` reports it under the name the rule's `ecrRepositoryPrefix`
//! put it at, carrying the registry it belongs to (`Repository$registryId`), its ARN
//! (`arn:<partition>:ecr:<region>:<registry id>:repository/<name>`) and the URI a client
//! pulls it by (`Repository$repositoryUri`, that registry's published authority followed by
//! the repository's name), which is the reference the container reports having run. A name
//! under the same rule's prefix that no pull ever addressed is NOT a repository: the keyed
//! read refuses it `RepositoryNotFoundException` and materialises nothing, because what
//! creates the mirror is the pull and not the asking.** The authority that URI carries is an
//! address this emulator answers that registry at — the `host:port` of the socket serving it,
//! since nothing on this machine resolves the registry DNS name AWS publishes — with the
//! registry it belongs to reported beside it, and the path after it is exactly
//! the repository's name, so a client composes a tag or a digest on what it was handed.
//!
//! Which is what tells a node group that really ran a workload from one only reported to
//! have: a client finishes such a deploy by asking the registry for the mirrored repository
//! BY NAME, and a mirror that existed only inside the compute service's own reading of the
//! pull, or one that any read of the registry brought into being, would answer that question
//! the same way whether or not a container ever started.
//!
//! The rows differ along what the rule generalises over: how the covered prefix is written
//! (plain, and nested over two segments), how many path segments the mirrored repository
//! carries under it, and which release the reference asks for.
//!
//! Amazon ECR and IAM are mounted beside this service on the ONE shared engine through the
//! harness `nodegroup_node_pulls_its_cached_image.rs` already owns, because the registry that
//! answers the pull is that service's and the documents in force on the node role are IAM's.
//! Every wait is for a CONDITION, re-read until it holds or a generous deadline passes;
//! nothing here measures elapsed time.

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state::registry_id;
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::{
    POD_PHASE_FAILED, POD_PHASE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::REGION;
use crate::kubernetes_api::dial;
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_node_pulls_its_cached_image::{
    cluster_with_a_ready_node, create_cache_rule, ecr, emulator, node_role, proxy_registry_host,
    CONTAINER, ECR_READ_POLICY, WORKER_NODE_POLICY,
};

/// The one-shot program every row's container declares: it writes a line and exits zero
/// under a restart policy that starts nothing again, so a pod whose image was served reaches
/// a terminal phase of its own accord.
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// One row: the pod that makes the pull, the rule's prefix it is served through, the
/// upstream path under that prefix and the release it asks for.
struct Row {
    case: &'static str,
    pod: &'static str,
    prefix: &'static str,
    path: &'static str,
    tag: &'static str,
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "a two-segment path under a plain prefix at the default release",
        pod: "mirror-amazonlinux",
        prefix: "mirror-plain",
        path: "amazonlinux/amazonlinux",
        tag: "latest",
    },
    Row {
        case: "one segment under a nested prefix at a version release",
        pod: "mirror-pause",
        prefix: "mirror/nested",
        path: "pause",
        tag: "3.9",
    },
];

/// A path under the FIRST row's rule that no pod of this suite ever pulls, so the registry
/// has no reason to hold it however often it is asked for.
const NEVER_PULLED: &str = "mirror-plain/docker/library/busybox";

/// The error a read of a repository the registry does not hold is refused with, as the model
/// names it (`DescribeRepositories` errors, smithy_query(query="operation",
/// operation="DescribeRepositories")).
const REPOSITORY_NOT_FOUND: &str = "RepositoryNotFoundException";

/// The repository of the account's registry a row's reference addresses: the upstream path
/// under the rule's prefix, which is the name the import creates.
fn mirrored(row: &Row) -> String {
    format!("{}/{}", row.prefix, row.path)
}

/// `DescribeRepositories` narrowed to the single repository `name`, as a client that knows
/// which repository it is waiting for asks for it.
async fn described_by_name(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    ecr(
        router,
        "DescribeRepositories",
        &json!({ "repositoryNames": [name] }),
    )
    .await
}

/// The authority and the path of a published `Repository$repositoryUri`, which AWS lays out
/// as `<registry>/<repositoryName>` — one separator, whatever the repository's name carries.
fn uri_parts<'a>(case: &str, uri: &'a str) -> (&'a str, &'a str) {
    uri.split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <registry>/<name>, got {uri:?}"))
}

/// The error code an `awsJson1_1` refusal carries, which that protocol reports in `__type`.
fn error_code(body: &Value) -> String {
    let declared = body["__type"].as_str().unwrap_or_default();
    declared
        .rsplit_once('#')
        .map_or(declared, |(_, code)| code)
        .to_string()
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — the mirror a pull materialised is a repository the registry
// answers for by name, and a covered name nothing pulled is not one.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_mirror_a_nodes_pull_materialised_is_a_repository_the_registry_answers_for() {
    let (router, engine) = emulator();

    // THE ESTATE: the node role AWS documents for a node group that pulls, one cache rule per
    // prefix the rows pull under, and a cluster whose managed node group has a Ready node —
    // the helper this suite shares asserts that settlement.
    let role = node_role(
        &router,
        "eksMirroredRepositoryNodeRole",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    for row in ROWS {
        create_cache_rule(&router, row.prefix).await;
    }
    let (config, node) = cluster_with_a_ready_node(
        &router,
        &engine,
        "mirrored-repository",
        &role,
        "i-0ab12cd34ef56ab78",
        "10.0.11.21",
    )
    .await;
    // The address Amazon ECR itself hands a client to pull with, which is the authority every
    // reference below carries.
    let registry = proxy_registry_host(&router).await;

    // NOTHING IS HELD BEFORE A PULL, however the registry is asked: the keyed read of a name
    // the rule covers reports it absent rather than bringing it into being.
    for row in ROWS {
        let name = mirrored(row);
        let (status, body) = described_by_name(&router, &name).await;
        assert_eq!(
            status, 400,
            "case {:?}: before any pull the registry holds no {name:?}, got {status} {body}",
            row.case
        );
        assert_eq!(
            error_code(&body),
            REPOSITORY_NOT_FOUND,
            "case {:?}: expected the refusal for a repository the registry does not hold, got \
             {body}",
            row.case
        );
    }

    for row in ROWS {
        let case = row.case;
        let name = mirrored(row);
        let image = format!("{registry}/{name}:{}", row.tag);

        let created = dial(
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
            created.status, 201,
            "case {case:?}: expected 201 from the pod create, got {created:?}"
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
            "case {case:?}: the served pull leaves the program's own exit status to decide the \
             phase, got {}",
            concluded.body
        );
        assert_eq!(
            concluded.body["spec"]["nodeName"],
            json!(node),
            "case {case:?}: expected the pod on the node group's own node, got {}",
            concluded.body
        );

        // WHAT THAT PULL LEFT IN THE REGISTRY, asked for by name: one repository, reported
        // with the identity of the registry it belongs to, the ARN that registry's
        // repositories carry, and the URI a client pulls it by.
        let (status, body) = described_by_name(&router, &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the pull must leave {name:?} in the registry, got {status} {body}"
        );
        let held = body["repositories"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: the keyed read answers the one repository asked for, got {body}"
        );
        let repository = held[0].clone();
        assert_eq!(
            repository["repositoryName"],
            json!(name),
            "case {case:?}: the mirror is held under the rule's prefix, got {repository}"
        );
        let registry_account = registry_id();
        assert_eq!(
            repository["registryId"],
            json!(registry_account),
            "case {case:?}: the mirror belongs to this account's registry, got {repository}"
        );
        // The partition is the one the Region is served in, and every Region these suites run
        // in is a commercial one, so the layout asserted here is `aws`.
        assert_eq!(
            repository["repositoryArn"],
            json!(format!(
                "arn:aws:ecr:{REGION}:{registry_account}:repository/{name}"
            )),
            "case {case:?}: expected the ARN a repository of this registry carries, got \
             {repository}"
        );
        let uri = repository["repositoryUri"].as_str().unwrap_or_default();
        let (authority, path) = uri_parts(case, uri);
        assert_eq!(
            path, name,
            "case {case:?}: the published URI's path is the repository's own name, got {uri:?}"
        );
        assert!(
            service_common::data_plane_addressing::names_the_loopback_interface(
                service_common::data_plane_addressing::host_only(authority)
            ) && service_common::data_plane_addressing::addressed_port(Some(authority)).is_some(),
            "case {case:?}: expected the URI to carry an address this emulator answers that \
             registry at, got {uri:?}"
        );
        assert!(
            repository["createdAt"].is_number(),
            "case {case:?}: a repository reports when it was created, got {repository}"
        );

        // And the reference the container reports having run is that very repository: the
        // digest the registry resolved, under the URI it publishes.
        let status = concluded.body["status"]["containerStatuses"][0].clone();
        let image_id = status["imageID"].as_str().unwrap_or_default();
        assert!(
            image_id.starts_with(&format!("{registry}/{name}@")),
            "case {case:?}: expected the container to report {name:?} at the digest it was \
             served, got {status}"
        );
    }

    // AND A COVERED NAME NOBODY PULLED IS STILL NOT A REPOSITORY: the read is refused in the
    // registry's own words, naming the repository it could not resolve and the registry it
    // looked in.
    let (status, body) = described_by_name(&router, NEVER_PULLED).await;
    assert_eq!(
        status, 400,
        "expected the keyed read of {NEVER_PULLED:?} to be refused, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        REPOSITORY_NOT_FOUND,
        "expected the refusal for a repository the registry does not hold, got {body}"
    );
    assert_eq!(
        body["message"],
        json!(format!(
            "The repository with name '{NEVER_PULLED}' does not exist in the registry with id \
             '{}'",
            registry_id()
        )),
        "expected the refusal to name the repository and the registry, got {body}"
    );
    // Asking for it changed nothing: it is still absent the next time it is asked for.
    let (again, body) = described_by_name(&router, NEVER_PULLED).await;
    assert_eq!(
        again, 400,
        "the refused read must materialise nothing, got {again} {body}"
    );
}
