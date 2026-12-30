// SPDX-License-Identifier: CC0-1.0

//! The NESTED configurations an `AWS::EKS::Cluster` declares — the EKS Auto Mode compute,
//! block storage and load balancing capabilities, the hybrid remote node and pod networks,
//! and the Outpost a local control plane sits on — read back through AMAZON EKS's own wire,
//! end to end through the one router `harness.rs` builds.
//!
//! RULE under test: **a property a resource type publishes reaches the owning service's own
//! create under the member that service's model spells for it, whatever depth the property
//! nests at — so a declaration the owning service serves is CREATED with the configuration it
//! asked for and that service reports it back, and only a property the owning API has no
//! member for is refused.** A configuration that service will not serve fails the resource
//! with THAT service's own sentence, relayed through the provider's SDK diagnostic, rather
//! than with a refusal the provider worded itself.
//!
//! Why it matters: an EKS Auto Mode cluster is declared entirely through these nested
//! configurations, so a provider that refuses one cannot deploy the configuration at all — a
//! client reads its own template being rejected where AWS deploys it, and the round trip of
//! the compute, network and storage configuration is never exercised. A provider that instead
//! DROPPED the property would be worse still: the stack would report a cluster that is not
//! the one the template declared.
//!
//! The rows differ along what the rule generalises over: WHICH nested configuration the
//! declaration carries and how deep it nests — the Auto Mode trio with no node pools, the
//! same trio with a node role and a pool, the trio explicitly disabled, and the two hybrid
//! network lists — plus the combinations Amazon EKS refuses, whose sentences are the
//! constants that service's own crate words them with: a node role named with no pool, and
//! the Outpost placement of a local control plane over Region subnets, whose refusal names
//! the Outpost the declaration asked for. Every expected value is computed from what the row
//! declares.

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::AUTO_MODE_NODE_POOLS_REQUIRED;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, failed_resource_reason, member,
    quoted_and_class, router, settled_stack, settled_stack_status, stack_event_reasons, REGION,
};
use crate::stack_lifecycle::{iam, output_value};

/// The SDK's own name for Amazon EKS, as the exception its SDK raises states it.
const EKS_SERVICE: &str = "Eks";

/// The status Amazon EKS answers a request it refuses with — the `httpError` of the
/// `InvalidParameterException` its `CreateCluster` models.
const REFUSED_STATUS: u16 = 400;

/// The `HandlerErrorCode` a refusal of the REQUEST is filed under, one of the model's own
/// `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The `StackStatus` a completed create reports, and the one a create that could not be
/// completed settles at once CloudFormation has rolled it back.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The resource status a resource whose create its provider could not carry out records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The logical ids the templates below declare their resources under.
const VPC_ID: &str = "Net";
const SUBNET_IDS: [&str; 2] = ["SubnetA", "SubnetB"];
const CLUSTER_ID: &str = "EksCluster";

/// The zones the subnets are created in: a control plane is placed across the zones of the
/// subnets its cluster names, so a two-subnet row spreads them.
const ZONES: [&str; 2] = ["us-east-1a", "us-east-1b"];

/// The network the stacks create their cluster in, and a block Kubernetes services can be
/// assigned addresses from that does not overlap it.
const VPC_CIDR: &str = "10.92.0.0/16";
const SERVICE_CIDR: &str = "10.95.0.0/16";

/// The name of the role an Auto Mode declaration names as its `NodeRoleArn`.
const NODE_ROLE_NAME: &str = "eksNodeRole";

/// One Amazon EKS call over the `restJson1` wire its model declares, on the method and URI
/// that operation's own `@http` binding names, signed for `eks` — that model's own
/// `sigv4Name` — in the Region the stacks deploy in.
pub(crate) async fn eks(router: &MultiServiceRouter, method: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://eks.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("eks.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/eks/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from_static(b""))
        .expect("a well-formed Amazon EKS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A role ARN of the account this emulator serves, which is what a cluster's `RoleArn` and
/// its Auto Mode `NodeRoleArn` are.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// A template declaring the network a cluster sits in — one VPC and one subnet per zone, each
/// created in Amazon EC2 by the stack itself, so the subnet ids the cluster names are ids
/// that service assigned — and the cluster, carrying `added` beside its `ResourcesVpcConfig`.
///
/// The cluster's name is CloudFormation's to compute, so the template publishes `Ref` for it
/// rather than stating one: what is read back is the cluster that service really holds under
/// the id the stack published.
fn cluster_template(subnet_count: usize, added: &Value) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        VPC_ID.to_string(),
        json!({
            "Type": "AWS::EC2::VPC",
            "Properties": { "CidrBlock": VPC_CIDR }
        }),
    );
    for index in 0..subnet_count {
        resources.insert(
            SUBNET_IDS[index].to_string(),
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
    let mut properties = json!({
        "RoleArn": role_arn("eksClusterRole"),
        "AccessConfig": { "AuthenticationMode": "API" },
        "ResourcesVpcConfig": {
            "SubnetIds": Value::Array(
                (0..subnet_count)
                    .map(|index| json!({ "Ref": SUBNET_IDS[index] }))
                    .collect(),
            ),
            // The declaration reaches the API server over the private path only, which is
            // one of the configurations a declaration may state.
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
        "Outputs": { "ClusterName": { "Value": { "Ref": CLUSTER_ID } } }
    })
    .to_string()
}

/// One row the owning service SERVES: the configurations the declaration adds, how many
/// subnets it names, and the values `DescribeCluster` must report for them, each as a JSON
/// pointer into the cluster record.
struct Row {
    case: &'static str,
    stack: &'static str,
    subnet_count: usize,
    added: Value,
    reported: Vec<(&'static str, Value)>,
}

fn rows() -> Vec<Row> {
    let node_role = role_arn(NODE_ROLE_NAME);
    vec![
        Row {
            case: "the three EKS Auto Mode capabilities on, naming no node pool",
            stack: "eks-auto-mode-on",
            subnet_count: 2,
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
            case: "the same three capabilities with a node role and the pool it runs",
            stack: "eks-auto-mode-pools",
            subnet_count: 2,
            added: json!({
                "ComputeConfig": {
                    "Enabled": true,
                    "NodePools": ["general-purpose", "system"],
                    "NodeRoleArn": node_role
                },
                "KubernetesNetworkConfig": { "ElasticLoadBalancing": { "Enabled": true } },
                "StorageConfig": { "BlockStorage": { "Enabled": true } }
            }),
            reported: vec![
                ("/computeConfig/enabled", json!(true)),
                (
                    "/computeConfig/nodePools",
                    json!(["general-purpose", "system"]),
                ),
                ("/computeConfig/nodeRoleArn", json!(node_role)),
                (
                    "/kubernetesNetworkConfig/elasticLoadBalancing/enabled",
                    json!(true),
                ),
                ("/storageConfig/blockStorage/enabled", json!(true)),
            ],
        },
        Row {
            case: "the three capabilities declared OFF, which is a value and not silence",
            stack: "eks-auto-mode-off",
            subnet_count: 2,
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
        Row {
            case: "the hybrid remote node and pod networks, two LISTS of networks",
            stack: "eks-remote-networks",
            subnet_count: 2,
            added: json!({
                "RemoteNetworkConfig": {
                    "RemoteNodeNetworks": [{ "Cidrs": ["10.80.0.0/16"] }],
                    "RemotePodNetworks": [{ "Cidrs": ["10.81.0.0/16"] }]
                }
            }),
            reported: vec![
                (
                    "/remoteNetworkConfig/remoteNodeNetworks/0/cidrs/0",
                    json!("10.80.0.0/16"),
                ),
                (
                    "/remoteNetworkConfig/remotePodNetworks/0/cidrs/0",
                    json!("10.81.0.0/16"),
                ),
            ],
        },
    ]
}

/// Create in IAM the role an Auto Mode declaration names as its `NodeRoleArn`, through IAM's
/// own wire on the same engine.
///
/// Amazon EKS resolves that member against IAM — it is the role it assigns to the instances it
/// runs the cluster's node pools on — so a declaration naming a role the account does not hold
/// is refused by that service. A row asserting that a declared configuration DEPLOYS therefore
/// has to name a role IAM really holds, exactly as a client deploying this template does.
async fn node_role_in_iam(router: &MultiServiceRouter, name: &str) {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ec2.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name),
            ("AssumeRolePolicyDocument", document.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole({name}) must answer 200, got {status} {created}"
    );
}

#[tokio::test]
async fn a_declared_nested_configuration_reaches_the_cluster_amazon_eks_creates() {
    for row in rows() {
        let case = row.case;
        let router = router();
        node_role_in_iam(&router, NODE_ROLE_NAME).await;
        let template = cluster_template(row.subnet_count, &row.added);
        let (status, created) = create_stack(&router, row.stack, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {created}"
        );
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            reached, CREATE_COMPLETE,
            "case {case:?}: expected the declared configuration to deploy, got {reached} with \
             failure reasons {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // The cluster the stack published, read through AMAZON EKS's own wire: what that
        // service reports is the evidence the configuration reached it.
        let body = settled_stack(case, &router, REGION, row.stack).await;
        let cluster_name = output_value(&body, "ClusterName")
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterName output in {body}"));
        let (status, read) = eks(&router, "GET", &format!("/clusters/{cluster_name}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: Amazon EKS must hold the cluster {cluster_name:?} the stack \
             published, got {status} with body {read}"
        );
        for (pointer, expected) in &row.reported {
            let actual = read["cluster"].pointer(pointer).cloned();
            assert_eq!(
                actual.as_ref(),
                Some(expected),
                "case {case:?}: expected {pointer} to report {expected} on the cluster Amazon \
                 EKS holds, got {actual:?} in {read}"
            );
        }
    }
}

#[tokio::test]
async fn a_configuration_amazon_eks_refuses_fails_the_resource_with_that_services_sentence() {
    // The one combination of the compute capability Amazon EKS does not serve: the node role
    // its instances run as, named with no pool for them to run in. The provider is not what
    // judges it — the sentence is that service's own.
    let case = "a node role named with an empty node pool list";
    let stack = "eks-auto-mode-role-without-pools";
    let router = router();
    let template = cluster_template(
        2,
        &json!({
            "ComputeConfig": {
                "Enabled": true,
                "NodePools": [],
                "NodeRoleArn": role_arn("eksNodeRole")
            },
            "KubernetesNetworkConfig": { "ElasticLoadBalancing": { "Enabled": true } },
            "StorageConfig": { "BlockStorage": { "Enabled": true } }
        }),
    );
    let (status, created) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — the declaration is one a template \
         may state — got {status} with body {created}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the refused create to roll back, got {reached} with failure \
         reasons {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );

    let reason =
        failed_resource_reason(case, &router, REGION, stack, CLUSTER_ID, CREATE_FAILED).await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert!(
        quoted.starts_with(AUTO_MODE_NODE_POOLS_REQUIRED),
        "case {case:?}: expected Amazon EKS's own sentence {AUTO_MODE_NODE_POOLS_REQUIRED:?} \
         ahead of the diagnostic, got {quoted:?}"
    );
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, EKS_SERVICE, REFUSED_STATUS);
}

#[tokio::test]
async fn an_outpost_local_control_plane_reaches_the_create_and_is_judged_by_that_service() {
    // The Outpost a local control plane sits on, declared over the Region subnets the stack
    // itself created. The property reaches Amazon EKS's create — the refusal NAMES the Outpost
    // the declaration asked for, which is the evidence it arrived under the member that
    // service's model spells for it — and that service is what judges the placement: a local
    // cluster's subnets are the Outpost's own, so Region subnets are refused with that
    // service's own sentence rather than with one the provider worded.
    let case = "an Outpost local control plane over the stack's Region subnets";
    let stack = "eks-outpost-local";
    let outpost = "arn:aws:outposts:us-east-1:000000000000:outpost/op-1234";
    let router = router();
    let template = cluster_template(
        1,
        &json!({
            "OutpostConfig": {
                "OutpostArns": [outpost],
                "ControlPlaneInstanceType": "m5.large",
                "ControlPlanePlacement": { "GroupName": "control-plane-group" }
            }
        }),
    );
    let (status, created) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — the declaration is one a template \
         may state — got {status} with body {created}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the refused create to roll back, got {reached} with failure \
         reasons {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );

    let reason =
        failed_resource_reason(case, &router, REGION, stack, CLUSTER_ID, CREATE_FAILED).await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert!(
        quoted.contains(outpost),
        "case {case:?}: expected Amazon EKS's own sentence to name the Outpost {outpost:?} the \
         declaration asked for, got {quoted:?}"
    );
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, EKS_SERVICE, REFUSED_STATUS);
}

#[tokio::test]
async fn a_cluster_property_no_arm_maps_is_refused_rather_than_dropped() {
    // A property the type does not publish stands for one added to it later: the provider
    // refuses it rather than creating a cluster without what the declaration asked for, so a
    // property that is not mapped can never be silently dropped.
    //
    // The create turns the PRE-DEPLOYMENT validations off, because CloudFormation's own
    // schema validation already refuses a member the type's schema states no property for
    // before anything is provisioned
    // (`state::property_validation::declared_properties` holds this type's property set):
    // "set to true to disable pre-deployment validations", which "deploys the declaration as
    // written and the same problem surfaces where the resource is really created" — which is
    // the provider refusal this case is about.
    let case = "a cluster property the provider maps onto no member of the create";
    let stack = "eks-unmapped-property";
    let router = router();
    let template = cluster_template(2, &json!({ "NotAPublishedProperty": { "Enabled": true } }));
    let (status, created) = create_stack(
        &router,
        stack,
        &template,
        &[member("DisableValidation", "true")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {created}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the unmapped property to fail the resource, got {reached} \
         with failure reasons {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );
    let reason =
        failed_resource_reason(case, &router, REGION, stack, CLUSTER_ID, CREATE_FAILED).await;
    assert!(
        reason.contains("NotAPublishedProperty"),
        "case {case:?}: expected the reason to name the property no arm maps, got {reason:?}"
    );
    // Nothing was created for the resource the provider refused.
    let (status, read) = eks(&router, "GET", "/clusters").await;
    assert_eq!(
        (status, read["clusters"].clone()),
        (200, json!([])),
        "case {case:?}: a refused declaration must leave Amazon EKS holding no cluster, got \
         {status} with body {read}"
    );
}
