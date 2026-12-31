// SPDX-License-Identifier: CC0-1.0

//! The Amazon EMR on EKS VIRTUAL CLUSTER a stack declares — `AWS::EMRContainers::VirtualCluster`
//! — read back through that service's own wire.
//!
//! RULE: a resource type Amazon Web Services publishes in the CloudFormation registry belongs to
//! the catalogue a submitted template is held to, so a body declaring it is ADMITTED and then
//! PROVISIONED through the owning service's own create — the identity the stack publishes being
//! the one that service assigned — and a declaration the owning service refuses fails the
//! RESOURCE and rolls the stack back, carrying that service's own refusal as the resource's
//! status reason. `Template format error: Unrecognized resource types: [<types>]` is reserved for
//! a type CloudFormation genuinely does not support, which no row here may ever see.
//!
//! For a virtual cluster that identity is the `id` `CreateVirtualCluster` mints
//! (`ResourceIdString`, `@pattern ^[0-9a-z]+$`), which is what `Ref`, the resource's
//! `PhysicalResourceId` and `Fn::GetAtt Id` all answer, with `Fn::GetAtt Arn` the ARN that
//! service built around it. The container cluster a virtual cluster registers a namespace of is
//! Amazon EKS', so a declaration naming one no Amazon EKS holds is EMR on EKS' own refusal.
//!
//! The rows differ along what the rule generalises over: whether the declaration claims a
//! Kubernetes namespace and which one, whether it carries the type's own `Tags`, what the virtual
//! cluster is NAMED, how many subnets the container cluster it names spans, and the template
//! spelling (JSON and YAML, the latter with the short-form intrinsic tags).
//!
//! Everything goes over the wire each service speaks through one router carrying both of them on
//! one engine, so what is asserted is what a client that deploys the template and then calls EMR
//! on EKS observes. Nothing here waits out a span: every wait polls the CONDITION until it holds
//! or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::is_recognized;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
};

use crate::eks_cluster_workload_provisioning::{network_resources, role_arn, subnet_refs};
use crate::harness::{
    call, create_stack, member, quoted_and_class, router_with_engine, settled_stack,
    settled_stack_status, stack_event_reasons, xml_text, REGION,
};
use crate::stack_lifecycle::output_value;

/// The type under test, as a template declares it.
const VIRTUAL_CLUSTER: &str = "AWS::EMRContainers::VirtualCluster";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The `StackStatus` a completed create reports, and the one a create that could not be completed
/// settles at once CloudFormation has rolled it back.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The name Amazon EMR on EKS' own SDK client reports the service under, which is what the
/// diagnostic a refused provider call carries states. Source: that model's `sdkId` (`EMR
/// containers`, `smithy_query(query="service_info")`) as its SDK client spells it.
const EMR_CONTAINERS_SDK_NAME: &str = "EmrContainers";

/// The modelled error `CreateVirtualCluster` refuses an invalid request with
/// (`smithy_query(query="operation", operation="CreateVirtualCluster")` on that service's model),
/// and the `HandlerErrorCode` CloudFormation files such a refusal under.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const INVALID_REQUEST: &str = "InvalidRequest";

/// The `VirtualClusterState` a created virtual cluster reports and the terminal state a deleted
/// one reaches (`smithy_query(query="shape", shape="VirtualClusterState")` on the EMR on EKS
/// model). Written out here rather than imported from the service crate, so a wrong constant in
/// the implementation cannot make this suite pass.
const RUNNING: &str = "RUNNING";
const TERMINATED: &str = "TERMINATED";

/// The logical id the templates below declare the virtual cluster under, and the one the
/// container cluster it names is declared under.
const VIRTUAL_CLUSTER_ID: &str = "VirtualCluster";
const CLUSTER_ID: &str = "Cluster";

/// How long a wait for a clock-owed condition runs before it is a failure: generously more than
/// the spans a stack and a virtual cluster owe, so a loaded host still reaches the condition.
const WAIT_DEADLINE: Duration = Duration::from_secs(120);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// CloudFormation and every service that OWNS a type the templates here declare, on ONE engine:
/// the shared harness's router — which carries Amazon EC2 and Amazon EKS — with Amazon EMR on EKS
/// registered beside them.
///
/// Shared with the suite that pins the other two `AWS::EMRContainers::*` types
/// (`emr_containers_estate_provisioning.rs`): one spelling of "CloudFormation beside the EMR on
/// EKS control plane, on one engine".
pub(crate) fn emulator() -> MultiServiceRouter {
    let (mut router, engine) = router_with_engine();
    router.register_service(
        service_com_amazonaws_emrcontainers_awschicagowebservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// One Amazon EMR on EKS call over the `restJson1` wire its model declares, on the method and URI
/// that operation's own `@http` binding names, signed for `emr-containers` — that model's own
/// `sigv4Name`.
///
/// Shared with `emr_containers_estate_provisioning.rs`, for the reason [`emulator`] is.
pub(crate) async fn emr_containers(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let host = format!("emr-containers.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/emr-containers/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed Amazon EMR on EKS request");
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

/// That service's own read of ONE virtual cluster, by the id it minted for it.
async fn describe_virtual_cluster(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    emr_containers(router, "GET", &format!("/virtualclusters/{id}"), None).await
}

/// The ids `ListVirtualClusters` reports for this account and Region, narrowed by `query` — the
/// `@httpQuery` parameters that read takes, with the leading `?` where a caller states any.
async fn listed_virtual_clusters_where(
    router: &MultiServiceRouter,
    case: &str,
    query: &str,
) -> Vec<String> {
    let (status, answered) =
        emr_containers(router, "GET", &format!("/virtualclusters{query}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListVirtualClusters, got {status} with {answered}"
    );
    answered["virtualClusters"]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .filter_map(|summary| summary["id"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The ids `ListVirtualClusters` reports for this account and Region, unnarrowed.
async fn listed_virtual_clusters(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    listed_virtual_clusters_where(router, case, "").await
}

/// Look again until `look` reports the condition holds or [`WAIT_DEADLINE`] passes, panicking with
/// `case` and whatever the last look saw.
///
/// What is being waited for is a CONDITION the clock makes true, never an elapsed time, so nothing
/// here sleeps for a span and then asserts. Shared with
/// `emr_containers_estate_provisioning.rs`, for the reason [`emulator`] is.
pub(crate) async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The container cluster half of a template: the network and the `AWS::EKS::Cluster` the virtual
/// cluster registers a namespace of, so the id its `ContainerProvider` names is one Amazon EKS
/// really holds rather than a value the template invented.
fn container_cluster_resources(subnet_count: usize) -> serde_json::Map<String, Value> {
    let mut resources = network_resources(subnet_count);
    resources.insert(
        CLUSTER_ID.to_string(),
        json!({
            "Type": "AWS::EKS::Cluster",
            "Properties": {
                "RoleArn": role_arn("eksClusterRole"),
                "ResourcesVpcConfig": { "SubnetIds": subnet_refs(subnet_count) }
            }
        }),
    );
    resources
}

/// The three outputs every row reads the virtual cluster's published values out of.
fn virtual_cluster_outputs() -> Value {
    json!({
        "VirtualClusterRef": { "Value": { "Ref": VIRTUAL_CLUSTER_ID } },
        "VirtualClusterId": { "Value": { "Fn::GetAtt": [VIRTUAL_CLUSTER_ID, "Id"] } },
        "VirtualClusterArn": { "Value": { "Fn::GetAtt": [VIRTUAL_CLUSTER_ID, "Arn"] } },
        "ClusterName": { "Value": { "Ref": CLUSTER_ID } }
    })
}

/// One row of the deploy table.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The `Name` the declaration states, which is what the virtual cluster is called.
    name: &'static str,
    /// The Kubernetes namespace the declaration claims, where it claims one.
    namespace: Option<&'static str>,
    /// The tags the declaration's own `Tags` asks for.
    tags: &'static [(&'static str, &'static str)],
}

/// A template declaring the container cluster and one virtual cluster registered against it, with
/// `properties` as that virtual cluster's own.
fn deploy_template(subnet_count: usize, properties: Value) -> String {
    let mut resources = container_cluster_resources(subnet_count);
    resources.insert(
        VIRTUAL_CLUSTER_ID.to_string(),
        json!({ "Type": VIRTUAL_CLUSTER, "Properties": properties }),
    );
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": virtual_cluster_outputs()
    })
    .to_string()
}

fn rows() -> Vec<Row> {
    vec![
        // A virtual cluster claiming NO Kubernetes namespace and carrying no tags of its own:
        // `ContainerProvider$info` is optional, so a declaration may state the provider's id and
        // type alone.
        Row {
            case: "a virtual cluster naming its container cluster and nothing else",
            stack_name: "emr-containers-minimal",
            name: "minimal-cluster",
            namespace: None,
            tags: &[],
            template: deploy_template(
                2,
                json!({
                    "Name": "minimal-cluster",
                    "ContainerProvider": {
                        "Id": { "Ref": CLUSTER_ID },
                        "Type": "EKS"
                    }
                }),
            ),
        },
        // The same type with a NAMESPACE claimed and the type's own `Tags` declared, on a
        // container cluster spread across three subnets. The namespace is one Kubernetes
        // creates WITH every cluster: EMR on EKS registers a namespace the container cluster
        // really holds, and the stack creates that cluster itself, so a row can claim no
        // namespace of its own making.
        Row {
            case: "a virtual cluster claiming a namespace and carrying its own tags",
            stack_name: "emr-containers-namespaced",
            name: "analytics.jobs_1",
            namespace: Some("default"),
            tags: &[("team", "analytics"), ("tier", "batch")],
            template: deploy_template(
                3,
                json!({
                    "Name": "analytics.jobs_1",
                    "ContainerProvider": {
                        "Id": { "Ref": CLUSTER_ID },
                        "Type": "EKS",
                        "Info": { "EksInfo": { "Namespace": "default" } }
                    },
                    "Tags": [
                        { "Key": "team", "Value": "analytics" },
                        { "Key": "tier", "Value": "batch" }
                    ]
                }),
            ),
        },
        // The YAML spelling, with the short-form intrinsic tags, ANOTHER namespace its
        // container cluster holds and a name carrying the other characters
        // `ResourceNameString` admits.
        Row {
            case: "a virtual cluster declared in YAML with the short-form intrinsics",
            stack_name: "emr-containers-yaml",
            name: "yaml/vc-2#a",
            namespace: Some("kube-system"),
            tags: &[("owner", "platform")],
            template: format!(
                "\
Resources:
  Net:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: 10.92.0.0/16
  SubnetA:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Net
      CidrBlock: 10.92.1.0/24
      AvailabilityZone: {REGION}a
  SubnetB:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Net
      CidrBlock: 10.92.2.0/24
      AvailabilityZone: {REGION}b
  {CLUSTER_ID}:
    Type: AWS::EKS::Cluster
    Properties:
      RoleArn: {role}
      ResourcesVpcConfig:
        SubnetIds:
          - !Ref SubnetA
          - !Ref SubnetB
  {VIRTUAL_CLUSTER_ID}:
    Type: {VIRTUAL_CLUSTER}
    Properties:
      Name: yaml/vc-2#a
      ContainerProvider:
        Id: !Ref {CLUSTER_ID}
        Type: EKS
        Info:
          EksInfo:
            Namespace: kube-system
      Tags:
        - Key: owner
          Value: platform
Outputs:
  VirtualClusterRef:
    Value: !Ref {VIRTUAL_CLUSTER_ID}
  VirtualClusterId:
    Value: !GetAtt {VIRTUAL_CLUSTER_ID}.Id
  VirtualClusterArn:
    Value: !GetAtt {VIRTUAL_CLUSTER_ID}.Arn
  ClusterName:
    Value: !Ref {CLUSTER_ID}
",
                role = role_arn("eksClusterRole")
            ),
        },
    ]
}

/// Deploy `template` as `stack_name`, assert it was ADMITTED and completed, and answer the
/// settled `DescribeStacks` body.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack(router, stack_name, template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — {VIRTUAL_CLUSTER} is a type a \
         template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the type to be recognised, got {body}"
    );
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    settled_stack(case, router, REGION, stack_name).await
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_virtual_cluster_emr_on_eks_minted() {
    for row in rows() {
        let router = emulator();
        let case = row.case;
        let body = deployed(&router, case, row.stack_name, &row.template).await;

        // Every published value is the one that service assigned, and `Ref` is its id.
        let published_ref = output_value(&body, "VirtualClusterRef")
            .unwrap_or_else(|| panic!("case {case:?}: no VirtualClusterRef output in {body}"));
        let published_id = output_value(&body, "VirtualClusterId")
            .unwrap_or_else(|| panic!("case {case:?}: no VirtualClusterId output in {body}"));
        let published_arn = output_value(&body, "VirtualClusterArn")
            .unwrap_or_else(|| panic!("case {case:?}: no VirtualClusterArn output in {body}"));
        assert_eq!(
            published_ref, published_id,
            "case {case:?}: expected Ref to return the virtual cluster id, got \
             {published_ref:?} beside {published_id:?}"
        );
        assert!(
            !published_id.is_empty()
                && published_id
                    .chars()
                    .all(|character| character.is_ascii_lowercase()
                        || character.is_ascii_digit()),
            "case {case:?}: expected an id inside the ResourceIdString pattern ^[0-9a-z]+$, got \
             {published_id:?}"
        );
        assert_eq!(
            published_arn,
            format!(
                "arn:aws:emr-containers:{REGION}:{}:/virtualclusters/{published_id}",
                engine::emulator_account_id()
            ),
            "case {case:?}: expected the ARN EMR on EKS builds around the id it minted"
        );

        // And it resolves THERE: that service's own read answers the virtual cluster the template
        // declared, against the container cluster Amazon EKS holds.
        let (status, answered) = describe_virtual_cluster(&router, &published_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected EMR on EKS to resolve the published identity \
             {published_id:?}, got {status} with {answered}"
        );
        let reported = &answered["virtualCluster"];
        let cluster_name = output_value(&body, "ClusterName")
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterName output in {body}"));
        assert_eq!(
            (
                reported["name"].as_str(),
                reported["arn"].as_str(),
                reported["state"].as_str(),
                reported["containerProvider"]["id"].as_str(),
                reported["containerProvider"]["type"].as_str(),
            ),
            (
                Some(row.name),
                Some(published_arn.as_str()),
                Some(RUNNING),
                Some(cluster_name.as_str()),
                Some("EKS"),
            ),
            "case {case:?}: expected the virtual cluster the template declared, got {answered}"
        );
        assert_eq!(
            reported["containerProvider"]["info"]["eksInfo"]["namespace"].as_str(),
            row.namespace,
            "case {case:?}: expected the declared Kubernetes namespace, got {answered}"
        );
        assert!(
            listed_virtual_clusters(&router, case)
                .await
                .contains(&published_id),
            "case {case:?}: expected ListVirtualClusters to report the virtual cluster the stack \
             created"
        );

        // The tags the declaration asked for are on the resource, beside the three
        // CloudFormation records for every resource it provisions.
        for (key, value) in row.tags {
            assert_eq!(
                reported["tags"][*key].as_str(),
                Some(*value),
                "case {case:?}: expected the declared tag {key:?}, got {answered}"
            );
        }
        assert_eq!(
            reported["tags"]["aws:cloudformation:logical-id"].as_str(),
            Some(VIRTUAL_CLUSTER_ID),
            "case {case:?}: expected the stack's own logical-id tag on the resource, got \
             {answered}"
        );
        assert_eq!(
            reported["tags"]["aws:cloudformation:stack-name"].as_str(),
            Some(row.stack_name),
            "case {case:?}: expected the stack's own stack-name tag on the resource, got \
             {answered}"
        );
    }
}

#[tokio::test]
async fn a_container_cluster_amazon_eks_does_not_hold_rolls_the_stack_back() {
    // The issue's own case, generalised: the template is ADMITTED and the stack is created — the
    // refusal belongs to the resource, not to the submit — and the container cluster names no
    // cluster Amazon EKS holds. The rows differ along the SHAPE of the absent id and whether the
    // declaration claims a namespace.
    for (case, container_cluster, namespace) in [
        (
            "an id nothing was ever created under",
            "eks-absent-cluster",
            None,
        ),
        (
            "an id whose spelling no cluster of this account carries",
            "Absent_Cluster-9",
            Some("emr-absent"),
        ),
    ] {
        let router = emulator();
        let stack_name = "emr-containers-absent-container-cluster";
        let mut provider = json!({ "Id": container_cluster, "Type": "EKS" });
        if let Some(namespace) = namespace {
            provider["Info"] = json!({ "EksInfo": { "Namespace": namespace } });
        }
        let template = json!({
            "Resources": {
                VIRTUAL_CLUSTER_ID: {
                    "Type": VIRTUAL_CLUSTER,
                    "Properties": { "Name": "orphan-cluster", "ContainerProvider": provider }
                }
            },
            "Outputs": {
                "VirtualClusterRef": { "Value": { "Ref": VIRTUAL_CLUSTER_ID } }
            }
        })
        .to_string();

        let (status, created) = create_stack(&router, stack_name, &template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — {VIRTUAL_CLUSTER} is a type a \
             template may declare — got {status} with body {created}"
        );
        assert!(
            xml_text(&created, "StackId").is_some_and(|stack_id| !stack_id.is_empty()),
            "case {case:?}: expected CreateStack to answer a StackId, got {created}"
        );
        assert!(
            !created.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {created}"
        );

        let body = settled_stack(case, &router, REGION, stack_name).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(ROLLBACK_COMPLETE),
            "case {case:?}: expected the failed create to be rolled back rather than publish an \
             id EMR on EKS never minted, got {body}"
        );
        assert!(
            output_value(&body, "VirtualClusterRef").is_none(),
            "case {case:?}: expected no output for a resource nothing created, got {body}"
        );

        // The resource's own status reason is the OWNING service's refusal, naming the container
        // cluster the declaration asked for — never a template-format error.
        let reasons = stack_event_reasons(&router, REGION, stack_name).await;
        assert!(
            reasons
                .iter()
                .all(|reason| !reason.contains(UNRECOGNIZED_TYPES)),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {reasons:?}"
        );
        let refusal = reasons
            .iter()
            .find(|reason| reason.contains(&format!("Cluster {container_cluster} not found")))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected EMR on EKS' own refusal for a container cluster \
                     Amazon EKS holds nothing for, got {reasons:?}"
                )
            });
        let (quoted, class) = quoted_and_class(case, refusal);
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the refusal to be classified as an invalid request, got \
             {refusal:?}"
        );
        // The provider reports the owning service's own sentence — fixed text around the
        // container cluster the declaration named — followed by the diagnostic that service's SDK
        // appends: its own name for the service, the status it answered, the code it refused with
        // and the proxy the call was made through.
        let opens = format!(
            "Cluster {container_cluster} not found (Service: {EMR_CONTAINERS_SDK_NAME}; Status \
             Code: 400; Error Code: {VALIDATION_EXCEPTION}; Request ID: "
        );
        assert!(
            quoted.starts_with(&opens) && quoted.ends_with("; Proxy: null)"),
            "case {case:?}: expected {opens:?} followed by the call's id and the proxy, got \
             {quoted:?}"
        );

        // And nothing was created: that service holds no virtual cluster at all.
        assert!(
            listed_virtual_clusters(&router, case).await.is_empty(),
            "case {case:?}: expected EMR on EKS to hold no virtual cluster"
        );
    }
}

#[tokio::test]
async fn deleting_the_stack_tears_the_virtual_cluster_down() {
    let router = emulator();
    let case = "a virtual cluster deleted with its stack";
    let stack_name = "emr-containers-deleted";
    let template = deploy_template(
        2,
        json!({
            "Name": "deleted-cluster",
            "ContainerProvider": {
                "Id": { "Ref": CLUSTER_ID },
                "Type": "EKS",
                "Info": { "EksInfo": { "Namespace": "kube-public" } }
            }
        }),
    );

    let body = deployed(&router, case, stack_name, &template).await;
    let published_id = output_value(&body, "VirtualClusterId")
        .unwrap_or_else(|| panic!("case {case:?}: no VirtualClusterId output in {body}"));
    assert!(
        listed_virtual_clusters(&router, case)
            .await
            .contains(&published_id),
        "case {case:?}: expected the stack to have created the virtual cluster"
    );

    let (status, deleted) = call(&router, "DeleteStack", &[member("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    // The teardown is asynchronous on both sides, so the wait is on the CONDITION: that service
    // reporting the virtual cluster in the terminal state of a deleted one.
    poll_until(case, "EMR on EKS to finish tearing the cluster down", || {
        let router = &router;
        let published_id = published_id.clone();
        async move {
            let (status, answered) = describe_virtual_cluster(router, &published_id).await;
            let state = answered["virtualCluster"]["state"].as_str().unwrap_or("");
            (
                status != 200 || state == TERMINATED,
                format!("HTTP {status} with {answered}"),
            )
        }
    })
    .await;
    // EMR on EKS keeps a torn-down virtual cluster as a `TERMINATED` record of its own, so what
    // the account no longer has is a RUNNING one: the listing narrowed to that state is where a
    // client sees the registration gone.
    assert!(
        !listed_virtual_clusters_where(&router, case, "?states=RUNNING")
            .await
            .contains(&published_id),
        "case {case:?}: expected the running virtual clusters to no longer carry the torn-down \
         registration"
    );
}

/// The catalogue entries the admission above rests on: a type a template may declare, whose
/// published return values, primary identifier and create-only properties are the ones its own
/// "Return values" section and the owning API state.
#[test]
fn the_type_is_catalogued_with_the_values_it_publishes() {
    assert!(
        is_recognized(VIRTUAL_CLUSTER),
        "case {VIRTUAL_CLUSTER:?}: expected the catalogue of recognised types to carry it"
    );
    assert_eq!(
        published_attribute_names(VIRTUAL_CLUSTER),
        &["Arn", "Id"],
        "case {VIRTUAL_CLUSTER:?}: expected the two values its Return values section names, got \
         {:?}",
        published_attribute_names(VIRTUAL_CLUSTER)
    );
    assert!(
        identity_is_service_assigned(VIRTUAL_CLUSTER),
        "case {VIRTUAL_CLUSTER:?}: expected the identity to be the one EMR on EKS mints"
    );
    // `UpdateVirtualCluster` takes only a virtual cluster's scheduler configuration, so every
    // property of the type that reaches the create is fixed once it exists.
    assert_eq!(
        replacement_properties(VIRTUAL_CLUSTER),
        &["ContainerProvider", "Name", "SecurityConfigurationId"],
        "case {VIRTUAL_CLUSTER:?}: expected every create-only property of the type, got {:?}",
        replacement_properties(VIRTUAL_CLUSTER)
    );
}
