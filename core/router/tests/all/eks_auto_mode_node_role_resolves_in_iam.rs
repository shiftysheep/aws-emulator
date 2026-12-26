// SPDX-License-Identifier: CC0-1.0

//! The IAM role an EKS Auto Mode cluster assigns to the instances of its node pools is
//! resolved against IAM, and a create that names a role IAM does not hold is refused
//! rather than stored.
//!
//! The RULE under test: `computeConfig.nodeRoleArn` is "The ARN of the IAM Role EKS will
//! assign to EC2 Managed Instances in your EKS Auto Mode cluster"
//! (`ComputeConfigRequest$nodeRoleArn`), so Amazon EKS resolves it against IAM and
//! refuses a request whose value names no role this account holds with
//! `InvalidParameterException` (HTTP 400) and the sentence it states for that class —
//! "Provided NodeRole does not exist" — writing no cluster, while a request naming a role
//! IAM does hold is ACCEPTED, answering a `CREATING` cluster whose `computeConfig`
//! reports the role it was given.
//!
//! This needs more than one service on one engine — EKS asks IAM over the in-process
//! callback, so a single-service router has nothing to ask — which is why the suite lives
//! here rather than in the EKS crate.
//!
//! The rows differ along what the rule generalises over: whether IAM holds the role (one
//! it holds, one it held until the role was deleted, one it never held), the path the
//! role sits under (the default path and a path of its own, since IAM addresses a role by
//! NAME), and the operation that names it (`CreateCluster`, and the `UpdateClusterConfig`
//! that enables the same compute capability on a cluster that has none).
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on a sized thread. The request harness is the test crate's own:
//! `eks_wire` for the drivers and the answer, `query_wire` for the XML readers.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};

use crate::eks_wire::{cluster_body, ec2, eks, iam, role_arn, Answer, REGION};
use crate::query_wire::opt_element;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long the update arm looks for the cluster it runs against to report the status the
/// clock owes it. Generous: what is waited on is the service's own span, and nothing here
/// measures elapsed time.
const ACTIVE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// How often it looks again.
const LOOK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// The sentence a `computeConfig.nodeRoleArn` naming a role IAM does not hold earns,
/// written out here rather than read from the crate's constant so this suite pins the
/// WORDING a client branches on. Entirely fixed text: it carries nothing of the request.
const NODE_ROLE_DOES_NOT_EXIST: &str = "Provided NodeRole does not exist";

/// The trust policy a node role carries: the instances of an Auto Mode node pool are
/// Amazon EC2 instances, so Amazon EC2 is the principal that assumes it.
///
/// Written compactly and with no `&`, `=`, `+` or `%`, so it travels in an `awsQuery`
/// form body as written.
fn node_role_trust_policy() -> String {
    "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"ec2.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}"
        .to_string()
}

/// The `CreateCluster` body the recorded Auto Mode flow sends: the three capabilities
/// EKS Auto Mode is made of, enabled together, with the node pools and the role their
/// instances run as.
fn auto_mode_body(name: &str, subnets: &[String], node_role: &str) -> serde_json::Value {
    let mut body = cluster_body(name, subnets);
    body["accessConfig"] = serde_json::json!({ "authenticationMode": "API" });
    body["computeConfig"] = serde_json::json!({
        "enabled": true,
        "nodePools": ["general-purpose"],
        "nodeRoleArn": node_role,
    });
    body["kubernetesNetworkConfig"] = serde_json::json!({
        "elasticLoadBalancing": { "enabled": true },
    });
    body["storageConfig"] = serde_json::json!({ "blockStorage": { "enabled": true } });
    body["bootstrapSelfManagedAddons"] = serde_json::json!(false);
    body
}

/// What IAM holds for the role a row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// IAM holds the role.
    Yes,
    /// IAM held it and the role was deleted.
    Deleted,
    /// IAM never held it.
    Never,
}

/// One row: the role IAM is asked about, and whether it holds it.
struct Row {
    case: &'static str,
    /// The role's own name, unique per row so one row's IAM state is not another's.
    role_name: &'static str,
    /// The path the role is created under, `None` for IAM's default path.
    path: Option<&'static str>,
    held: Held,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a node role IAM holds",
            role_name: "auto-mode-live-node-role",
            path: None,
            held: Held::Yes,
        },
        Row {
            case: "a node role IAM holds under a path of its own",
            role_name: "auto-mode-pathed-node-role",
            path: Some("/service-role/"),
            held: Held::Yes,
        },
        Row {
            case: "a node role that was deleted from IAM",
            role_name: "auto-mode-deleted-node-role",
            path: None,
            held: Held::Deleted,
        },
        Row {
            case: "a pathed node role that was deleted from IAM",
            role_name: "auto-mode-deleted-pathed-node-role",
            path: Some("/service-role/"),
            held: Held::Deleted,
        },
        Row {
            case: "a node role of this account that IAM never held",
            role_name: "auto-mode-absent-node-role",
            path: None,
            held: Held::Never,
        },
    ]
}

/// The ARN of the row's role, under the path it was created at.
fn row_role_arn(row: &Row) -> String {
    match row.path {
        None => role_arn(row.role_name),
        Some(path) => role_arn(&format!("{}{}", path.trim_start_matches('/'), row.role_name)),
    }
}

/// Assert the refusal a node role IAM does not hold earns: the class, the sentence, and
/// that it carries nothing of the request beyond it.
fn assert_node_role_refusal(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.error_type.as_deref()),
        (400, Some("InvalidParameterException")),
        "case {case:?}: a node role IAM does not hold must be refused 400 \
         InvalidParameterException, got {answer:?}"
    );
    assert_eq!(
        answer.message(),
        NODE_ROLE_DOES_NOT_EXIST,
        "case {case:?}: expected {NODE_ROLE_DOES_NOT_EXIST:?}, got {:?}",
        answer.message()
    );
}

#[test]
fn an_auto_mode_node_role_iam_does_not_hold_is_refused_and_stores_no_cluster() {
    std::thread::Builder::new()
        .name("eks-auto-mode-node-role".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("a current-thread runtime");

            // ---------------------------------------------------------------
            // Setup: the network the control plane is placed in — a VPC with one
            // subnet in each of two Availability Zones, created through EC2 itself.
            // ---------------------------------------------------------------
            let created = ec2(&router, &runtime, "CreateVpc", &[("CidrBlock", "10.8.0.0/16")]);
            assert_eq!(
                created.status, 200,
                "setup: CreateVpc must succeed, got {created:?}"
            );
            let vpc_id = opt_element(&created.text, "vpcId")
                .unwrap_or_else(|| panic!("setup: no <vpcId> in {}", created.text));
            let zones = [format!("{REGION}a"), format!("{REGION}b")];
            let mut subnets: Vec<String> = Vec::new();
            for (cidr_block, zone) in ["10.8.1.0/24", "10.8.2.0/24"].into_iter().zip(&zones) {
                let answer = ec2(
                    &router,
                    &runtime,
                    "CreateSubnet",
                    &[
                        ("VpcId", vpc_id.as_str()),
                        ("CidrBlock", cidr_block),
                        ("AvailabilityZone", zone.as_str()),
                    ],
                );
                assert_eq!(
                    answer.status, 200,
                    "setup: CreateSubnet {cidr_block} must succeed, got {answer:?}"
                );
                subnets.push(
                    opt_element(&answer.text, "subnetId")
                        .unwrap_or_else(|| panic!("setup: no <subnetId> in {}", answer.text)),
                );
            }

            // The cluster's own role, which every row names, so each row is judged on its
            // NODE role alone.
            let cluster_role_trust =
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"Service\":\"eks.amazonaws.com\"},\
                 \"Action\":\"sts:AssumeRole\"}]}";
            let answer = iam(
                &router,
                &runtime,
                "CreateRole",
                &[
                    ("RoleName", "eksClusterRole"),
                    ("AssumeRolePolicyDocument", cluster_role_trust),
                ],
            );
            assert_eq!(
                answer.status, 200,
                "setup: the cluster role must be created, got {answer:?}"
            );

            // Each row's node role, in the state its case is about.
            let trust = node_role_trust_policy();
            for row in &rows() {
                if row.held == Held::Never {
                    continue;
                }
                let mut params = vec![
                    ("RoleName", row.role_name),
                    ("AssumeRolePolicyDocument", trust.as_str()),
                ];
                if let Some(path) = row.path {
                    params.push(("Path", path));
                }
                let answer = iam(&router, &runtime, "CreateRole", &params);
                assert_eq!(
                    answer.status, 200,
                    "setup: CreateRole {} must succeed, got {answer:?}",
                    row.role_name
                );
                if row.held == Held::Deleted {
                    let answer = iam(
                        &router,
                        &runtime,
                        "DeleteRole",
                        &[("RoleName", row.role_name)],
                    );
                    assert_eq!(
                        answer.status, 200,
                        "setup: DeleteRole {} must succeed, got {answer:?}",
                        row.role_name
                    );
                }
                // What IAM answers about the role is what the rule is grounded in, so it
                // is read back here rather than assumed from the calls above.
                let read = iam(&router, &runtime, "GetRole", &[("RoleName", row.role_name)]);
                let expected = if row.held == Held::Deleted { 404 } else { 200 };
                assert_eq!(
                    read.status, expected,
                    "setup: GetRole {} must answer {expected}, got {read:?}",
                    row.role_name
                );
            }

            // ---------------------------------------------------------------
            // RULE: an Auto Mode create resolves its node role against IAM.
            // ---------------------------------------------------------------
            for (index, row) in rows().iter().enumerate() {
                let case = row.case;
                let node_role = row_role_arn(row);
                let name = format!("auto-mode-{index}");
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(auto_mode_body(&name, &subnets, &node_role)),
                );
                let read = eks(&router, &runtime, "GET", &format!("/clusters/{name}"), None);

                if row.held == Held::Yes {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: a node role IAM holds is accepted, got {answer:?}"
                    );
                    assert_eq!(
                        answer.body["cluster"]["status"],
                        serde_json::json!("CREATING"),
                        "case {case:?}: an accepted create answers a CREATING cluster, got {}",
                        answer.text
                    );
                    assert_eq!(
                        answer.body["cluster"]["computeConfig"]["nodeRoleArn"],
                        serde_json::json!(node_role),
                        "case {case:?}: the create echoes the node role it was given, got {}",
                        answer.text
                    );
                    assert_eq!(
                        read.status, 200,
                        "case {case:?}: the created cluster reads back, got {read:?}"
                    );
                    assert_eq!(
                        read.body["cluster"]["computeConfig"]["nodeRoleArn"],
                        serde_json::json!(node_role),
                        "case {case:?}: the stored cluster carries that node role, got {}",
                        read.text
                    );
                    continue;
                }

                assert_node_role_refusal(case, &answer);
                // A refused create writes nothing, and the name it asked for is reported
                // as the absence it is.
                assert_eq!(
                    (read.status, read.error_type.as_deref()),
                    (404, Some("ResourceNotFoundException")),
                    "case {case:?}: a refused create must store no cluster, got {read:?}"
                );
                assert_eq!(
                    read.message(),
                    format!("No cluster found for name: {name}."),
                    "case {case:?}: expected the not-found sentence naming the cluster, got {}",
                    read.text
                );
            }

            // ---------------------------------------------------------------
            // The same rule on the UPDATE that enables the same compute capability:
            // a cluster created without Auto Mode, then asked to run it.
            // ---------------------------------------------------------------
            let host = "auto-mode-enabled-later";
            let created = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(cluster_body(host, &subnets)),
            );
            assert_eq!(
                created.status, 200,
                "setup: the cluster the update runs against must be created, got {created:?}"
            );
            // A cluster takes its configuration changes once the control plane is there,
            // so the update arm starts by LOOKING AGAIN until the cluster reports the
            // status the clock owes it rather than waiting a span out.
            let deadline = std::time::Instant::now() + ACTIVE_DEADLINE;
            loop {
                let read = eks(&router, &runtime, "GET", &format!("/clusters/{host}"), None);
                if read.body["cluster"]["status"] == serde_json::json!("ACTIVE") {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "setup: the cluster never reached ACTIVE, last read {read:?}"
                );
                std::thread::sleep(LOOK_INTERVAL);
            }
            for row in rows().iter().filter(|row| row.held != Held::Yes) {
                let case = row.case;
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    &format!("/clusters/{host}/update-config"),
                    Some(serde_json::json!({
                        "computeConfig": {
                            "enabled": true,
                            "nodePools": ["general-purpose"],
                            "nodeRoleArn": row_role_arn(row),
                        },
                        "kubernetesNetworkConfig": { "elasticLoadBalancing": { "enabled": true } },
                        "storageConfig": { "blockStorage": { "enabled": true } },
                    })),
                );
                assert_node_role_refusal(case, &answer);
            }
            let live = rows()
                .into_iter()
                .find(|row| row.held == Held::Yes)
                .unwrap_or_else(|| unreachable!("the table holds a live role"));
            let accepted = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{host}/update-config"),
                Some(serde_json::json!({
                    "computeConfig": {
                        "enabled": true,
                        "nodePools": ["general-purpose"],
                        "nodeRoleArn": row_role_arn(&live),
                    },
                    "kubernetesNetworkConfig": { "elasticLoadBalancing": { "enabled": true } },
                    "storageConfig": { "blockStorage": { "enabled": true } },
                })),
            );
            assert_eq!(
                accepted.status, 200,
                "case {:?}: the update naming a role IAM holds is accepted, got {accepted:?}",
                live.case
            );
        })
        .expect("spawn the suite's thread")
        .join()
        .expect("the suite runs to completion");
}
