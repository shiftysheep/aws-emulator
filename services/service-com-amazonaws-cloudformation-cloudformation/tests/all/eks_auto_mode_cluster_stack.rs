// SPDX-License-Identifier: CC0-1.0

//! A stack that declares the IAM service role of an EKS Auto Mode cluster BESIDE the cluster
//! itself: the role's `ManagedPolicyArns` are AWS-published managed policies, the cluster's
//! `RoleArn` is that role's `Arn`, and the cluster carries the nested compute, network and
//! storage configurations Auto Mode is declared entirely through.
//!
//! RULE under test: **every resource a stack declares is created in the service that OWNS it
//! and read back from that service — so a role naming AWS-published managed policies is held
//! by IAM with exactly those policies attached, and a cluster naming that role is held by
//! Amazon EKS with the configuration the template declared — and a stack only reaches
//! `CREATE_COMPLETE` once every one of them is there; whenever a resource's create does NOT
//! succeed, the stack records exactly ONE `CREATE_FAILED` event for that logical resource,
//! carrying the handler reason envelope, so the cause of a failed deployment is always
//! readable per resource.**
//!
//! Why it matters: a client deploying an Auto Mode cluster declares the cluster role and the
//! cluster in one template, so a managed policy the account cannot resolve fails the ROLE and
//! takes the cluster with it. Without the per-resource event neither a human nor a deploy tool
//! can tell which resource failed or why — the stack only says it did not come up.
//!
//! The rows of the deploying half differ along what the rule generalises over: WHICH
//! AWS-published policies the role attaches (the five an Auto Mode cluster role carries, a
//! two-policy set for a cluster that manages its own node group, and a single policy) and
//! WHICH nested configurations the cluster declares beside them (the Auto Mode trio with no
//! node pool, the address family alone, and the trio explicitly switched off). The failing
//! half names a policy ARN no AWS-published policy answers to, which is the one thing about
//! the role that can fail while the template itself stays well formed.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_cluster_nested_configurations::eks;
use crate::harness::{
    create_stack, envelope_parts, is_a_request_id, member, reported_failures, router,
    settled_stack, settled_stack_status, stack_event_reasons, xml_texts, REGION,
};
use crate::stack_lifecycle::{iam, output_value};

/// The `StackStatus` a completed create reports, and the one a create whose resource could not
/// be made settles at once CloudFormation has rolled it back.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The resource status a resource whose create its provider could not carry out records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The `Cluster$status` Amazon EKS reports for a cluster that is up — one of the `ClusterStatus`
/// enum's values (`smithy_query(query="shape",shape="ClusterStatus")` on that service's model).
const ACTIVE: &str = "ACTIVE";

/// The logical ids the template below declares its resources under.
const VPC_ID: &str = "Net";
const SUBNET_IDS: [&str; 2] = ["SubnetA", "SubnetB"];
const ROLE_ID: &str = "ClusterRole";
const CLUSTER_ID: &str = "EksCluster";

/// The zones the subnets are created in: a control plane is placed across the zones of the
/// subnets its cluster names, so the template spreads them.
const ZONES: [&str; 2] = ["us-east-1a", "us-east-1b"];

/// The network the stacks create their cluster in, and a block Kubernetes services can be
/// assigned addresses from that does not overlap it.
const VPC_CIDR: &str = "10.92.0.0/16";
const SERVICE_CIDR: &str = "10.95.0.0/16";

/// The capability a template that creates an IAM identity has to be submitted with — the
/// `Capability` value `CreateStack` takes for a stack that declares one.
const CAPABILITY_IAM: &str = "CAPABILITY_IAM";

/// The ARN of one AWS-published managed policy, which is what `ManagedPolicyArns` takes: the
/// policies AWS itself publishes live at the `aws` account root of the partition.
fn published_policy(name: &str) -> String {
    format!("arn:aws:iam::aws:policy/{name}")
}

/// A template declaring, in one stack: the network the cluster sits in (one VPC and one subnet
/// per zone, each created in Amazon EC2 by the stack itself, so the subnet ids the cluster names
/// are ids that service assigned), the cluster's own IAM service role carrying `policies`, and
/// the cluster, whose `RoleArn` is that role's `Arn` and which carries `added` beside its
/// `ResourcesVpcConfig`.
///
/// Both names are CloudFormation's to compute, so the template publishes `Ref` for each rather
/// than stating one: what is read back is the role IAM really holds and the cluster Amazon EKS
/// really holds, under the ids the stack published.
fn auto_mode_template(policies: &[String], added: &Value) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        VPC_ID.to_string(),
        json!({ "Type": "AWS::EC2::VPC", "Properties": { "CidrBlock": VPC_CIDR } }),
    );
    for (index, subnet) in SUBNET_IDS.iter().enumerate() {
        resources.insert(
            (*subnet).to_string(),
            json!({
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": { "Ref": VPC_ID },
                    "CidrBlock": format!("10.92.{}.0/24", index + 1),
                    "AvailabilityZone": ZONES[index]
                }
            }),
        );
    }
    resources.insert(
        ROLE_ID.to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "eks.amazonaws.com" },
                        "Action": ["sts:AssumeRole", "sts:TagSession"]
                    }]
                },
                "ManagedPolicyArns": policies
            }
        }),
    );
    let mut properties = json!({
        "RoleArn": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
        "AccessConfig": { "AuthenticationMode": "API" },
        "ResourcesVpcConfig": {
            "SubnetIds": Value::Array(
                SUBNET_IDS.iter().map(|subnet| json!({ "Ref": subnet })).collect(),
            ),
            // The declaration reaches the API server over the private path only.
            "EndpointPublicAccess": false,
            "EndpointPrivateAccess": true
        }
    });
    for (property, value) in added.as_object().into_iter().flatten() {
        properties[property.as_str()] = value.clone();
    }
    resources.insert(
        CLUSTER_ID.to_string(),
        json!({ "Type": "AWS::EKS::Cluster", "Properties": properties }),
    );
    json!({
        "Resources": Value::Object(resources),
        "Outputs": {
            "ClusterName": { "Value": { "Ref": CLUSTER_ID } },
            "ClusterRoleName": { "Value": { "Ref": ROLE_ID } }
        }
    })
    .to_string()
}

/// `CreateStack` for a template that declares an IAM identity, which is what the capability is
/// acknowledged for.
async fn create_identity_stack(
    router: &MultiServiceRouter,
    name: &str,
    template: &str,
) -> (u16, String) {
    create_stack(
        router,
        name,
        template,
        &[member("Capabilities.member.1", CAPABILITY_IAM)],
    )
    .await
}

/// The managed policy ARNs IAM reports as attached to `role`, through IAM's own wire on the
/// same engine — the evidence the role the stack created really carries them.
async fn attached_policies(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
) -> Vec<String> {
    let (status, body) = iam(router, "ListAttachedRolePolicies", &[("RoleName", role)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListAttachedRolePolicies({role}) must answer 200, got {status} {body}"
    );
    let mut arns = xml_texts(&body, "PolicyArn");
    arns.sort();
    arns
}

/// How many `CREATE_FAILED` events a stack recorded for one logical resource: the rows a caller
/// diagnosing a failed deployment reads, and the ONE place the reason is published.
async fn create_failed_rows(
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> Vec<String> {
    reported_failures(router, REGION, stack)
        .await
        .into_iter()
        .filter(|(logical, status, _)| logical == logical_id && status == CREATE_FAILED)
        .map(|(_, _, reason)| reason)
        .collect()
}

/// One row the deployment SERVES: the AWS-published policies the role attaches, the
/// configurations the cluster adds, and what Amazon EKS must report for them as JSON pointers
/// into the cluster record.
struct Row {
    case: &'static str,
    stack: &'static str,
    policies: Vec<String>,
    added: Value,
    reported: Vec<(&'static str, Value)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The five policies AWS documents for the cluster role of an EKS Auto Mode cluster,
            // with the three capabilities Auto Mode runs on and no node pool named.
            case: "the Auto Mode cluster role's five policies with the compute, network and \
                   storage configurations",
            stack: "eks-auto-mode-role-and-cluster",
            policies: [
                "AmazonEKSClusterPolicy",
                "AmazonEKSComputePolicy",
                "AmazonEKSBlockStoragePolicyV2",
                "AmazonEKSLoadBalancingPolicy",
                "AmazonEKSNetworkingPolicy",
            ]
            .iter()
            .map(|name| published_policy(name))
            .collect(),
            added: json!({
                "ComputeConfig": { "Enabled": true, "NodePools": [] },
                "KubernetesNetworkConfig": {
                    "ElasticLoadBalancing": { "Enabled": true },
                    "IpFamily": "ipv4",
                    "ServiceIpv4Cidr": SERVICE_CIDR
                },
                "StorageConfig": { "BlockStorage": { "Enabled": true } }
            }),
            reported: vec![
                ("/computeConfig/enabled", json!(true)),
                ("/computeConfig/nodePools", json!([])),
                (
                    "/kubernetesNetworkConfig/elasticLoadBalancing/enabled",
                    json!(true),
                ),
                ("/kubernetesNetworkConfig/ipFamily", json!("ipv4")),
                (
                    "/kubernetesNetworkConfig/serviceIpv4Cidr",
                    json!(SERVICE_CIDR),
                ),
                ("/storageConfig/blockStorage/enabled", json!(true)),
            ],
        },
        Row {
            // Two published policies this issue did not cite, for a cluster whose networking is
            // the VPC resource controller's rather than Auto Mode's: the catalogue is what
            // resolves an ARN, not a list of the names one template happens to use.
            case: "two published policies the Auto Mode row does not name, with the address \
                   family alone",
            stack: "eks-vpc-resource-controller-role",
            policies: ["AmazonEKSClusterPolicy", "AmazonEKSVPCResourceController"]
                .iter()
                .map(|name| published_policy(name))
                .collect(),
            added: json!({ "KubernetesNetworkConfig": { "IpFamily": "ipv4" } }),
            reported: vec![("/kubernetesNetworkConfig/ipFamily", json!("ipv4"))],
        },
        Row {
            // One policy, and the three capabilities declared OFF — a value the template STATED
            // and not silence.
            case: "a single published policy with the three capabilities switched off",
            stack: "eks-auto-mode-off-role-and-cluster",
            policies: vec![published_policy("AmazonEKSClusterPolicy")],
            added: json!({
                "ComputeConfig": { "Enabled": false },
                "KubernetesNetworkConfig": { "ElasticLoadBalancing": { "Enabled": false } },
                "StorageConfig": { "BlockStorage": { "Enabled": false } }
            }),
            reported: vec![
                ("/computeConfig/enabled", json!(false)),
                (
                    "/kubernetesNetworkConfig/elasticLoadBalancing/enabled",
                    json!(false),
                ),
                ("/storageConfig/blockStorage/enabled", json!(false)),
            ],
        },
    ]
}

#[tokio::test]
async fn a_cluster_and_its_published_policy_role_deploy_in_one_stack() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let template = auto_mode_template(&row.policies, &row.added);
        let (status, created) = create_identity_stack(&router, row.stack, &template).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {created}"
        );
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the stack to deploy, got {reached} with failure reasons {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        let body = settled_stack(case, &router, REGION, row.stack).await;
        let role_name = output_value(&body, "ClusterRoleName")
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterRoleName output in {body}"));
        let mut expected_policies = row.policies.clone();
        expected_policies.sort();
        let attached = attached_policies(&router, case, &role_name).await;
        assert_eq!(
            attached, expected_policies,
            "case {case:?}: expected IAM to hold the role {role_name:?} with exactly the \
             declared policies {expected_policies:?}, got {attached:?}"
        );

        // The cluster the stack published, read through AMAZON EKS's own wire: what that
        // service reports is the evidence the role resolved and the configuration arrived.
        let cluster_name = output_value(&body, "ClusterName")
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterName output in {body}"));
        let (status, read) = eks(&router, "GET", &format!("/clusters/{cluster_name}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: Amazon EKS must hold the cluster {cluster_name:?} the stack \
             published, got {status} with body {read}"
        );
        let cluster = &read["cluster"];
        assert_eq!(
            cluster["status"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the cluster a completed stack published to be {ACTIVE}, got \
             {:?} in {read}",
            cluster["status"]
        );
        assert!(
            cluster["roleArn"]
                .as_str()
                .is_some_and(|arn| arn.ends_with(&format!("role/{role_name}"))),
            "case {case:?}: expected the cluster's roleArn to be the role {role_name:?} the \
             stack created, got {:?}",
            cluster["roleArn"]
        );
        for (pointer, expected) in [
            ("/resourcesVpcConfig/endpointPublicAccess", json!(false)),
            ("/resourcesVpcConfig/endpointPrivateAccess", json!(true)),
        ]
        .iter()
        .chain(row.reported.iter())
        {
            let actual = cluster.pointer(pointer).cloned();
            assert_eq!(
                actual.as_ref(),
                Some(expected),
                "case {case:?}: expected {pointer} to report {expected} on the cluster Amazon \
                 EKS holds, got {actual:?} in {read}"
            );
        }

        // A deployment that completed failed nothing, so there is no per-resource failure to
        // read either.
        let failed = create_failed_rows(&router, row.stack, CLUSTER_ID).await;
        assert!(
            failed.is_empty(),
            "case {case:?}: a completed stack records no {CREATE_FAILED} row, got {failed:?}"
        );
    }
}

#[tokio::test]
async fn a_role_naming_an_unpublished_policy_records_its_own_create_failed_reason() {
    // A managed policy ARN no AWS-published policy answers to: the role is what fails, and the
    // stack has to say so on the ROLE's own event rather than only reporting that it did not
    // come up.
    let case = "a cluster role naming a managed policy the account cannot resolve";
    let stack = "eks-auto-mode-unpublished-policy";
    let unpublished = published_policy("AmazonEKSNoSuchPublishedPolicy");
    let router = router();
    let template = auto_mode_template(
        &[
            published_policy("AmazonEKSClusterPolicy"),
            unpublished.clone(),
        ],
        &json!({
            "ComputeConfig": { "Enabled": true, "NodePools": [] },
            "StorageConfig": { "BlockStorage": { "Enabled": true } }
        }),
    );
    let (status, created) = create_identity_stack(&router, stack, &template).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — the declaration is one a template \
         may state — got {status} with body {created}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the unresolvable policy to roll the stack back, got {reached} \
         with failure reasons {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );

    // Exactly ONE CREATE_FAILED row for the resource that failed, carrying the handler reason
    // envelope — the only place the cause is readable.
    let rows = create_failed_rows(&router, stack, ROLE_ID).await;
    assert_eq!(
        rows.len(),
        1,
        "case {case:?}: expected one {CREATE_FAILED} row for {ROLE_ID}, got {rows:?}"
    );
    let (quoted, token, class) = envelope_parts(case, &rows[0]);
    assert!(
        quoted.contains(&unpublished),
        "case {case:?}: expected the reported message to name the policy {unpublished:?} the \
         declaration asked for, got {quoted:?}"
    );
    assert!(
        is_a_request_id(&token),
        "case {case:?}: expected the envelope's RequestToken to be a request id, got {token:?}"
    );
    assert!(
        !class.trim().is_empty(),
        "case {case:?}: expected the failure to be filed under a HandlerErrorCode, got \
         {:?}",
        rows[0]
    );

    // Nothing was created for the cluster the role could not serve.
    let (status, read) = eks(&router, "GET", "/clusters").await;
    assert_eq!(
        (status, read["clusters"].clone()),
        (200, json!([])),
        "case {case:?}: a rolled-back stack must leave Amazon EKS holding no cluster, got \
         {status} with body {read}"
    );
}
