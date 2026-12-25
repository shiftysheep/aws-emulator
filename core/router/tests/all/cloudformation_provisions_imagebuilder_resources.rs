// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the `AWS::ImageBuilder::*` estate deploys: the
//! component, the container recipe, the infrastructure configuration, the distribution
//! configuration and the image pipeline are each created in EC2 Image Builder's own control
//! plane, the stack publishes the ARNs that service minted, and deleting the stack takes every
//! one of them away.
//!
//! The rule under test: **a resource type Amazon Web Services publishes is one a template may
//! declare, and a declaration of it is deployed by calling the service that OWNS the type — so
//! what the stack publishes is what that service answered, and `Template format error:
//! Unrecognized resource types` is reserved for a type that genuinely is not a registered
//! resource type.** Two crates have to agree for that to hold (CloudFormation submits the
//! template and makes the calls, EC2 Image Builder serves them), so the suite lives here: a
//! crate-local test can only ever see one side of it.
//!
//! The rows of the deploy table differ along what the rule generalises over: the component
//! document the declaration carries (a build phase against a single test phase, which is what
//! decides the `Type` that service DERIVES), the semantic version each resource is created at,
//! whether the declarations carry the types' own `Tags` and the infrastructure configuration's
//! nested `Logging`, and the names the template asks the resources to be created under.
//!
//! The refusal row pins the other direction: a near miss of one of these type names is still
//! answered `Template format error: Unrecognized resource types: [<types>]`, so admitting the
//! five did not weaken the check to a shape test.
//!
//! Nothing here waits a fixed time for a stack: a deployment's transitions are clock-owed, so
//! every wait polls the condition it is waiting for until it holds or a generous deadline
//! passes ([`settled_stack`], [`poll_until`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stacks belong to.
const REGION: &str = "us-east-1";

/// How long a clock-owed transition is waited for before the wait is a failure: generously
/// more than the spans a stack owes, so a loaded host still reaches the condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for five types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The base image every recipe below builds from: an Image Builder MANAGED image, named by the
/// wildcard-version ARN a recipe's `parentImage` takes one by.
fn parent_image() -> String {
    format!("arn:aws:imagebuilder:{REGION}:aws:image/amazon-linux-2-x86/x.x.x")
}

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation submits the template, EC2 Image Builder
/// serves the creates, and IAM holds the instance profile the infrastructure configuration
/// names.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Read ONE EC2 Image Builder resource over that service's own restJson1 wire: its `Get…`,
/// with the ARN in the `@httpQuery` parameter that call binds it to.
async fn imagebuilder_get(
    router: &MultiServiceRouter,
    operation: &str,
    parameter: &str,
    arn: &str,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("/{operation}?{parameter}={}", form_encode(arn)))
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header("authorization", authorization("imagebuilder"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answer: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answer)
}

/// Look again until `condition` holds or [`SETTLE_DEADLINE`] passes.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F) -> String
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a stack status is one a deployment STOPS in.
fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Poll `DescribeStacks` until the stack rests in a terminal status, and answer that body.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    poll_until(case, "the stack to rest in a terminal status", || async {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        if status != 200 {
            return (false, format!("HTTP {status} from DescribeStacks: {body}"));
        }
        let settled = opt_element(&body, "StackStatus").is_some_and(|it| is_terminal(&it));
        (settled, body)
    })
    .await
}

/// Create a stack and wait for it to settle, answering the `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", template),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every AWS::ImageBuilder::* type \
         is one a template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the types to be recognised, got {body}"
    );
    settled_stack(router, case, stack_name).await
}

/// The output `key` the settled stack publishes.
fn published(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// What one row declares, and so what EC2 Image Builder has to report back.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    /// The component's document, which is what decides the `Type` that service derives.
    document: &'static str,
    /// The `Type` that service derives from that document.
    component_type: &'static str,
    /// The semantic version every resource of the estate is created at.
    version: &'static str,
    /// The names the declarations ask for, which each resource's ARN carries.
    component_name: &'static str,
    recipe_name: &'static str,
    infrastructure_name: &'static str,
    distribution_name: &'static str,
    pipeline_name: &'static str,
    /// Whether the declarations carry the types' own `Tags` and the nested `Logging`.
    tagged: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a build component, the estate tagged and logging configured",
            stack_name: "imagebuilder-estate-build",
            document: "name: install\nschemaVersion: 1.0\nphases:\n  - name: build\n    steps: []\n",
            component_type: "BUILD",
            version: "1.0.0",
            component_name: "install-packages",
            recipe_name: "app-container-recipe",
            infrastructure_name: "build-infrastructure",
            distribution_name: "app-publication",
            pipeline_name: "app-pipeline",
            tagged: true,
        },
        Row {
            case: "a test-only component at another version, no tags and no logging",
            stack_name: "imagebuilder-estate-test",
            document: "name: verify\nschemaVersion: 1.0\nphases:\n  - name: test\n    steps: []\n",
            component_type: "TEST",
            version: "2.13.7",
            component_name: "verify-image",
            recipe_name: "verified-container-recipe",
            infrastructure_name: "verification-infrastructure",
            distribution_name: "verified-publication",
            pipeline_name: "verified-pipeline",
            tagged: false,
        },
    ]
}

impl Row {
    /// The template this row submits: the IAM instance profile the build runs under, the five
    /// Image Builder resources, and the outputs that read each published ARN and name back.
    fn template(&self) -> String {
        let mut component = json!({
            "Name": self.component_name,
            "Platform": "Linux",
            "Version": self.version,
            "Data": self.document,
            "Description": "the component the recipe installs",
        });
        let mut infrastructure = json!({
            "Name": self.infrastructure_name,
            "InstanceProfileName": {"Ref": "BuilderProfile"},
            "InstanceTypes": ["t3.medium"],
            "TerminateInstanceOnFailure": true,
        });
        if self.tagged {
            for (resource, tags) in [(&mut component, "component"), (&mut infrastructure, "infra")]
            {
                resource.as_object_mut().expect("an object").insert(
                    "Tags".to_string(),
                    json!({"estate": "images", "part": tags}),
                );
            }
            infrastructure.as_object_mut().expect("an object").insert(
                "Logging".to_string(),
                json!({"S3Logs": {"S3BucketName": "build-logs", "S3KeyPrefix": "imagebuilder/"}}),
            );
        }
        json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "BuilderRole": {
                    "Type": "AWS::IAM::Role",
                    "Properties": {
                        "AssumeRolePolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Principal": {"Service": "ec2.amazonaws.com"},
                                "Action": "sts:AssumeRole"
                            }]
                        }
                    }
                },
                "BuilderProfile": {
                    "Type": "AWS::IAM::InstanceProfile",
                    "Properties": {"Roles": [{"Ref": "BuilderRole"}]}
                },
                "InstallComponent": {
                    "Type": "AWS::ImageBuilder::Component",
                    "Properties": component
                },
                "AppRecipe": {
                    "Type": "AWS::ImageBuilder::ContainerRecipe",
                    "Properties": {
                        "Name": self.recipe_name,
                        "Version": self.version,
                        "ContainerType": "DOCKER",
                        "ParentImage": parent_image(),
                        "DockerfileTemplateData": "FROM {{{ imagebuilder:parentImage }}}\n",
                        "Components": [
                            {"ComponentArn": {"Fn::GetAtt": ["InstallComponent", "Arn"]}}
                        ],
                        "TargetRepository": {
                            "Service": "ECR",
                            "RepositoryName": "app-images"
                        }
                    }
                },
                "BuildInfrastructure": {
                    "Type": "AWS::ImageBuilder::InfrastructureConfiguration",
                    "Properties": infrastructure
                },
                "Publication": {
                    "Type": "AWS::ImageBuilder::DistributionConfiguration",
                    "Properties": {
                        "Name": self.distribution_name,
                        "Distributions": [{
                            "Region": REGION,
                            "ContainerDistributionConfiguration": {
                                "TargetRepository": {
                                    "Service": "ECR",
                                    "RepositoryName": "app-images"
                                }
                            }
                        }]
                    }
                },
                "AppPipeline": {
                    "Type": "AWS::ImageBuilder::ImagePipeline",
                    "Properties": {
                        "Name": self.pipeline_name,
                        "ContainerRecipeArn": {"Fn::GetAtt": ["AppRecipe", "Arn"]},
                        "InfrastructureConfigurationArn": {
                            "Fn::GetAtt": ["BuildInfrastructure", "Arn"]
                        },
                        "DistributionConfigurationArn": {"Fn::GetAtt": ["Publication", "Arn"]},
                        "Status": "ENABLED"
                    }
                }
            },
            "Outputs": {
                "ComponentArn": {"Value": {"Ref": "InstallComponent"}},
                "ComponentType": {"Value": {"Fn::GetAtt": ["InstallComponent", "Type"]}},
                "RecipeArn": {"Value": {"Ref": "AppRecipe"}},
                "InfrastructureArn": {"Value": {"Ref": "BuildInfrastructure"}},
                "DistributionArn": {"Value": {"Ref": "Publication"}},
                "PipelineArn": {"Value": {"Ref": "AppPipeline"}}
            }
        })
        .to_string()
    }

    /// What each published ARN has to resolve to in EC2 Image Builder's own read: the output
    /// carrying it, the read it addresses, the parameter the ARN travels in, the member of the
    /// answer carrying the record, and the name the record has to report.
    fn reads(&self) -> Vec<(&'static str, &'static str, &'static str, &'static str, String)> {
        vec![
            (
                "ComponentArn",
                "GetComponent",
                "componentBuildVersionArn",
                "component",
                self.component_name.to_string(),
            ),
            (
                "RecipeArn",
                "GetContainerRecipe",
                "containerRecipeArn",
                "containerRecipe",
                self.recipe_name.to_string(),
            ),
            (
                "InfrastructureArn",
                "GetInfrastructureConfiguration",
                "infrastructureConfigurationArn",
                "infrastructureConfiguration",
                self.infrastructure_name.to_string(),
            ),
            (
                "DistributionArn",
                "GetDistributionConfiguration",
                "distributionConfigurationArn",
                "distributionConfiguration",
                self.distribution_name.to_string(),
            ),
            (
                "PipelineArn",
                "GetImagePipeline",
                "imagePipelineArn",
                "imagePipeline",
                self.pipeline_name.to_string(),
            ),
        ]
    }
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_resources_image_builder_minted() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &row.template()).await;
        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", row.stack_name)]).await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the estate to deploy, got {body} with events {events}"
        );

        for (output, operation, parameter, member, name) in row.reads() {
            let arn = published(case, &body, output);
            // Every one of these types publishes the ARN that service MINTED, which carries
            // the service's own namespace and the name the declaration asked for.
            assert!(
                arn.starts_with(&format!("arn:aws:imagebuilder:{REGION}:"))
                    && arn.contains(&format!("/{name}")),
                "case {case:?}: expected {output} to be the minted ARN of {name}, got {arn:?}"
            );
            // ...and the identifier the stack published is one the OWNING service resolves.
            let (status, answered) =
                imagebuilder_get(&router, operation, parameter, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected EC2 Image Builder to hold the {output} the stack \
                 published ({arn:?}), got {status} with {answered}"
            );
            let record = answered
                .get(member)
                .unwrap_or_else(|| panic!("case {case:?}: no {member} in {answered}"));
            assert_eq!(
                record.get("name").and_then(Value::as_str),
                Some(name.as_str()),
                "case {case:?}: expected {operation} to report the declared name, got {record}"
            );
            assert_eq!(
                record.get("arn").and_then(Value::as_str),
                Some(arn.as_str()),
                "case {case:?}: expected {operation} to report the published ARN, got {record}"
            );
        }

        // The component's `Type` is DERIVED from its document by the owning service, so the
        // attribute the stack publishes is that service's reading rather than a value the
        // template stated.
        assert_eq!(
            published(case, &body, "ComponentType"),
            row.component_type,
            "case {case:?}: expected the component type derived from the document, got {body}"
        );

        // The pipeline the stack created names the recipe, the infrastructure and the
        // distribution the stack created, so the ARNs the template resolved through
        // `Fn::GetAtt` reached that service as the identifiers it minted.
        let pipeline_arn = published(case, &body, "PipelineArn");
        let (_, answered) = imagebuilder_get(
            &router,
            "GetImagePipeline",
            "imagePipelineArn",
            &pipeline_arn,
        )
        .await;
        let pipeline = answered
            .get("imagePipeline")
            .unwrap_or_else(|| panic!("case {case:?}: no imagePipeline in {answered}"))
            .clone();
        for (member, output) in [
            ("containerRecipeArn", "RecipeArn"),
            ("infrastructureConfigurationArn", "InfrastructureArn"),
            ("distributionConfigurationArn", "DistributionArn"),
        ] {
            assert_eq!(
                pipeline.get(member).and_then(Value::as_str),
                Some(published(case, &body, output).as_str()),
                "case {case:?}: expected the pipeline's {member} to be the {output} the stack \
                 published, got {pipeline}"
            );
        }
    }
}

#[tokio::test]
async fn deleting_the_stack_takes_every_image_builder_resource_away() {
    let row = &rows()[0];
    let router = build_router();
    let case = "the estate is deleted with its stack";
    let body = create_and_settle(&router, case, row.stack_name, &row.template()).await;
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the estate to deploy, got {body}"
    );
    let published_arns: BTreeMap<&str, String> = row
        .reads()
        .iter()
        .map(|(output, _, _, _, _)| (*output, published(case, &body, output)))
        .collect();

    let (status, deleted) =
        cloudformation(&router, "DeleteStack", &[("StackName", row.stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleted}"
    );

    for (output, operation, parameter, _, _) in row.reads() {
        let arn = published_arns
            .get(output)
            .unwrap_or_else(|| panic!("case {case:?}: no {output} recorded"))
            .clone();
        let arn_for_poll = arn.clone();
        let router_ref = &router;
        poll_until(case, "the resource to be gone from EC2 Image Builder", || {
            let arn = arn_for_poll.clone();
            async move {
                let (status, answered) =
                    imagebuilder_get(router_ref, operation, parameter, &arn).await;
                (status == 404, format!("HTTP {status} with {answered}"))
            }
        })
        .await;
    }
}

#[tokio::test]
async fn a_near_miss_of_one_of_these_type_names_is_still_refused() {
    // The rows differ along HOW the spelling misses: an extra segment word, a dropped letter,
    // the wrong case, and a type of this namespace nothing publishes at all.
    let cases: &[(&str, &str)] = &[
        ("an extra word", "AWS::ImageBuilder::ComponentVersion"),
        ("a dropped letter", "AWS::ImageBuilder::Componen"),
        ("the namespace lower-cased", "AWS::imagebuilder::Component"),
        ("a resource the namespace has none of", "AWS::ImageBuilder::Fleet"),
    ];
    for (index, (case, spelled)) in cases.iter().enumerate() {
        let router = build_router();
        let template = json!({
            "Resources": {"Thing": {"Type": spelled, "Properties": {"Name": "a-thing"}}}
        })
        .to_string();
        let stack_name = format!("imagebuilder-near-miss-{index}");
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[("StackName", &stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a type CloudFormation does not know, got \
             {status} with {body}"
        );
        assert!(
            body.contains(&format!(
                "Template format error: Unrecognized resource types: [{spelled}]"
            )),
            "case {case:?}: expected the refusal to name {spelled}, got {body}"
        );
    }
}
