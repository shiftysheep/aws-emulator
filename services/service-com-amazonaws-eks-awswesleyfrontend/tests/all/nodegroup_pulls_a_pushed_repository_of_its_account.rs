// SPDX-License-Identifier: CC0-1.0

//! What a managed node group's node makes of a pod whose image lives in a repository of its
//! OWN account's private registry — one the client created and pushed the image into itself.
//!
//! The RULE under test: **a managed node group is created by one call, settles on the clock
//! into `ACTIVE` with its instances joined to the cluster as `Ready` nodes, and the kubelet
//! of such a node fetches a pod's image AS the group's node role ("the IAM role associated
//! with your node group", `Nodegroup$nodeRole`) — so a reference into this account's own
//! private registry is served only where the identity-based policies in force on that role
//! grant the calls a pull makes, whatever PUT the image there. Served, the container carries
//! the manifest digest that registry resolved for the repository and tag asked for
//! (`ImageDetail$imageDigest`) and runs to the terminal phase its program's exit status
//! decides; withheld or unresolvable, the pull is refused with the registry's own sentence,
//! the container waits on `ImagePullBackOff` and no digest is reported for it.**
//!
//! The sibling suites of this family drive that rule on references under an Amazon ECR PULL
//! THROUGH CACHE rule's prefix, where the first pull IMPORTS the image
//! (`nodegroup_node_pulls_its_cached_image.rs`, `nodegroup_deploy_and_pull_reaches_a_verdict.rs`).
//! This one drives it on the other half of the same registry: a repository the client created
//! with `CreateRepository` and pushed an image into with `PutImage`, no cache rule in play —
//! the plain same-account pull an image-deploying client makes — so the grant on the node
//! role, and not the import, is what the rows turn on.
//!
//! The rows differ along what the rule generalises over: the FORM of the repository path (one
//! segment and a three-level path), the TAG asked for (a moving tag, a version tag, and one
//! the repository does not hold), the program the container declares (including one exiting
//! non-zero, so the phase reported is the program's own status rather than a constant), and
//! the GRANT in force on the node group's node role (the AWS-managed read-only Amazon ECR
//! policy AWS documents for a node role, against the node policy alone, which carries no
//! Amazon ECR grant).
//!
//! Three stores have to agree, all three on the ONE shared engine the harness of
//! `nodegroup_node_pulls_its_cached_image.rs` mounts: this service serves the cluster's
//! Kubernetes API and runs the pod's container, Amazon ECR holds the repositories and decides
//! the pull, and IAM holds the documents in force on the node role. The instances a node
//! group's Auto Scaling group launched are written the way the Amazon EC2 services report
//! them, the one part of this estate no store of this emulator owns. Every wait is for a
//! CONDITION, re-read until it holds or a generous deadline passes; nothing here measures
//! elapsed time or sleeps a span out.

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_image_pull::{
    PULL_REASON_FAILED, PULL_REASON_PULLED, WAITING_REASON_IMAGE_PULL_BACK_OFF,
};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::{
    POD_PHASE_FAILED, POD_PHASE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_deploy_and_pull_reaches_a_verdict::imported_digest;
use crate::nodegroup_node_pulls_its_cached_image::{
    cluster_with_a_ready_node, described_repositories, described_tags, ecr, emulator, node_role,
    pod_events, proxy_registry_host, CONTAINER, ECR_READ_POLICY, WORKER_NODE_POLICY,
};

/// A Docker image manifest V2 schema 2 referencing no blob: what the rows turn on is WHO may
/// pull the image and WHICH tag the registry holds, not which layers an image is built from.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[{"size":1}]}"#
);

/// The repositories the client pushes into its own registry, as `(repository, tag)`: one
/// segment under a moving tag, and a three-level path under a version tag.
const PUSHED: &[(&str, &str)] = &[("pushed-app", "latest"), ("team/services/api", "2.1.0")];

/// What the registry must have answered a row's pull, and what the pod then came to.
enum Outcome {
    /// The pull was served, so the container ran: the status its program exited with and the
    /// terminal phase that status decides.
    Ran { exit_code: i64, phase: &'static str },
    /// The pull was refused, so the container waits on it. The sentence the kubelet recorded
    /// must name `names` — the call that was withheld, for a refusal the policies decided.
    Waited { names: Option<&'static str> },
}

/// One row: the pod, the repository of the account's own registry its image addresses, the
/// tag it asks for, the program its container declares, and what must have become of it.
struct Row {
    case: &'static str,
    pod: &'static str,
    /// Whether the pod is created on the cluster whose node role carries the Amazon ECR read
    /// grant, as against the one whose node role carries none.
    granted: bool,
    repository: &'static str,
    tag: &'static str,
    command: &'static [&'static str],
    outcome: Outcome,
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "one segment at a moving tag, pulled by a granted node role",
        pod: "pushed-app-pod",
        granted: true,
        repository: "pushed-app",
        tag: "latest",
        command: &["sh", "-c", "echo pulled-ok"],
        outcome: Outcome::Ran {
            exit_code: 0,
            phase: POD_PHASE_SUCCEEDED,
        },
    },
    Row {
        case: "a three-level path at a version tag, whose program exits non-zero",
        pod: "pushed-api-pod",
        granted: true,
        repository: "team/services/api",
        tag: "2.1.0",
        command: &["sh", "-c", "exit 3"],
        outcome: Outcome::Ran {
            exit_code: 3,
            phase: POD_PHASE_FAILED,
        },
    },
    Row {
        case: "a tag of a pushed repository the registry does not hold",
        pod: "pushed-missing-tag-pod",
        granted: true,
        repository: "pushed-app",
        tag: "9",
        command: &["sh", "-c", "echo pulled-ok"],
        outcome: Outcome::Waited { names: None },
    },
    Row {
        case: "the same pushed reference, pulled by a node role carrying no Amazon ECR grant",
        pod: "pushed-withheld-pod",
        granted: false,
        repository: "pushed-app",
        tag: "latest",
        command: &["sh", "-c", "echo pulled-ok"],
        // The first call a pull makes is the registry-level authorization token, so a role
        // granted nothing of this registry is refused at that call.
        outcome: Outcome::Waited {
            names: Some("ecr:GetAuthorizationToken"),
        },
    },
];

/// Create `repository` in the account's registry and push `MANIFEST` into it under `tag`,
/// through Amazon ECR's own operations — so the image the rows pull is the image that service
/// holds.
async fn push_image(router: &MultiServiceRouter, repository: &str, tag: &str) {
    let (status, body) = ecr(
        router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the repository {repository:?} must be created, got {status} {body}"
    );
    let (status, body) = ecr(
        router,
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": MANIFEST,
            "imageTag": tag,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: {repository:?} must hold an image at {tag:?}, got {status} {body}"
    );
}

/// The manifest one row's pod is created from: one container running that row's image under
/// the program it declares, and a restart policy under which a container that terminates is
/// not started again — the policy a pod reporting the phase its containers reached is
/// admitted under.
fn pod_manifest(row: &Row, image: &str) -> Value {
    json!({
        "metadata": { "name": row.pod },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": image,
                "command": row.command,
            }],
        },
    })
}

#[tokio::test]
async fn a_node_groups_node_pulls_a_pushed_repository_of_its_account_as_the_groups_node_role() {
    let (router, engine) = emulator();

    // THE REGISTRY'S OWN RECORDS: the repositories the client pushed, and no cache rule at
    // all, so nothing here is served by importing an upstream image.
    for (repository, tag) in PUSHED {
        push_image(&router, repository, tag).await;
    }
    let pushed: Vec<String> = PUSHED
        .iter()
        .map(|(repository, _tag)| (*repository).to_string())
        .collect();
    let mut held = described_repositories(&router).await;
    held.sort();
    let mut expected = pushed.clone();
    expected.sort();
    assert_eq!(
        held, expected,
        "setup: the registry must hold exactly the pushed repositories, got {held:?}"
    );
    // The address Amazon ECR ITSELF hands a client to pull with, which is the authority a
    // pod's reference carries.
    let registry = proxy_registry_host(&router).await;

    // Two estates, each deployed by one CreateNodegroup that settles on the clock: one node
    // group whose role carries the read grant a node that pulls needs, and one whose role
    // carries the node policy alone. A pod runs on the nodes of the group it was created
    // beside, so the grant under test is the one in force on it.
    let granted_role = node_role(
        &router,
        "eksPushedPullingNodeRole",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    let withheld_role = node_role(
        &router,
        "eksPushedUngrantedNodeRole",
        &[WORKER_NODE_POLICY],
    )
    .await;
    let (granted, granted_node) = cluster_with_a_ready_node(
        &router,
        &engine,
        "pushed-granted-cluster",
        &granted_role,
        "i-0ddd4444ddd4444dd",
        "10.0.4.44",
    )
    .await;
    let (withheld, withheld_node) = cluster_with_a_ready_node(
        &router,
        &engine,
        "pushed-withheld-cluster",
        &withheld_role,
        "i-0eee5555eee5555ee",
        "10.0.5.55",
    )
    .await;

    // Every pod is created before any is waited on, so the spans the clusters owe them run
    // alongside one another rather than one after the other.
    for row in ROWS {
        let config = if row.granted { &granted } else { &withheld };
        let image = format!("{registry}/{}:{}", row.repository, row.tag);
        let created = dial(
            config,
            row.case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&pod_manifest(row, &image)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the pod must be created, got {created:?}",
            row.case
        );
    }

    for row in ROWS {
        let case = row.case;
        let config: &Kubeconfig = if row.granted { &granted } else { &withheld };
        let node = if row.granted {
            &granted_node
        } else {
            &withheld_node
        };
        let image = format!("{registry}/{}:{}", row.repository, row.tag);
        match row.outcome {
            Outcome::Ran { exit_code, phase } => {
                let concluded = pod_until(
                    config,
                    case,
                    row.pod,
                    "the pod to reach the phase its container decides",
                    |read| {
                        read.body["status"]["phase"] == json!(POD_PHASE_SUCCEEDED)
                            || read.body["status"]["phase"] == json!(POD_PHASE_FAILED)
                    },
                )
                .await;
                assert_eq!(
                    concluded.body["spec"]["nodeName"],
                    json!(node),
                    "case {case:?}: the pod runs on a node of its own node group, got {}",
                    concluded.body
                );
                assert_eq!(
                    concluded.body["status"]["phase"],
                    json!(phase),
                    "case {case:?}: expected the phase the container's status decides, got {}",
                    concluded.body
                );
                let status = concluded.body["status"]["containerStatuses"][0].clone();
                assert_eq!(
                    status["state"]["terminated"]["exitCode"],
                    json!(exit_code),
                    "case {case:?}: expected the status the program exited with, got {status}"
                );
                // THE PULL WAS SERVED: the container carries the manifest digest Amazon ECR
                // itself resolved for the repository and tag the pod asked for, read back
                // through that service rather than matched as a shape.
                let digest = imported_digest(&router, case, row.repository, row.tag).await;
                assert_eq!(
                    status["imageID"],
                    json!(format!("{registry}/{}@{digest}", row.repository)),
                    "case {case:?}: expected the digest the registry resolved for {image:?}, got \
                     {status}"
                );
                let recorded = pod_events(config, case, row.pod).await;
                assert!(
                    recorded.iter().any(|event| {
                        event["reason"] == json!(PULL_REASON_PULLED)
                            && event["message"]
                                .as_str()
                                .is_some_and(|message| message.contains(&image))
                    }),
                    "case {case:?}: the kubelet records the pull it served, got {recorded:?}"
                );
            }
            Outcome::Waited { names } => {
                let waiting = pod_until(
                    config,
                    case,
                    row.pod,
                    "the container to wait on the pull that was refused",
                    |read| {
                        read.body["status"]["containerStatuses"][0]["state"]["waiting"]["reason"]
                            == json!(WAITING_REASON_IMAGE_PULL_BACK_OFF)
                    },
                )
                .await;
                let status = waiting.body["status"]["containerStatuses"][0].clone();
                assert_eq!(
                    status["imageID"],
                    json!(""),
                    "case {case:?}: no digest was resolved for it, got {status}"
                );
                let recorded = pod_events(config, case, row.pod).await;
                let failed: Vec<String> = recorded
                    .iter()
                    .filter(|event| event["reason"] == json!(PULL_REASON_FAILED))
                    .filter_map(|event| event["message"].as_str().map(str::to_string))
                    .collect();
                let begins = format!("Failed to pull image \"{image}\"");
                assert!(
                    failed.iter().any(|message| message.starts_with(&begins)),
                    "case {case:?}: the kubelet records the pull that was refused, got \
                     {recorded:?}"
                );
                if let Some(names) = names {
                    assert!(
                        failed.iter().any(|message| message.contains(names)),
                        "case {case:?}: the refusal names the call that was withheld, got \
                         {failed:?}"
                    );
                }
                // AND THE REGISTRY IS AS IT WAS: no cache rule covers these repositories, so
                // a refused pull imports nothing — neither a repository nor the tag the pull
                // asked for.
                let mut after = described_repositories(&router).await;
                after.sort();
                assert_eq!(
                    after, expected,
                    "case {case:?}: a refused pull leaves the registry as it was, got {after:?}"
                );
                let tags = described_tags(&router, row.repository).await;
                let pushed_tags: Vec<String> = PUSHED
                    .iter()
                    .filter(|(repository, _tag)| *repository == row.repository)
                    .map(|(_repository, tag)| (*tag).to_string())
                    .collect();
                assert_eq!(
                    tags, pushed_tags,
                    "case {case:?}: the repository holds exactly what was pushed into it, got \
                     {tags:?}"
                );
            }
        }
    }
}
