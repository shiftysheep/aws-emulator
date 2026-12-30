// SPDX-License-Identifier: CC0-1.0

//! An EKS Auto Mode `CreateCluster` reaches a VERDICT on the call that makes it: a request
//! whose parameters satisfy the rules Amazon EKS states for them is served, and the only
//! `computeConfig.nodeRoleArn` refusal is the one IAM grounds.
//!
//! The RULE under test: `CreateCluster` answers every request it is handed with either the
//! cluster it provisioned — HTTP 200, `cluster.status` `CREATING`, and each capability the
//! request configured echoed back — or a modelled refusal of a rule that request actually
//! broke. So a request that breaks none is never answered `InvalidParameterException`,
//! whatever the shape of its optional members; the one such refusal an Auto Mode node role
//! earns is grounded in IAM answering that the account holds no role of that ARN
//! (`ComputeConfigRequest$nodeRoleArn` is "The ARN of the IAM Role EKS will assign to EC2
//! Managed Instances in your EKS Auto Mode cluster"), which is HTTP 400
//! `InvalidParameterException` carrying the sentence this service states for that class;
//! and a create refused that way writes nothing, so `DescribeCluster` for the name it
//! asked for answers `ResourceNotFoundException`.
//!
//! Why it is worth pinning per-row: a client provisioning an Auto Mode cluster retries
//! `InvalidParameterException` with a backoff ladder, because that is the class a create
//! made moments after its IAM roles can legitimately earn. An emulator answering that
//! class for a VALID request therefore does not merely answer wrongly — it consumes the
//! client's whole session and reaches no verdict on anything, so every row below asserts
//! the FIRST call's answer and never retries.
//!
//! IAM is mounted beside this service here (`crate::wire::emulator_with_identity`), because
//! what the rule is grounded in is what IAM holds: the roles are created — and, for the
//! rows about a role that is gone, deleted — through IAM's own API, and read back through
//! `GetRole` so each row's premise is IAM's answer rather than this suite's assumption.
//!
//! The rows differ along what the rule generalises over: whether IAM holds the node role
//! (one it holds, one it held until the role was deleted, one it never held), the IAM path
//! the role sits under (IAM addresses a role by NAME, so the path is part of the ARN and
//! not part of the identity), how many node pools the compute capability names, which
//! `accessConfig.authenticationMode` the cluster is created in, and whether
//! `bootstrapSelfManagedAddons` is asked for, off, or left out entirely.
//!
//! The IAM-grounded refusal of the node role an `UpdateClusterConfig` names, and the same
//! create driven against subnets EC2 really holds, live in the router's
//! `eks_auto_mode_node_role_resolves_in_iam` suite; this one is the CREATE's own parameter
//! space, which needs no third service.
//!
//! Nothing here waits a span out or asserts on elapsed time.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{create, describe};
use crate::pod_identity_resolves_the_cluster_first::{role_arn, service_trust_policy};
use crate::wire::{emulator_with_identity, error_code, query, Answer};

/// The sentence a `computeConfig.nodeRoleArn` naming a role IAM does not hold is refused
/// with, written out here rather than read from the crate's own constant so this suite
/// pins the WORDING a client branches on. Entirely fixed text: it carries nothing of the
/// request.
pub(crate) const NODE_ROLE_DOES_NOT_EXIST: &str = "Provided NodeRole does not exist";

/// The cluster role every row passes, so what tells the rows apart is their NODE role.
const CLUSTER_ROLE: &str = "autoModeVerdictClusterRole";

/// The service principal that assumes a cluster's own role, and the one that assumes the
/// role the Auto Mode node pools' instances run as — the instances are Amazon EC2
/// instances, so Amazon EC2 is what assumes their role.
const CLUSTER_ROLE_PRINCIPAL: &str = "eks.amazonaws.com";
/// See [`CLUSTER_ROLE_PRINCIPAL`].
const NODE_ROLE_PRINCIPAL: &str = "ec2.amazonaws.com";

/// IAM's own API version, the one every setup call below is made against.
const IAM_API_VERSION: &str = "2010-05-08";

/// Create the cluster's OWN role in IAM — the one every row of [`ROWS`] passes, so each
/// row is judged on its NODE role alone. Shared with the suites that drive those same
/// rows, so the premise they all rest on is set up the one way.
pub(crate) async fn create_cluster_role(router: &MultiServiceRouter) {
    let (status, body) = query(
        router,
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
}

/// What IAM holds for the role a row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// IAM holds the role.
    Yes,
    /// IAM held it, and the role was deleted.
    Deleted,
    /// IAM never held it.
    Never,
}

/// One row: the Auto Mode request a client makes, and what IAM holds for the node role it
/// names.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    /// The cluster the row asks for, unique per row so one row's store is not another's.
    pub(crate) cluster: &'static str,
    /// The role's own name, unique per row so one row's IAM state is not another's.
    pub(crate) role_name: &'static str,
    /// The path the role is created under, `None` for the path `CreateRole` uses by
    /// default.
    pub(crate) path: Option<&'static str>,
    pub(crate) held: Held,
    /// The node pools the compute capability names. `general-purpose` and `system` are the
    /// built-in pools EKS Auto Mode publishes (`ComputeConfigRequest$nodePools`); nothing
    /// in this rule depends on which they are, only that the capability names some.
    pub(crate) node_pools: &'static [&'static str],
    /// The `accessConfig.authenticationMode` the cluster is created in, `None` for a
    /// request carrying no `accessConfig` at all.
    pub(crate) authentication_mode: Option<&'static str>,
    /// `bootstrapSelfManagedAddons`, `None` for a request that leaves it out.
    pub(crate) bootstrap_self_managed_addons: Option<bool>,
}

/// The rows (see the module docs).
pub(crate) const ROWS: &[Row] = &[
    Row {
        case: "one node pool, API authentication, and no self-managed add-ons",
        cluster: "auto-mode-verdict-api",
        role_name: "autoModeVerdictLiveRole",
        path: None,
        held: Held::Yes,
        node_pools: &["general-purpose"],
        authentication_mode: Some("API"),
        bootstrap_self_managed_addons: Some(false),
    },
    Row {
        case: "two node pools, a role under a path of its own, and the add-ons bootstrapped",
        cluster: "auto-mode-verdict-pathed",
        role_name: "autoModeVerdictLivePathedRole",
        path: Some("/service-role/"),
        held: Held::Yes,
        node_pools: &["general-purpose", "system"],
        authentication_mode: Some("API_AND_CONFIG_MAP"),
        bootstrap_self_managed_addons: Some(true),
    },
    Row {
        case: "a node pool no other row names, with no accessConfig and no bootstrap switch",
        cluster: "auto-mode-verdict-defaults",
        role_name: "auto_mode.verdict-live-3",
        path: None,
        held: Held::Yes,
        node_pools: &["system"],
        authentication_mode: None,
        bootstrap_self_managed_addons: None,
    },
    Row {
        case: "a node role that was deleted from IAM",
        cluster: "auto-mode-verdict-deleted",
        role_name: "autoModeVerdictDeletedRole",
        path: None,
        held: Held::Deleted,
        node_pools: &["general-purpose"],
        authentication_mode: Some("API"),
        bootstrap_self_managed_addons: Some(false),
    },
    Row {
        case: "a pathed node role that was deleted from IAM",
        cluster: "auto-mode-verdict-deleted-pathed",
        role_name: "autoModeVerdictDeletedPathedRole",
        path: Some("/service-role/"),
        held: Held::Deleted,
        node_pools: &["general-purpose", "system"],
        authentication_mode: Some("API_AND_CONFIG_MAP"),
        bootstrap_self_managed_addons: Some(true),
    },
    Row {
        case: "a node role of this account that IAM never held",
        cluster: "auto-mode-verdict-absent",
        role_name: "autoModeVerdictAbsentRole",
        path: None,
        held: Held::Never,
        node_pools: &["system"],
        authentication_mode: None,
        bootstrap_self_managed_addons: None,
    },
];

/// The ARN of the row's role, under the path it was created at.
pub(crate) fn row_role_arn(row: &Row) -> String {
    match row.path {
        None => role_arn(row.role_name),
        Some(path) => role_arn(&format!("{}{}", path.trim_start_matches('/'), row.role_name)),
    }
}

/// The `CreateCluster` body the row makes: the three capabilities EKS Auto Mode is made of,
/// enabled together, with the row's node pools and the role their instances run as.
pub(crate) fn auto_mode_request(row: &Row) -> Value {
    let mut body = json!({
        "name": row.cluster,
        "roleArn": role_arn(CLUSTER_ROLE),
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
        "computeConfig": {
            "enabled": true,
            "nodePools": row.node_pools,
            "nodeRoleArn": row_role_arn(row),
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
/// answers about it — the rule is grounded in that answer, so it is asserted rather than
/// assumed from the calls above it.
pub(crate) async fn settle_node_role(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    if row.held != Held::Never {
        let mut parameters = vec![
            ("RoleName", row.role_name.to_string()),
            (
                "AssumeRolePolicyDocument",
                service_trust_policy(NODE_ROLE_PRINCIPAL),
            ),
        ];
        if let Some(path) = row.path {
            parameters.push(("Path", path.to_string()));
        }
        let (status, body) = query(router, "iam", IAM_API_VERSION, "CreateRole", &parameters).await;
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
        "case {case:?}: setup GetRole {:?} must answer {expected} for a role IAM {}, \
         got {status} {body}",
        row.role_name,
        if row.held == Held::Yes {
            "holds"
        } else {
            "does not hold"
        }
    );
}

/// Assert the answer a request whose parameters all hold earns: the cluster it provisioned,
/// reported `CREATING`, with every capability it configured echoed.
fn assert_served(row: &Row, answer: &Answer) {
    let case = row.case;
    let node_role = row_role_arn(row);
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (200, ""),
        "case {case:?}: a request breaking no rule must be served on the call that made it, \
         got {answer:?}"
    );
    let cluster = answer.cluster();
    assert_eq!(
        cluster["status"],
        json!("CREATING"),
        "case {case:?}: an accepted create answers a CREATING cluster, got {cluster:?}"
    );
    assert_eq!(
        cluster["computeConfig"]["nodeRoleArn"],
        json!(node_role),
        "case {case:?}: the create must echo the node role it was given, got {cluster:?}"
    );
    assert_eq!(
        cluster["computeConfig"]["nodePools"],
        json!(row.node_pools),
        "case {case:?}: the create must echo the node pools it was given, got {cluster:?}"
    );
    assert_eq!(
        cluster["computeConfig"]["enabled"],
        json!(true),
        "case {case:?}: the compute capability it enabled must be reported enabled, \
         got {cluster:?}"
    );
    assert_eq!(
        cluster["storageConfig"]["blockStorage"]["enabled"],
        json!(true),
        "case {case:?}: the block storage capability it enabled must be reported enabled, \
         got {cluster:?}"
    );
    assert_eq!(
        cluster["kubernetesNetworkConfig"]["elasticLoadBalancing"]["enabled"],
        json!(true),
        "case {case:?}: the load balancing capability it enabled must be reported enabled, \
         got {cluster:?}"
    );
    if let Some(mode) = row.authentication_mode {
        assert_eq!(
            cluster["accessConfig"]["authenticationMode"],
            json!(mode),
            "case {case:?}: the cluster must be created in the mode it asked for, \
             got {cluster:?}"
        );
    }
}

/// Assert the refusal a node role IAM does not hold earns: the class, the status, and the
/// sentence — all of it fixed text.
pub(crate) fn assert_node_role_refusal(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (400, "InvalidParameterException"),
        "case {case:?}: a node role IAM does not hold must be refused 400 \
         InvalidParameterException, got {answer:?}"
    );
    assert_eq!(
        answer.message(),
        NODE_ROLE_DOES_NOT_EXIST,
        "case {case:?}: expected {NODE_ROLE_DOES_NOT_EXIST:?}, got {answer:?}"
    );
}

/// RULE: see the module docs — one call, one verdict, over the Auto Mode create's own
/// parameter space.
#[tokio::test]
async fn an_auto_mode_create_is_answered_on_the_call_that_makes_it() {
    let router = emulator_with_identity();

    create_cluster_role(&router).await;

    for row in ROWS {
        let case = row.case;
        settle_node_role(&router, row).await;

        // The FIRST call's answer, never retried: a valid request answered
        // `InvalidParameterException` is what burns a client's whole session.
        let answer = create(&router, &auto_mode_request(row)).await;

        if row.held == Held::Yes {
            assert_served(row, &answer);

            // And the cluster it wrote reads back, carrying the same compute capability.
            let read = describe(&router, row.cluster).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the created cluster must read back, got {read:?}"
            );
            assert_eq!(
                read.cluster()["computeConfig"]["nodeRoleArn"],
                json!(row_role_arn(row)),
                "case {case:?}: the stored cluster must carry that node role, got {read:?}"
            );
            assert_eq!(
                read.cluster()["computeConfig"]["nodePools"],
                json!(row.node_pools),
                "case {case:?}: the stored cluster must carry the pools it was given, \
                 got {read:?}"
            );
            continue;
        }

        assert_node_role_refusal(case, &answer);

        // A refused create writes nothing, so the name it asked for is reported as the
        // absence it is — the sentence's only variable part being that name.
        let read = describe(&router, row.cluster).await;
        assert_eq!(
            (read.status, error_code(&read).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a refused create must store no cluster, got {read:?}"
        );
        assert_eq!(
            read.message(),
            format!("No cluster found for name: {}.", row.cluster),
            "case {case:?}: expected the not-found sentence naming the cluster, got {read:?}"
        );
    }
}

/// RULE: the same `CreateCluster` that was refused for its node role is SERVED once the
/// role it names is one IAM holds — the refusal is grounded in IAM's answer about that
/// role and in nothing the request's own shape says, so a client that creates the role and
/// calls again reaches the other verdict.
#[tokio::test]
async fn the_node_role_refusal_is_grounded_in_iam_alone() {
    let router = emulator_with_identity();
    let role = "autoModeVerdictRecreatedRole";
    let row = Row {
        case: "a node role created only after the first create was refused",
        cluster: "auto-mode-verdict-regrounded",
        role_name: role,
        path: None,
        held: Held::Never,
        node_pools: &["general-purpose"],
        authentication_mode: Some("API"),
        bootstrap_self_managed_addons: Some(false),
    };
    let case = row.case;
    create_cluster_role(&router).await;

    let refused = create(&router, &auto_mode_request(&row)).await;
    assert_node_role_refusal(case, &refused);

    // The role IAM did not hold is created, and the IDENTICAL request is made again.
    let (status, body) = query(
        &router,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[
            ("RoleName", role.to_string()),
            (
                "AssumeRolePolicyDocument",
                service_trust_policy(NODE_ROLE_PRINCIPAL),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the node role must be created, got {status} {body}"
    );

    let served = create(&router, &auto_mode_request(&row)).await;
    assert_served(&row, &served);
    let read = describe(&router, row.cluster).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the cluster the accepted create wrote must read back, got {read:?}"
    );
    assert_eq!(
        read.cluster()["computeConfig"]["nodeRoleArn"],
        json!(row_role_arn(&row)),
        "case {case:?}: the stored cluster must carry that node role, got {read:?}"
    );
}
