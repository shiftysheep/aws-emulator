// SPDX-License-Identifier: CC0-1.0

//! The deploy-and-pull flow a client drives on a managed node group, reaching its verdict
//! inside ONE session.
//!
//! The RULE under test: **a managed node group is created by ONE call (`CreateNodegroup`,
//! `POST /clusters/{clusterName}/node-groups`, answered 200 with the group in the transient
//! status a client polls on) and everything after it is owed by the CLOCK: no further call
//! about the node group is made or needed for the instances its capacity holds to join the
//! cluster as nodes carrying `{type: Ready, status: "True"}`, for a pod scheduled onto them
//! to be served its image by the registry the reference addresses — a reference under an
//! Amazon ECR pull through cache rule's `ecrRepositoryPrefix` being served by caching the
//! upstream image into this account's registry, so the FIRST pull materialises the mirrored
//! repository — and for that pod to reach the terminal phase its container's program
//! decides. The client's last read of the node group then reports it `ACTIVE` with its
//! health issue list published (`Nodegroup$health`), so the whole flow reaches a verdict
//! within the session that started it.**
//!
//! That is the ORDER a stack- or command-line-driven deploy meets the flow in: it creates
//! the estate, reads the registry address off the authorization token Amazon ECR hands it
//! ("the registry URL... The URL contains the account ID", `AuthorizationData$proxyEndpoint`),
//! writes a kubeconfig for the cluster, and from then on waits on the cluster's own
//! Kubernetes API for a Ready node and for its pod's phase. A step of that chain that only
//! happened where somebody asked the control plane about the node group — or a pull that
//! never reached the mirrored repository — leaves such a client waiting with nothing
//! decided, which is the difference between a correctly permissioned node group and one
//! that cannot run a workload at all.
//!
//! The rows differ along what the rule generalises over: HOW MANY instances the group's
//! capacity holds, hence how many nodes the cluster serves and how many zones they sit in,
//! and the FORM of the cached reference the pod pulls (a two-level repository under a plain
//! prefix at the `latest` tag, and one segment under a nested prefix at a version tag).
//! Every row runs under the same node role carrying the two AWS-managed policies AWS
//! documents for one, so nothing but those two axes tells the rows apart.
//!
//! What this adds to the suites beside it: `nodegroup_settles_for_a_data_plane_client.rs`
//! drives the settlement with a reference no registry answers for, and
//! `nodegroup_node_pulls_its_cached_image.rs` drives the cached pull on an estate it stood
//! up by POLLING the node group; this suite is the two halves as one session, with the
//! node group not asked about once between its create and the verdict.
//!
//! Amazon ECR and IAM are mounted beside this service on the ONE shared engine through the
//! harness `nodegroup_node_pulls_its_cached_image.rs` already owns, because the registry
//! that answers the pull is that service's and the documents in force on the node role are
//! IAM's. The instances a node group's Auto Scaling group launched are written the way the
//! Amazon EC2 services report them, the one part of this estate no store of this emulator
//! owns. Every wait is for a CONDITION, re-read until it holds or a generous deadline
//! passes; nothing here measures elapsed time or sleeps a span out.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::{
    POD_PHASE_FAILED, POD_PHASE_SUCCEEDED,
};
use service_com_amazonaws_eks_awswesleyfrontend::state::{STATUS_ACTIVE, STATUS_CREATING};

use crate::certificate_authority::{create_cluster, REGION};
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_data_plane_settlement::{ready_condition, served_nodes};
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup};
use crate::nodegroup_node_pulls_its_cached_image::{
    create_cache_rule, described_repositories, ecr, emulator, node_role, proxy_registry_host,
    CONTAINER, ECR_READ_POLICY, WORKER_NODE_POLICY,
};

/// How long a polled condition is given before the case fails, and how often it is looked
/// at again. Generous: the spans waited out are the service's own node-group, pod-start,
/// image-pull and container-run spans, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The one-shot program every row's container declares: it writes a line and exits zero
/// under a restart policy that starts nothing again, so the pod reaches the terminal phase
/// a client waits for once — and only once — its image has been fetched.
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The instance type the rows' node groups are created with, and the type their instances
/// report: one type, because the instance SHAPE is not what these rows vary.
const INSTANCE_TYPE: &str = "t3.medium";

/// The AMI line the rows' node groups are created with, as `CreateNodegroup$amiType`
/// spells the current Amazon Linux one.
const AMI_TYPE: &str = "AL2023_x86_64_STANDARD";

/// One instance a node group's Auto Scaling group launched, as `(instance id, Availability
/// Zone, private address)`.
type Launched = (&'static str, &'static str, &'static str);

/// One row: the estate it deploys, the instances its node group's capacity holds, and the
/// cached reference its pod pulls.
struct Row {
    case: &'static str,
    cluster: &'static str,
    nodegroup: &'static str,
    pod: &'static str,
    /// The `ecrRepositoryPrefix` of the cache rule the reference is served through, the
    /// upstream repository under it, and the tag the pod asks for.
    prefix: &'static str,
    repository: &'static str,
    tag: &'static str,
    launched: &'static [Launched],
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "one instance, a two-level repository under a plain prefix at latest",
        cluster: "deploy-and-pull-one",
        nodegroup: "verdict-one",
        pod: "verdict-amazonlinux",
        prefix: "verdict-cache",
        repository: "amazonlinux/amazonlinux",
        tag: "latest",
        launched: &[("i-0a7a7a7a7a7a7a7a7", "us-west-2a", "10.0.7.71")],
    },
    Row {
        case: "two instances in two zones, one segment under a nested prefix at a version tag",
        cluster: "deploy-and-pull-two",
        nodegroup: "verdict-two",
        pod: "verdict-pause",
        prefix: "verdict/mirror",
        repository: "pause",
        tag: "3.9",
        launched: &[
            ("i-0b8b8b8b8b8b8b8b8", "us-west-2b", "10.0.8.82"),
            ("i-0c9c9c9c9c9c9c9c9", "us-west-2c", "10.0.9.93"),
        ],
    },
];

/// The cluster's nodes, re-read at the address it published for its Kubernetes API until it
/// serves exactly `wanted` of them; fails naming the case and the last answer when the
/// deadline passes first.
///
/// It waits on the node COUNT alone, so what each node then REPORTS — the `Ready` condition
/// the caller asserts — is checked rather than waited for. Nothing but that address is called
/// while it polls, which is the point of this suite: the move being waited for is one the
/// CONTROL PLANE owes the node group.
async fn nodes_until(config: &Kubeconfig, case: &str, wanted: usize) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (listed, items) = served_nodes(config, case).await;
        if items.len() == wanted {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} node(s) of the node group; the last answer was \
             {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The manifest digest Amazon ECR holds for `tag` of `repository`, read through that
/// service's own `DescribeImages` ("the image digest associated with the image manifest",
/// `ImageDetail$imageDigest`) — so what a container is asserted to have run is the
/// registry's resolution rather than a shape written here.
///
/// Reachable from the sibling suites of this test binary, so a suite that checks what a
/// cached pull imported reads the digest through this one call rather than a copy of it.
pub(crate) async fn imported_digest(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    repository: &str,
    tag: &str,
) -> String {
    let (status, body) = ecr(
        router,
        "DescribeImages",
        &json!({ "repositoryName": repository }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the images of {repository:?} must be served, got {status} {body}"
    );
    body["imageDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .find(|detail| {
            detail["imageTags"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|held| held == &json!(tag)))
        })
        .and_then(|detail| detail["imageDigest"].as_str().map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the registry must hold {repository:?} at {tag:?} after the pull, \
                 got {body}"
            )
        })
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — one create, then the clock: Ready nodes, a cached image
// served to the pod on them, a terminal phase, and only then a node group read that
// reports ACTIVE.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_deployed_node_group_settles_and_runs_its_cached_image_in_one_session() {
    let (router, engine) = emulator();

    // THE ESTATE'S IDENTITY AND REGISTRY, as the client deploys them: the node role every
    // row's group runs under, carrying the two AWS-managed policies AWS documents for one,
    // and a pull through cache rule per prefix the rows pull under.
    let role = node_role(
        &router,
        "eksDeployAndPullNodeRole",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    for row in ROWS {
        create_cache_rule(&router, row.prefix).await;
    }
    let before = described_repositories(&router).await;
    assert!(
        before.is_empty(),
        "setup: the registry must hold no repository before any pull, got {before:?}"
    );
    // The address Amazon ECR itself hands a client to pull with, which is the authority a
    // pod's reference carries — read from that service rather than written here.
    let registry = proxy_registry_host(&router).await;

    for row in ROWS {
        let case = row.case;
        let created = create_cluster(&router, REGION, row.cluster).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        let described = poll_until_active(&router, REGION, row.cluster).await;
        let config = kubeconfig_of(row.cluster, &described);

        // THE ONE CALL this client makes about the node group until the verdict below.
        let held = row.launched.len();
        let group = create_nodegroup_in(
            &router,
            REGION,
            row.cluster,
            &json!({
                "nodegroupName": row.nodegroup,
                "nodeRole": role,
                "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
                "scalingConfig": { "minSize": 1, "maxSize": held, "desiredSize": held },
                "instanceTypes": [INSTANCE_TYPE],
                "amiType": AMI_TYPE,
            }),
        )
        .await;
        assert_eq!(
            group.status, 200,
            "case {case:?}: expected 200 from CreateNodegroup, got {group:?}"
        );
        assert_eq!(
            group.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the transient status a client polls on, got \
             {group:?}"
        );

        // The instances that group's Auto Scaling group launched, as the services that own
        // them report them: capacity, not a settled node group.
        let instances: Vec<_> = row
            .launched
            .iter()
            .map(|(id, zone, address)| instance(id, zone, INSTANCE_TYPE, address))
            .collect();
        let names: Vec<String> = instances
            .iter()
            .map(|launched| launched.node_name().to_string())
            .collect();
        register_nodes(&engine, row.cluster, row.nodegroup, &instances);

        // THE DATA PLANE, as the client sees it: one Ready node per instance the group
        // holds, reached by looking again at the cluster's own API and nowhere else.
        let nodes = nodes_until(&config, case, held).await;
        for node in &nodes {
            let condition = ready_condition(case, node);
            assert_eq!(
                condition["status"],
                json!("True"),
                "case {case:?}: a node of a settled node group reports Ready, got {condition}"
            );
            let name = node["metadata"]["name"].as_str().unwrap_or_default();
            assert!(
                names.iter().any(|known| known == name),
                "case {case:?}: expected a node named for one of the group's instances \
                 {names:?}, got {name:?}"
            );
        }

        // THE WORKLOAD, pulled through the cache rule and run on that capacity.
        let image = format!("{registry}/{}/{}:{}", row.prefix, row.repository, row.tag);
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
        let placed = concluded.body["spec"]["nodeName"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            names.contains(&placed),
            "case {case:?}: expected the pod on one of the node group's own nodes {names:?}, got \
             {placed:?}"
        );
        // AND THE REGISTRY HOLDS WHAT THAT PULL IMPORTED: the mirrored repository the rule's
        // prefix put the upstream image under, which is what shows the pull reached an image
        // rather than being reported as served.
        let mirrored = format!("{}/{}", row.prefix, row.repository);
        let repositories = described_repositories(&router).await;
        assert!(
            repositories.contains(&mirrored),
            "case {case:?}: the first pull must leave {mirrored:?} in the registry, got \
             {repositories:?}"
        );

        // And what the container reports having run is the manifest THAT registry resolved for
        // the tag the pod asked for, read from Amazon ECR itself rather than matched as a
        // shape: a pull nothing imported would report a digest the registry does not hold.
        let imported = imported_digest(&router, case, &mirrored, row.tag).await;
        let status = concluded.body["status"]["containerStatuses"][0].clone();
        assert_eq!(
            status["imageID"],
            json!(format!("{registry}/{mirrored}@{imported}")),
            "case {case:?}: the container reports the digest the registry resolved for \
             {image:?}, got {status}"
        );

        // ONLY NOW is the node group asked about, and the control plane reports the terminal
        // status, the role its nodes run under and the health issue list a client tells a
        // settled node group from one that will never settle by.
        let settled = describe_nodegroup(&router, row.cluster, row.nodegroup).await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the node group reached a terminal status with nothing polling it, \
             got {settled:?}"
        );
        assert_eq!(
            settled.body["nodegroup"]["nodeRole"],
            json!(role),
            "case {case:?}: the node group reports the role its nodes pulled as, got {settled:?}"
        );
        assert_eq!(
            settled.body["nodegroup"]["health"]["issues"],
            json!([]),
            "case {case:?}: a node group that came up publishes an empty issue list, got \
             {settled:?}"
        );
    }
}
