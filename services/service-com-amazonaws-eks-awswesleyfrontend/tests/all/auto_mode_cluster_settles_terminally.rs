// SPDX-License-Identifier: CC0-1.0

//! An EKS Auto Mode `CreateCluster` SETTLES: the call that makes it is answered, and the
//! cluster it wrote — if it wrote one — reaches a TERMINAL status, so a client polling
//! `DescribeCluster` always reaches a verdict.
//!
//! RULE: `CreateCluster` answers the call that makes it and leaves nothing pending. A
//! `computeConfig.nodeRoleArn` — "The ARN of the IAM Role EKS will assign to EC2 Managed
//! Instances in your EKS Auto Mode cluster" (`ComputeConfigRequest$nodeRoleArn`) — that
//! IAM holds no role for is refused HTTP 400 `InvalidParameterException` with the sentence
//! this service states for that class, and writes NO cluster, so the name it asked for
//! stays a `ResourceNotFoundException` for the rest of the session rather than turning
//! into a cluster that is forever provisioning. A request whose node role IAM does hold is
//! written `CREATING`, and the clock owes that cluster the terminal `ACTIVE` it reaches
//! without any further call
//! ([`service_com_amazonaws_eks_awswesleyfrontend::state::CLUSTER_ACTIVATION_DELAY`]) —
//! with every capability the request configured still reported on the cluster that
//! settled.
//!
//! Why this is worth pinning beside the refusal's own suites: a client provisioning an
//! Auto Mode cluster waits on `DescribeCluster` for a terminal status. An emulator that
//! answers nothing for a bad node role, or that writes a cluster which never leaves
//! `CREATING`, makes that client wait forever — it never learns what is wrong and never
//! learns that anything is right, so neither arm of the rule is observable at all.
//!
//! IAM is mounted beside this service (`crate::wire::emulator_with_identity`) because the
//! refusal is grounded in what IAM holds: each row's role is created — and, for the row
//! about a role that is gone, deleted — through IAM's own API.
//!
//! The rows differ along what the rule generalises over: whether IAM holds the node role
//! (one it holds, one it held until the role was deleted, one it never held), how many
//! node pools the compute capability names, whether `bootstrapSelfManagedAddons` is asked
//! for, off or left out, and the `accessConfig.authenticationMode` the cluster is created
//! in.
//!
//! Nothing here waits a span out or asserts on elapsed time: the terminal status is waited
//! for by LOOKING AGAIN (`cluster_lifecycle::describe_when_active`), and the one assertion
//! about a refused name still being absent AFTER the activation span is anchored on an
//! accepted cluster of the same session having already settled, never on a clock reading.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{create, describe, describe_when_active};
use crate::pod_identity_resolves_the_cluster_first::{role_arn, service_trust_policy};
use crate::wire::{emulator_with_identity, error_code, query, Answer};

/// The sentence a `computeConfig.nodeRoleArn` naming a role IAM does not hold is refused
/// with, written out here rather than read from the crate's own constant so this suite
/// pins the WORDING a client branches on. Entirely fixed text: it carries nothing of the
/// request.
const NODE_ROLE_DOES_NOT_EXIST: &str = "Provided NodeRole does not exist";

/// The terminal status the clock owes a new cluster, and the only one a client waiting on
/// `DescribeCluster` can stop at.
const ACTIVE: &str = "ACTIVE";

/// The status a cluster is reported in between the create and that terminal move.
const CREATING: &str = "CREATING";

/// The cluster role every row passes, so what tells the rows apart is their NODE role.
const CLUSTER_ROLE: &str = "autoModeSettlesClusterRole";

/// The service principal that assumes a cluster's own role.
const CLUSTER_ROLE_PRINCIPAL: &str = "eks.amazonaws.com";

/// The principal that assumes the role an Auto Mode node pool's instances run as: the
/// instances are Amazon EC2 instances, so Amazon EC2 is what assumes it.
const NODE_ROLE_PRINCIPAL: &str = "ec2.amazonaws.com";

/// IAM's own API version, the one every setup call below is made against.
const IAM_API_VERSION: &str = "2010-05-08";

/// What IAM holds for the role a row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// IAM holds the role.
    Yes,
    /// IAM held it, and the role was deleted.
    Deleted,
    /// IAM never held it.
    Never,
}

/// One row: the Auto Mode request a client makes, and what IAM holds for the node role it
/// names.
struct Row {
    case: &'static str,
    /// The cluster the row asks for, unique per row so one row's store is not another's.
    cluster: &'static str,
    /// The role's own name, unique per row so one row's IAM state is not another's.
    role_name: &'static str,
    held: Held,
    /// The node pools the compute capability names. `general-purpose` and `system` are the
    /// built-in pools EKS Auto Mode publishes (`ComputeConfigRequest$nodePools`); nothing
    /// in this rule depends on which they are.
    node_pools: &'static [&'static str],
    /// `accessConfig.authenticationMode`, `None` for a request carrying no `accessConfig`.
    authentication_mode: Option<&'static str>,
    /// `bootstrapSelfManagedAddons`, `None` for a request that leaves it out.
    bootstrap_self_managed_addons: Option<bool>,
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "one node pool, API authentication, and no self-managed add-ons",
        cluster: "auto-mode-settles-api",
        role_name: "autoModeSettlesLiveRole",
        held: Held::Yes,
        node_pools: &["general-purpose"],
        authentication_mode: Some("API"),
        bootstrap_self_managed_addons: Some(false),
    },
    Row {
        case: "two node pools and the self-managed add-ons bootstrapped",
        cluster: "auto-mode-settles-bootstrapped",
        role_name: "autoModeSettlesLiveBootstrapRole",
        held: Held::Yes,
        node_pools: &["general-purpose", "system"],
        authentication_mode: Some("API_AND_CONFIG_MAP"),
        bootstrap_self_managed_addons: Some(true),
    },
    Row {
        case: "a pool no other row names, with no accessConfig and no bootstrap switch",
        cluster: "auto-mode-settles-defaults",
        role_name: "autoModeSettlesLiveDefaultsRole",
        held: Held::Yes,
        node_pools: &["system"],
        authentication_mode: None,
        bootstrap_self_managed_addons: None,
    },
    Row {
        case: "a node role that was deleted from IAM",
        cluster: "auto-mode-settles-deleted",
        role_name: "autoModeSettlesDeletedRole",
        held: Held::Deleted,
        node_pools: &["general-purpose", "system"],
        authentication_mode: Some("API_AND_CONFIG_MAP"),
        bootstrap_self_managed_addons: Some(true),
    },
    Row {
        case: "a node role of this account that IAM never held",
        cluster: "auto-mode-settles-absent",
        role_name: "autoModeSettlesAbsentRole",
        held: Held::Never,
        node_pools: &["general-purpose"],
        authentication_mode: None,
        bootstrap_self_managed_addons: Some(false),
    },
];

/// The `CreateCluster` body the row makes: the three capabilities EKS Auto Mode is made
/// of, enabled together, with the row's node pools and the role their instances run as.
fn auto_mode_request(row: &Row) -> Value {
    let mut body = json!({
        "name": row.cluster,
        "roleArn": role_arn(CLUSTER_ROLE),
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
        "computeConfig": {
            "enabled": true,
            "nodePools": row.node_pools,
            "nodeRoleArn": role_arn(row.role_name),
        },
        "storageConfig": { "blockStorage": { "enabled": true } },
        "kubernetesNetworkConfig": { "elasticLoadBalancing": { "enabled": true } },
    });
    if let Some(mode) = row.authentication_mode {
        body["accessConfig"] = json!({ "authenticationMode": mode });
    }
    if let Some(bootstrap) = row.bootstrap_self_managed_addons {
        body["bootstrapSelfManagedAddons"] = json!(bootstrap);
    }
    body
}

/// Put the row's node role into IAM in the state its case is about, and read back what IAM
/// answers about it — the refusal is grounded in that answer, so it is asserted rather than
/// assumed from the calls above it.
async fn settle_node_role(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    if row.held != Held::Never {
        let (status, body) = query(
            router,
            "iam",
            IAM_API_VERSION,
            "CreateRole",
            &[
                ("RoleName", row.role_name.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    service_trust_policy(NODE_ROLE_PRINCIPAL),
                ),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup CreateRole {:?} must succeed, got {status} {body}",
            row.role_name
        );
    }
    if row.held == Held::Deleted {
        let (status, body) = query(
            router,
            "iam",
            IAM_API_VERSION,
            "DeleteRole",
            &[("RoleName", row.role_name.to_string())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup DeleteRole {:?} must succeed, got {status} {body}",
            row.role_name
        );
    }
    let (status, body) = query(
        router,
        "iam",
        IAM_API_VERSION,
        "GetRole",
        &[("RoleName", row.role_name.to_string())],
    )
    .await;
    let expected = if row.held == Held::Yes { 200 } else { 404 };
    assert_eq!(
        status, expected,
        "case {case:?}: setup GetRole {:?} must answer {expected}, got {status} {body}",
        row.role_name
    );
}

/// Assert the refusal a node role IAM does not hold earns: the class, the status, and the
/// sentence — all of it fixed text.
fn assert_node_role_refusal(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (400, "InvalidParameterException"),
        "case {case:?}: a node role IAM does not hold must be refused 400 \
         InvalidParameterException on the call that named it, got {answer:?}"
    );
    assert_eq!(
        answer.message(),
        NODE_ROLE_DOES_NOT_EXIST,
        "case {case:?}: expected {NODE_ROLE_DOES_NOT_EXIST:?}, got {answer:?}"
    );
}

/// Assert that `cluster` is reported as the absence it is, with the one sentence this
/// service states for a cluster name it holds nothing for.
fn assert_absent(case: &str, cluster: &str, read: &Answer) {
    assert_eq!(
        (read.status, error_code(read).as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: a refused create must store no cluster, got {read:?}"
    );
    assert_eq!(
        read.message(),
        format!("No cluster found for name: {cluster}."),
        "case {case:?}: expected the not-found sentence naming the cluster, got {read:?}"
    );
}

/// RULE: see the module docs — an Auto Mode create settles, each arm on a terminal answer.
#[tokio::test]
async fn an_auto_mode_create_settles_on_a_terminal_answer() {
    let router = emulator_with_identity();

    // The cluster's own role, which every row passes, so each row is judged on its NODE
    // role alone.
    let (status, body) = query(
        &router,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[
            ("RoleName", CLUSTER_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                service_trust_policy(CLUSTER_ROLE_PRINCIPAL),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the cluster role must be created, got {status} {body}"
    );

    for row in ROWS {
        let case = row.case;
        settle_node_role(&router, row).await;

        let answer = create(&router, &auto_mode_request(row)).await;

        if row.held != Held::Yes {
            // The refused arm: answered on the call that made it, and nothing written.
            assert_node_role_refusal(case, &answer);
            assert_absent(case, row.cluster, &describe(&router, row.cluster).await);
            continue;
        }

        // The accepted arm: written `CREATING`, and owed a terminal status.
        assert_eq!(
            (answer.status, error_code(&answer).as_str()),
            (200, ""),
            "case {case:?}: a request breaking no rule must be served, got {answer:?}"
        );
        assert_eq!(
            answer.cluster()["status"],
            json!(CREATING),
            "case {case:?}: an accepted create answers a {CREATING} cluster, got {answer:?}"
        );

        // The terminal status, reached by LOOKING AGAIN rather than by waiting a span out.
        let settled = describe_when_active(&router, row.cluster).await;
        assert_eq!(
            settled.cluster()["status"],
            json!(ACTIVE),
            "case {case:?}: the clock owes a new cluster {ACTIVE}, got {settled:?}"
        );
        // And the capabilities the request configured are still what the SETTLED cluster
        // reports: the move to a terminal status is a status move and nothing else.
        assert_eq!(
            settled.cluster()["computeConfig"]["nodeRoleArn"],
            json!(role_arn(row.role_name)),
            "case {case:?}: the settled cluster must carry that node role, got {settled:?}"
        );
        assert_eq!(
            settled.cluster()["computeConfig"]["nodePools"],
            json!(row.node_pools),
            "case {case:?}: the settled cluster must carry the pools it was given, \
             got {settled:?}"
        );
        assert_eq!(
            settled.cluster()["computeConfig"]["enabled"],
            json!(true),
            "case {case:?}: the settled cluster must report compute enabled, got {settled:?}"
        );
        assert_eq!(
            settled.cluster()["storageConfig"]["blockStorage"]["enabled"],
            json!(true),
            "case {case:?}: the settled cluster must report block storage enabled, \
             got {settled:?}"
        );
        assert_eq!(
            settled.cluster()["kubernetesNetworkConfig"]["elasticLoadBalancing"]["enabled"],
            json!(true),
            "case {case:?}: the settled cluster must report load balancing enabled, \
             got {settled:?}"
        );
        if let Some(mode) = row.authentication_mode {
            assert_eq!(
                settled.cluster()["accessConfig"]["authenticationMode"],
                json!(mode),
                "case {case:?}: the settled cluster must be in the mode it asked for, \
                 got {settled:?}"
            );
        }
    }

    // A refused create never becomes a cluster LATER either: by now every accepted row of
    // this session has already reached its terminal status, so the span in which a written
    // cluster would have moved has demonstrably passed — and each refused name is still the
    // absence the refusal left behind. Anchored on that settlement rather than on a clock
    // reading, so nothing here depends on how fast the host runs.
    for row in ROWS.iter().filter(|row| row.held != Held::Yes) {
        assert_absent(row.case, row.cluster, &describe(&router, row.cluster).await);
    }
}
