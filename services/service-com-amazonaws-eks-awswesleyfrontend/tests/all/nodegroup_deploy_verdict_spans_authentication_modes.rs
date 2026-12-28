// SPDX-License-Identifier: CC0-1.0

//! The verdict a deploy reaches on a managed node group, under every authentication mode a
//! cluster's access configuration can be created with.
//!
//! The RULE under test: **what a managed node group's deploy comes to — the group's move out
//! of the transient status its create answers with into `ACTIVE`, the instances its capacity
//! holds joining the cluster this service serves as nodes carrying `{type: Ready, status:
//! "True"}`, and a pod scheduled onto them whose image is addressed under an Amazon ECR pull
//! through cache rule's `ecrRepositoryPrefix` being served by caching the upstream image into
//! this account's registry, so the FIRST pull materialises the mirrored repository and the
//! container runs to the terminal phase its program decides — is decided by the node group,
//! the role its nodes pull under and the registry that answers the pull. It is NOT decided by
//! how the cluster authenticates its API callers: `AccessConfigResponse$authenticationMode`
//! chooses whether an IAM principal is resolved through access entries, a `kube-system`
//! ConfigMap or both, and a node that a managed node group registers is admitted by Amazon
//! EKS itself, so every mode a cluster can be created with reaches the same verdict.**
//!
//! The rows differ along exactly that axis and nothing else: each row deploys the SAME estate
//! — one instance, one node role carrying the two AWS-managed policies AWS documents for one,
//! and one pod pulling the same upstream reference under a cache rule of its own — on a
//! cluster created with one authentication mode. The modes are the whole published set
//! ([`AUTHENTICATION_MODE_LADDER`], the values `AccessConfigRequest$authenticationMode`
//! takes), which the table is checked against below, so the two modes no recorded flow of
//! this estate names are driven here as well as the one that does.
//!
//! Why it is worth pinning on its own: the suites beside it drive the deploy-and-pull chain
//! on a cluster created with the smallest request the operation accepts, so its access
//! configuration is the service's default
//! (`nodegroup_deploy_and_pull_reaches_a_verdict.rs`, which varies how many instances the
//! group holds and the form of the cached reference, and
//! `nodegroup_node_pulls_its_cached_image.rs`, which varies what the registry answers). A
//! deploy whose data plane never settled because the cluster was asked for with an access
//! configuration of its own — the shape a stack-driven deploy declares — would leave those
//! green and still leave a client waiting with nothing decided.
//!
//! Amazon ECR and IAM are mounted beside this service on the ONE shared engine through the
//! harness `nodegroup_node_pulls_its_cached_image.rs` already owns, because the registry that
//! answers the pull is that service's and the documents in force on the node role are IAM's.
//! The instances a node group's Auto Scaling group launched are written the way the Amazon EC2
//! services report them, the one part of this estate no store of this emulator owns. Every
//! wait is for a CONDITION, re-read until it holds or a generous deadline passes; nothing here
//! measures elapsed time or sleeps a span out.

use serde_json::json;
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::{
    POD_PHASE_FAILED, POD_PHASE_SUCCEEDED,
};
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    AUTHENTICATION_MODE_LADDER, STATUS_ACTIVE, STATUS_CREATING,
};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_data_plane_settlement::ready_nodes;
use crate::nodegroup_deploy_and_pull_reaches_a_verdict::imported_digest;
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup};
use crate::nodegroup_node_pulls_its_cached_image::{
    create_cache_rule, described_repositories, emulator, node_role, proxy_registry_host, CONTAINER,
    ECR_READ_POLICY, WORKER_NODE_POLICY,
};
use crate::wire::call;

/// The one-shot program every row's container declares: it writes a line and exits zero under
/// a restart policy that starts nothing again, so the pod reaches a terminal phase once — and
/// only once — its image has been fetched.
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The instance type and AMI line every row's node group is created with, as
/// `CreateNodegroup$instanceTypes` and `$amiType` spell the current Amazon Linux pair. One
/// shape for every row: what these rows vary is the cluster's authentication mode.
const INSTANCE_TYPE: &str = "t3.medium";
const AMI_TYPE: &str = "AL2023_x86_64_STANDARD";

/// The upstream repository and tag every row's pod addresses under its own cache rule
/// prefix — one reference, for the same reason.
const REPOSITORY: &str = "amazonlinux/amazonlinux";
const TAG: &str = "latest";

/// One row: the authentication mode its cluster is created with, and the estate it deploys.
struct Row {
    case: &'static str,
    /// The `accessConfig.authenticationMode` of the row's `CreateCluster` request.
    mode: &'static str,
    cluster: &'static str,
    nodegroup: &'static str,
    pod: &'static str,
    /// The `ecrRepositoryPrefix` of this row's own cache rule, so the repository the row's
    /// first pull materialises is the row's own. Within the length Amazon ECR accepts for
    /// one ("Member must have length less than or equal to 30").
    prefix: &'static str,
    /// The instance the row's node group launched, as `(instance id, zone, private address)`.
    launched: (&'static str, &'static str, &'static str),
}

/// The rows: one per authentication mode a cluster can be created with. Checked against
/// [`AUTHENTICATION_MODE_LADDER`] below, so a mode this service comes to accept is a row here
/// rather than an untested one.
const ROWS: &[Row] = &[
    Row {
        case: "a cluster resolving its callers through the aws-auth ConfigMap alone",
        mode: "CONFIG_MAP",
        cluster: "deploy-verdict-config-map",
        nodegroup: "verdict-config-map",
        pod: "verdict-config-map-pod",
        prefix: "verdict-cfgmap-cache",
        launched: ("i-0d1d1d1d1d1d1d1d1", "us-west-2a", "10.0.11.11"),
    },
    Row {
        case: "a cluster resolving its callers through access entries and the ConfigMap",
        mode: "API_AND_CONFIG_MAP",
        cluster: "deploy-verdict-api-and-config-map",
        nodegroup: "verdict-api-and-config-map",
        pod: "verdict-api-and-config-map-pod",
        prefix: "verdict-api-cfgmap-cache",
        launched: ("i-0e2e2e2e2e2e2e2e2", "us-west-2b", "10.0.12.12"),
    },
    Row {
        case: "a cluster resolving its callers through access entries alone",
        mode: "API",
        cluster: "deploy-verdict-api",
        nodegroup: "verdict-api",
        pod: "verdict-api-pod",
        prefix: "verdict-api-cache",
        launched: ("i-0f3f3f3f3f3f3f3f3", "us-west-2c", "10.0.13.13"),
    },
];

// ---------------------------------------------------------------------------
// RULE: see the module docs — the deploy's verdict is the node group's and the registry's,
// not the cluster's authentication mode's.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_deploy_reaches_its_verdict_under_every_cluster_authentication_mode() {
    // The table spans the published set rather than the one mode a recorded flow names.
    let covered: Vec<&str> = ROWS.iter().map(|row| row.mode).collect();
    for mode in AUTHENTICATION_MODE_LADDER {
        assert!(
            covered.contains(mode),
            "the table must span every published authentication mode \
             {AUTHENTICATION_MODE_LADDER:?}, got {covered:?}"
        );
    }
    assert_eq!(
        covered.len(),
        AUTHENTICATION_MODE_LADDER.len(),
        "the table must hold one row per published authentication mode \
         {AUTHENTICATION_MODE_LADDER:?}, got {covered:?}"
    );

    let (router, engine) = emulator();

    // THE ESTATE'S IDENTITY AND REGISTRY, as the client deploys them: the node role every
    // row's group runs under, carrying the two AWS-managed policies AWS documents for one,
    // and one pull through cache rule per prefix the rows pull under.
    let role = node_role(
        &router,
        "eksDeployVerdictModesNodeRole",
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
    // The address Amazon ECR itself hands a client to pull with, which is the authority a pod's
    // reference carries — read from that service rather than written here.
    let registry = proxy_registry_host(&router).await;

    for row in ROWS {
        let case = row.case;

        // THE CLUSTER, asked for with this row's access configuration.
        let created = call(
            &router,
            REGION,
            "POST",
            "/clusters",
            &json!({
                "name": row.cluster,
                "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
                "resourcesVpcConfig": { "subnetIds": ["subnet-11111111", "subnet-22222222"] },
                "accessConfig": { "authenticationMode": row.mode },
            })
            .to_string(),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        let described = poll_until_active(&router, REGION, row.cluster).await;
        assert_eq!(
            described.cluster()["accessConfig"]["authenticationMode"],
            json!(row.mode),
            "case {case:?}: the cluster this row deploys on runs the row's authentication mode, \
             got {described:?}"
        );
        let config = kubeconfig_of(row.cluster, &described);

        // THE NODE GROUP: one call, answered with the transient status a client polls on.
        let group = create_nodegroup_in(
            &router,
            REGION,
            row.cluster,
            &json!({
                "nodegroupName": row.nodegroup,
                "nodeRole": role,
                "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
                "scalingConfig": { "minSize": 1, "maxSize": 1, "desiredSize": 1 },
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

        // The instance that group's Auto Scaling group launched, as the services that own it
        // report it: capacity, not a settled node group.
        let (id, zone, address) = row.launched;
        let launched = instance(id, zone, INSTANCE_TYPE, address);
        let node_name = launched.node_name().to_string();
        register_nodes(
            &engine,
            row.cluster,
            row.nodegroup,
            std::slice::from_ref(&launched),
        );

        // THE DATA PLANE, as the client sees it: the instance the group holds, served as a
        // Ready node by the cluster's own API and nothing else.
        let nodes = ready_nodes(&config, case, 1).await;
        assert_eq!(
            nodes[0]["metadata"]["name"],
            json!(node_name),
            "case {case:?}: the node names the instance the group launched, got {:?}",
            nodes[0]
        );

        // THE WORKLOAD, pulled through this row's cache rule and run on that capacity.
        let image = format!("{registry}/{}/{REPOSITORY}:{TAG}", row.prefix);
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
            "case {case:?}: expected the pod on the node group's own node {node_name:?}, got {}",
            concluded.body
        );

        // AND THE REGISTRY HOLDS WHAT THAT PULL IMPORTED: the mirrored repository this row's
        // first pull under its rule's prefix materialised, and the manifest that registry
        // resolved for the tag the pod asked for — read from Amazon ECR itself rather than
        // matched as a shape, so a pull nothing imported is a failure here.
        let mirrored = format!("{}/{REPOSITORY}", row.prefix);
        let repositories = described_repositories(&router).await;
        assert!(
            repositories.contains(&mirrored),
            "case {case:?}: the first pull must leave {mirrored:?} in the registry, got \
             {repositories:?}"
        );
        let imported = imported_digest(&router, case, &mirrored, TAG).await;
        let status = concluded.body["status"]["containerStatuses"][0].clone();
        assert_eq!(
            status["imageID"],
            json!(format!("{registry}/{mirrored}@{imported}")),
            "case {case:?}: the container reports the digest the registry resolved for \
             {image:?}, got {status}"
        );

        // ONLY NOW is the node group asked about, and the control plane reports the terminal
        // status and the empty health issue list a client tells a settled node group by.
        let settled = describe_nodegroup(&router, row.cluster, row.nodegroup).await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the node group reached a terminal status with nothing polling it, \
             got {settled:?}"
        );
        assert_eq!(
            settled.body["nodegroup"]["health"]["issues"],
            json!([]),
            "case {case:?}: a node group that came up publishes an empty issue list, got \
             {settled:?}"
        );
    }
}
