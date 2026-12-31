// SPDX-License-Identifier: CC0-1.0

//! The CI/CD ESTATE one stack declares — an artifact bucket CloudFormation itself has to name,
//! the two service roles whose inline policies are built from that bucket's `Arn`, the
//! CodeBuild project, the CodePipeline pipeline that invokes it and the image repository the
//! estate publishes to — created in the services that OWN those types, and the pipeline so
//! deployed really running.
//!
//! RULE under test: every resource a template declares is created through the API of the
//! service that owns its type, a declaration carrying no `Properties` member at all being the
//! minimal legal form of one whose properties are all optional — CloudFormation mints the
//! physical name such a resource is created under — so a stack declaring the whole estate
//! settles `CREATE_COMPLETE` and the identities it publishes (its `PhysicalResourceId`s, the
//! `Outputs` evaluated over them, and the ARNs an inline policy resolved `Fn::GetAtt
//! <Bucket>.Arn` into) address resources those services really hold.
//!
//! Read FORWARD, the same estate states the other half: the pipeline a stack deployed performs
//! its declared actions, so its `CodeBuild` action starts a build of the project the SAME stack
//! created and reports that build as the action's external execution — on a build that failed
//! as on one that succeeded — which is what `ListActionExecutions` publishes for the stage and
//! action the execution ran.
//!
//! The rows differ along what the rules generalise over: whether each resource's name is
//! declared or left to CloudFormation, the form the artifact bucket's declaration takes (no
//! `Properties` member, an empty one, a declared `BucketName`), which intrinsic the roles'
//! policies reach the bucket's ARN through (`Fn::Join`, `Fn::Sub`), the Region the stack is
//! deployed in, whether the estate carries an image repository, and — for the run — whether the
//! project's buildspec is one the build environment can carry out.
//!
//! CodeBuild is mounted by THIS suite's own router beside the services the shared harness
//! mounts, the shape `codebuild_report_group_provisioning.rs` uses: the estate's project is
//! created there and its builds run there. Nothing here sleeps for a stack, an execution or a
//! build: every wait polls the reporting operation until the CONDITION holds.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, physical_resource_id_in, reported_failures, settled_stack, xml_text,
    xml_texts, AMBIENT_ACCESS_KEY_ID,
};
use crate::iam_identity_resources::xml_policy_document;
use crate::stack_lifecycle::{acknowledging_iam, iam};
use crate::stack_resource_provisioning::s3_in;

/// The logical ids every template of this suite declares its resources under.
const BUCKET_ID: &str = "ArtifactBucket";
const BUILD_ROLE_ID: &str = "BuildRole";
const PIPELINE_ROLE_ID: &str = "PipelineRole";
const PROJECT_ID: &str = "BuildProject";
const PIPELINE_ID: &str = "Pipeline";
const REPOSITORY_ID: &str = "ImageRepository";

/// The one inline policy each role of the estate carries.
const POLICY_NAME: &str = "estate-permissions";

/// The object key the pipeline's source action reads, which the suite stages before it starts
/// an execution.
const SOURCE_KEY: &str = "bundle/source.zip";

/// The one file the staged source archive carries, and the bytes it holds.
const SOURCE_ENTRY: &str = "input.txt";
const SOURCE_BYTES: &[u8] = b"ci-estate-marker";

/// The `X-Amz-Target` prefixes the three JSON services' own OPERATIONS.md record.
const CODEPIPELINE_TARGET: &str = "CodePipeline_20150709";
const CODEBUILD_TARGET: &str = "CodeBuild_20161006";
const ECR_TARGET: &str = "AmazonEC2ContainerRegistry_V20150921";

/// The build environment an estate's project declares, as `ProjectEnvironment` spells it.
const BUILD_IMAGE: &str = "aws/codebuild/standard:7.0";

/// The actions AWS documents a build's service role needs to read a pipeline's artifacts out of
/// the artifact store and put its own back (CodePipeline User Guide, the CodeBuild
/// service-role policy) — the pipeline's own role takes them over the same objects.
const ARTIFACT_ACTIONS: [&str; 3] = ["s3:GetObject", "s3:GetObjectVersion", "s3:PutObject"];

/// The actions AWS documents a role needs to deliver a build's own output to CloudWatch Logs
/// (CodeBuild User Guide, the build's log-delivery permissions).
const LOG_ACTIONS: [&str; 3] = [
    "logs:CreateLogGroup",
    "logs:CreateLogStream",
    "logs:PutLogEvents",
];

/// The actions a pipeline's own role takes to perform a `CodeBuild` action (CodePipeline User
/// Guide, the CodePipeline service-role policy).
const BUILD_ACTIONS: [&str; 2] = ["codebuild:StartBuild", "codebuild:BatchGetBuilds"];

/// The `PipelineExecutionStatus` values an execution never leaves.
const TERMINAL: [&str; 5] = [
    "Succeeded",
    "Failed",
    "Stopped",
    "Superseded",
    "Cancelled",
];

/// How long a wait for an execution or a build to settle may take before the suite calls it
/// stalled. Generous on purpose: the wait ends on the CONDITION, and the deadline is only there
/// so something that never settles fails the test instead of hanging it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look at a clock-owed condition waits before the next.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The harness's own services plus CodeBuild, all on ONE engine the way `core/router` mounts
/// them: the estate's project is created in CodeBuild and its builds run there.
fn estate_router() -> MultiServiceRouter {
    let (mut router, engine) = crate::harness::router_with_engine();
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// One awsJson1_1 call to the service `signing_name` claims, signed for `region` — the
/// credential scope is what routes it and what the service reads its Region from.
async fn json_call(
    router: &MultiServiceRouter,
    region: &str,
    signing_name: &str,
    target: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/\
                 {signing_name}/aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One CodePipeline operation that has to succeed.
async fn codepipeline_ok(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answer) = json_call(
        router,
        region,
        "codepipeline",
        CODEPIPELINE_TARGET,
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: codepipeline {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CodeBuild operation that has to succeed.
async fn codebuild_ok(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answer) =
        json_call(router, region, "codebuild", CODEBUILD_TARGET, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: codebuild {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One Amazon ECR operation that has to succeed.
async fn ecr_ok(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answer) = json_call(router, region, "ecr", ECR_TARGET, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ecr {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// How the artifact bucket's own declaration is spelled.
#[derive(Clone, Copy, Debug)]
enum BucketForm {
    /// `{"Type": "AWS::S3::Bucket"}` — no `Properties` member at all, which is legal for a type
    /// whose every property is optional and leaves the whole configuration, the name included,
    /// to CloudFormation.
    NoProperties,
    /// The same declaration with an EMPTY properties block.
    EmptyProperties,
    /// A declared `BucketName`, which is the name the bucket is created under.
    Named(&'static str),
}

/// Which intrinsic a role's inline policy reaches the artifact bucket's objects through.
#[derive(Clone, Copy, Debug)]
enum ArnIntrinsic {
    /// `{"Fn::Join": ["", [{"Fn::GetAtt": [<bucket>, "Arn"]}, "/*"]]}`.
    Join,
    /// `{"Fn::Sub": "${<bucket>.Arn}/*"}`, whose dotted reference reads the same attribute.
    Sub,
}

/// The estate one row deploys, as its template declares it.
#[derive(Clone, Copy, Debug)]
struct Estate {
    bucket: BucketForm,
    intrinsic: ArnIntrinsic,
    build_role_name: Option<&'static str>,
    pipeline_role_name: Option<&'static str>,
    project_name: Option<&'static str>,
    pipeline_name: Option<&'static str>,
    repository_name: Option<&'static str>,
    buildspec: &'static str,
}

/// A buildspec whose every command the build environment can carry out, and whose `artifacts`
/// section names the file those commands produced.
const RUNNABLE_BUILDSPEC: &str = "version: 0.2\nphases:\n  build:\n    commands:\n      \
                                  - cp input.txt output.txt\nartifacts:\n  files:\n    \
                                  - output.txt\n";

/// A buildspec declaring an artifact no command of it ever produces, which is a build that
/// cannot finish.
const FAILING_BUILDSPEC: &str = "version: 0.2\nphases:\n  build:\n    commands:\n      \
                                 - echo nothing-was-produced\nartifacts:\n  files:\n    \
                                 - never-written.txt\n";

/// The ARN form of the objects the artifact bucket holds, as `intrinsic` spells it.
fn bucket_objects(intrinsic: ArnIntrinsic) -> Value {
    match intrinsic {
        ArnIntrinsic::Join => json!({
            "Fn::Join": ["", [{"Fn::GetAtt": [BUCKET_ID, "Arn"]}, "/*"]],
        }),
        ArnIntrinsic::Sub => json!({ "Fn::Sub": format!("${{{BUCKET_ID}.Arn}}/*") }),
    }
}

/// The trust policy a role of `principal`'s service carries, which `AssumeRolePolicyDocument`
/// requires of every `AWS::IAM::Role`.
fn trust(principal: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": principal},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// One `AWS::IAM::Role` declaration: the trust policy of the service that assumes it, and the
/// one inline policy carrying `statements`.
fn role(principal: &str, name: Option<&str>, statements: Vec<Value>) -> Value {
    let mut properties = json!({
        "AssumeRolePolicyDocument": trust(principal),
        "Policies": [{
            "PolicyName": POLICY_NAME,
            "PolicyDocument": {"Version": "2012-10-17", "Statement": statements},
        }],
    });
    if let Some(name) = name {
        properties["RoleName"] = json!(name);
    }
    json!({"Type": "AWS::IAM::Role", "Properties": properties})
}

impl Estate {
    /// The template this estate is declared by: the bucket in the form the row states, the two
    /// roles whose inline policies are built from that bucket's ARN, the project, the pipeline
    /// whose Source action reads the staged object out of the bucket and whose Build action
    /// names the project, and — where the row carries one — the image repository.
    fn template(self) -> String {
        let objects = bucket_objects(self.intrinsic);
        let mut resources = Map::new();
        resources.insert(
            BUCKET_ID.to_string(),
            match self.bucket {
                BucketForm::NoProperties => json!({"Type": "AWS::S3::Bucket"}),
                BucketForm::EmptyProperties => {
                    json!({"Type": "AWS::S3::Bucket", "Properties": {}})
                }
                BucketForm::Named(name) => json!({
                    "Type": "AWS::S3::Bucket",
                    "Properties": {"BucketName": name},
                }),
            },
        );
        resources.insert(
            BUILD_ROLE_ID.to_string(),
            role(
                "codebuild.amazonaws.com",
                self.build_role_name,
                vec![
                    json!({
                        "Effect": "Allow",
                        "Action": ARTIFACT_ACTIONS,
                        "Resource": objects.clone(),
                    }),
                    json!({"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"}),
                ],
            ),
        );
        resources.insert(
            PIPELINE_ROLE_ID.to_string(),
            role(
                "codepipeline.amazonaws.com",
                self.pipeline_role_name,
                vec![
                    json!({
                        "Effect": "Allow",
                        "Action": ARTIFACT_ACTIONS,
                        "Resource": objects,
                    }),
                    json!({"Effect": "Allow", "Action": BUILD_ACTIONS, "Resource": "*"}),
                ],
            ),
        );
        let mut project = json!({
            "ServiceRole": {"Fn::GetAtt": [BUILD_ROLE_ID, "Arn"]},
            "Artifacts": {"Type": "CODEPIPELINE"},
            "Source": {"Type": "CODEPIPELINE", "BuildSpec": self.buildspec},
            "Environment": {
                "Type": "LINUX_CONTAINER",
                "Image": BUILD_IMAGE,
                "ComputeType": "BUILD_GENERAL1_SMALL",
            },
        });
        if let Some(name) = self.project_name {
            project["Name"] = json!(name);
        }
        resources.insert(
            PROJECT_ID.to_string(),
            json!({"Type": "AWS::CodeBuild::Project", "Properties": project}),
        );
        let mut pipeline = json!({
            "RoleArn": {"Fn::GetAtt": [PIPELINE_ROLE_ID, "Arn"]},
            "ArtifactStore": {"Type": "S3", "Location": {"Ref": BUCKET_ID}},
            "Stages": [
                {
                    "Name": "Source",
                    "Actions": [{
                        "Name": "Source",
                        "ActionTypeId": {
                            "Category": "Source",
                            "Owner": "AWS",
                            "Provider": "S3",
                            "Version": "1",
                        },
                        "Configuration": {
                            "S3Bucket": {"Ref": BUCKET_ID},
                            "S3ObjectKey": SOURCE_KEY,
                            "PollForSourceChanges": "false",
                        },
                        "OutputArtifacts": [{"Name": "SourceArtifact"}],
                    }],
                },
                {
                    "Name": "Build",
                    "Actions": [{
                        "Name": "Build",
                        "ActionTypeId": {
                            "Category": "Build",
                            "Owner": "AWS",
                            "Provider": "CodeBuild",
                            "Version": "1",
                        },
                        "Configuration": {"ProjectName": {"Ref": PROJECT_ID}},
                        "InputArtifacts": [{"Name": "SourceArtifact"}],
                        "OutputArtifacts": [{"Name": "BuildOutput"}],
                    }],
                },
            ],
        });
        if let Some(name) = self.pipeline_name {
            pipeline["Name"] = json!(name);
        }
        resources.insert(
            PIPELINE_ID.to_string(),
            json!({"Type": "AWS::CodePipeline::Pipeline", "Properties": pipeline}),
        );
        let mut outputs = json!({
            "ArtifactBucketName": {"Value": {"Ref": BUCKET_ID}},
            "ArtifactBucketArn": {"Value": {"Fn::GetAtt": [BUCKET_ID, "Arn"]}},
            "BuildRoleArn": {"Value": {"Fn::GetAtt": [BUILD_ROLE_ID, "Arn"]}},
            "PipelineRoleArn": {"Value": {"Fn::GetAtt": [PIPELINE_ROLE_ID, "Arn"]}},
            "BuildProjectName": {"Value": {"Ref": PROJECT_ID}},
            "BuildProjectArn": {"Value": {"Fn::GetAtt": [PROJECT_ID, "Arn"]}},
            "PipelineName": {"Value": {"Ref": PIPELINE_ID}},
        });
        if let Some(name) = self.repository_name {
            resources.insert(
                REPOSITORY_ID.to_string(),
                json!({
                    "Type": "AWS::ECR::Repository",
                    "Properties": {"RepositoryName": name},
                }),
            );
            outputs["RepositoryUri"] =
                json!({"Value": {"Fn::GetAtt": [REPOSITORY_ID, "RepositoryUri"]}});
        }
        json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": Value::Object(resources),
            "Outputs": outputs,
        })
        .to_string()
    }
}

/// A `DescribeStacks` answer's `Outputs`, as the key/value map a client reads it as: the answer
/// carries one `OutputValue` per `OutputKey`, so the two parallel lists zip.
fn outputs_of(described: &str) -> BTreeMap<String, String> {
    xml_texts(described, "OutputKey")
        .into_iter()
        .zip(xml_texts(described, "OutputValue"))
        .collect()
}

/// The value the stack published under `key`, which every read of this suite is addressed by.
fn output<'a>(case: &str, outputs: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    outputs
        .get(key)
        .map(String::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected the stack to output {key}, got {outputs:?}"))
}

/// Deploy `estate` as `stack` in `region` and answer the settled `DescribeStacks` body, having
/// asserted the stack reached `CREATE_COMPLETE` — the status the whole estate's creation owes.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
    estate: Estate,
) -> String {
    let (code, body) = create_stack_in(router, region, stack, &estate.template()).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack}) must answer 200, got {code} {body}"
    );
    let described = settled_stack(case, router, region, stack).await;
    let status = xml_text(&described, "StackStatus").unwrap_or_default();
    if status != "CREATE_COMPLETE" {
        let failures = reported_failures(router, region, stack).await;
        panic!(
            "case {case:?}: expected {stack} to reach CREATE_COMPLETE, got {status} with the \
             failed resources {failures:?}"
        );
    }
    described
}

/// One `CreateStack` in `region`, acknowledging the IAM resources the estate declares.
async fn create_stack_in(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    template: &str,
) -> (u16, String) {
    let mut members = vec![member("StackName", stack), member("TemplateBody", template)];
    members.extend(acknowledging_iam(&[]));
    call_in(router, region, "CreateStack", &members).await
}

/// One row of the estate table: the label, the Region, the stack name and the estate it
/// declares.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    estate: Estate,
}

/// RULE: a stack that declares the CI estate creates every one of its resources in the service
/// that owns the type — the artifact bucket whose name CloudFormation itself mints included —
/// so the identities the stack publishes address resources those services really hold, and the
/// ARN each role's inline policy resolved out of `Fn::GetAtt <Bucket>.Arn` is that bucket's own.
#[tokio::test]
async fn a_stack_declaring_the_ci_estate_creates_every_resource_in_its_owning_service() {
    let rows: &[Row] = &[
        Row {
            case: "the full estate, every name left to CloudFormation",
            region: "us-east-1",
            stack: "ci-estate-generated",
            estate: Estate {
                bucket: BucketForm::NoProperties,
                intrinsic: ArnIntrinsic::Join,
                build_role_name: None,
                pipeline_role_name: None,
                project_name: None,
                pipeline_name: None,
                repository_name: Some("ci-estate-generated-images"),
                buildspec: RUNNABLE_BUILDSPEC,
            },
        },
        Row {
            case: "an estate naming every resource itself, deployed outside the default Region",
            region: "us-west-2",
            stack: "ci-estate-named",
            estate: Estate {
                bucket: BucketForm::Named("ci-estate-named-artifacts"),
                intrinsic: ArnIntrinsic::Sub,
                build_role_name: Some("ci-estate-named-build-role"),
                pipeline_role_name: Some("ci-estate-named-pipeline-role"),
                project_name: Some("ci-estate-named-project"),
                pipeline_name: Some("ci-estate-named-pipeline"),
                repository_name: None,
                buildspec: RUNNABLE_BUILDSPEC,
            },
        },
        Row {
            case: "an estate whose bucket carries an empty properties block",
            region: "eu-west-1",
            stack: "ci-estate-empty-properties",
            estate: Estate {
                bucket: BucketForm::EmptyProperties,
                intrinsic: ArnIntrinsic::Join,
                build_role_name: None,
                pipeline_role_name: None,
                project_name: Some("ci-estate-empty-properties-project"),
                pipeline_name: None,
                repository_name: Some("ci-estate-empty-properties-images"),
                buildspec: RUNNABLE_BUILDSPEC,
            },
        },
    ];

    let router = estate_router();
    for row in rows {
        let case = row.case;
        let region = row.region;
        let described = deployed(&router, case, region, row.stack, row.estate).await;
        let outputs = outputs_of(&described);

        // Amazon S3 holds the bucket the stack published, under the name the stack reports as
        // its physical id — minted there whenever the declaration left it out.
        let bucket = output(case, &outputs, "ArtifactBucketName").to_string();
        let published = physical_resource_id_in(&router, case, region, row.stack, BUCKET_ID).await;
        assert_eq!(
            published, bucket,
            "case {case:?}: the bucket's Ref and its physical id must be one value, got \
             {published:?} and {bucket:?}"
        );
        let held = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "HEAD",
            &format!("/{bucket}"),
            b"",
        )
        .await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold the bucket {bucket}, got {} with {}",
            held.status, held.body
        );
        let bucket_arn = format!("arn:aws:s3:::{bucket}");
        assert_eq!(
            output(case, &outputs, "ArtifactBucketArn"),
            bucket_arn,
            "case {case:?}: the bucket's published Arn must address the bucket it holds"
        );

        // IAM holds both roles, each trusting the service that assumes it and carrying the
        // inline policy the declaration built from the bucket's own ARN.
        for (logical_id, principal, arn_output) in [
            (BUILD_ROLE_ID, "codebuild.amazonaws.com", "BuildRoleArn"),
            (
                PIPELINE_ROLE_ID,
                "codepipeline.amazonaws.com",
                "PipelineRoleArn",
            ),
        ] {
            let name = physical_resource_id_in(&router, case, region, row.stack, logical_id).await;
            let (code, body) = iam(&router, "GetRole", &[("RoleName", &name)]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: IAM must hold the role {name}, got {code} {body}"
            );
            assert_eq!(
                xml_text(&body, "Arn").as_deref(),
                Some(output(case, &outputs, arn_output)),
                "case {case:?}: the role {logical_id} must be held under the ARN the stack \
                 published, got {body}"
            );
            let document = xml_policy_document(&body, "AssumeRolePolicyDocument").unwrap_or_default();
            assert!(
                document.contains(principal),
                "case {case:?}: the trust policy of {logical_id} must name {principal}, got \
                 {document:?}"
            );
            let (code, body) = iam(
                &router,
                "GetRolePolicy",
                &[("RoleName", &name), ("PolicyName", POLICY_NAME)],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: IAM must hold the inline policy of {name}, got {code} {body}"
            );
            let document = xml_policy_document(&body, "PolicyDocument").unwrap_or_default();
            assert!(
                document.contains(&format!("{bucket_arn}/*")),
                "case {case:?}: the inline policy of {logical_id} must have resolved the \
                 bucket's ARN to {bucket_arn}/*, got {document:?}"
            );
        }

        // CodeBuild holds the project, under the ARN the stack published and with the role the
        // same stack created as its service role.
        let project = output(case, &outputs, "BuildProjectName").to_string();
        let read = codebuild_ok(
            &router,
            region,
            case,
            "BatchGetProjects",
            &json!({"names": [project]}),
        )
        .await;
        let held_project = read["projects"][0].clone();
        assert_eq!(
            held_project["arn"].as_str(),
            Some(output(case, &outputs, "BuildProjectArn")),
            "case {case:?}: CodeBuild must hold the project under the ARN the stack published, \
             got {read}"
        );
        assert_eq!(
            held_project["serviceRole"].as_str(),
            Some(output(case, &outputs, "BuildRoleArn")),
            "case {case:?}: the project must run as the role the stack created, got {read}"
        );

        // CodePipeline holds the pipeline, whose artifact store is that bucket, whose role is
        // the one the stack created and whose Build action names THAT project.
        let pipeline = output(case, &outputs, "PipelineName").to_string();
        let read = codepipeline_ok(
            &router,
            region,
            case,
            "GetPipeline",
            &json!({"name": pipeline}),
        )
        .await;
        let declaration = read["pipeline"].clone();
        assert_eq!(
            declaration["artifactStore"]["location"].as_str(),
            Some(bucket.as_str()),
            "case {case:?}: the pipeline's artifact store must be the stack's bucket, got {read}"
        );
        assert_eq!(
            declaration["roleArn"].as_str(),
            Some(output(case, &outputs, "PipelineRoleArn")),
            "case {case:?}: the pipeline must run as the role the stack created, got {read}"
        );
        assert_eq!(
            declaration["stages"][1]["actions"][0]["configuration"]["ProjectName"].as_str(),
            Some(project.as_str()),
            "case {case:?}: the Build action must name the project the stack created, got {read}"
        );

        // Amazon ECR holds the repository, where the estate declares one.
        if let Some(repository) = row.estate.repository_name {
            let read = ecr_ok(
                &router,
                region,
                case,
                "DescribeRepositories",
                &json!({"repositoryNames": [repository]}),
            )
            .await;
            assert_eq!(
                read["repositories"][0]["repositoryUri"].as_str(),
                Some(output(case, &outputs, "RepositoryUri")),
                "case {case:?}: Amazon ECR must hold the repository at the URI the stack \
                 published, got {read}"
            );
        }
    }
}

/// A .zip archive holding `entries` as the bytes each of them carries, written in memory with
/// the maintained `zip` implementation: a pipeline's source object is such an archive.
fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::SimpleFileOptions =
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            writer.start_file(*name, options).expect("the entry starts");
            std::io::Write::write_all(&mut writer, bytes).expect("the entry's bytes");
        }
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The status `execution` settled at: `GetPipelineExecution` read again until the status it
/// reports is one an execution never leaves.
async fn settled_execution(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    pipeline: &str,
    execution: &str,
) -> String {
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = codepipeline_ok(
            router,
            region,
            case,
            "GetPipelineExecution",
            &json!({"pipelineName": pipeline, "pipelineExecutionId": execution}),
        )
        .await;
        let status = read["pipelineExecution"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if TERMINAL.contains(&status.as_str()) {
            return status;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the execution {execution} must settle, last read {read}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The action executions `ListActionExecutions` reports for `execution`, keyed by
/// `<stage>/<action>`.
async fn action_executions(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    pipeline: &str,
    execution: &str,
) -> BTreeMap<String, Value> {
    let answer = codepipeline_ok(
        router,
        region,
        case,
        "ListActionExecutions",
        &json!({
            "pipelineName": pipeline,
            "filter": {"pipelineExecutionId": execution},
        }),
    )
    .await;
    answer["actionExecutionDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|detail| {
            (
                format!(
                    "{}/{}",
                    detail["stageName"].as_str().unwrap_or_default(),
                    detail["actionName"].as_str().unwrap_or_default()
                ),
                detail,
            )
        })
        .collect()
}

/// The build CodeBuild holds for `id`, read again until it reports itself complete.
async fn settled_build(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    id: &str,
) -> Value {
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = codebuild_ok(router, region, case, "BatchGetBuilds", &json!({"ids": [id]})).await;
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            return build;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the build {id} must settle, last read {build}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One row of the run table: the label, the stack and estate to deploy, the status the
/// execution settles at, the status the Build action is reported with and the state the build
/// behind it ended in.
struct RunRow {
    case: &'static str,
    stack: &'static str,
    estate: Estate,
    execution_status: &'static str,
    action_status: &'static str,
    build_status: &'static str,
}

/// RULE: the pipeline a stack deployed performs its declared actions, so its `CodeBuild` action
/// starts a build of the project the same stack created, `ListActionExecutions` reports one
/// record per stage and action the execution ran, and the Build record names that build as its
/// `externalExecutionId` — whether the build succeeded or failed — so a client gets from the
/// action to the build's own state.
#[tokio::test]
async fn the_build_action_of_a_deployed_pipeline_names_the_build_it_started() {
    let rows: &[RunRow] = &[
        RunRow {
            case: "a project whose buildspec the build environment carries out",
            stack: "ci-estate-run-succeeded",
            estate: Estate {
                bucket: BucketForm::NoProperties,
                intrinsic: ArnIntrinsic::Join,
                build_role_name: None,
                pipeline_role_name: None,
                project_name: Some("ci-estate-run-succeeded-project"),
                pipeline_name: Some("ci-estate-run-succeeded-pipeline"),
                repository_name: Some("ci-estate-run-succeeded-images"),
                buildspec: RUNNABLE_BUILDSPEC,
            },
            execution_status: "Succeeded",
            action_status: "Succeeded",
            build_status: "SUCCEEDED",
        },
        RunRow {
            case: "a project whose buildspec declares an artifact nothing produces",
            stack: "ci-estate-run-failed",
            estate: Estate {
                bucket: BucketForm::NoProperties,
                intrinsic: ArnIntrinsic::Sub,
                build_role_name: None,
                pipeline_role_name: None,
                project_name: Some("ci-estate-run-failed-project"),
                pipeline_name: Some("ci-estate-run-failed-pipeline"),
                repository_name: None,
                buildspec: FAILING_BUILDSPEC,
            },
            execution_status: "Failed",
            action_status: "Failed",
            build_status: "FAILED",
        },
    ];

    let router = estate_router();
    // The Region the recorded estate is deployed in, which is not this target's default: the
    // pipeline's own reads of its artifact store are signed for the Region the stack — and so
    // the bucket — lives in.
    let region = "us-west-2";
    for row in rows {
        let case = row.case;
        let described = deployed(&router, case, region, row.stack, row.estate).await;
        let outputs = outputs_of(&described);
        let bucket = output(case, &outputs, "ArtifactBucketName").to_string();
        let pipeline = output(case, &outputs, "PipelineName").to_string();
        let project = output(case, &outputs, "BuildProjectName").to_string();

        // The object the pipeline's source action reads, staged as a client stages it.
        let staged = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{bucket}/{SOURCE_KEY}"),
            &archive(&[(SOURCE_ENTRY, SOURCE_BYTES)]),
        )
        .await;
        assert_eq!(
            staged.status, 200,
            "case {case:?}: the source object must be staged, got {} with {}",
            staged.status, staged.body
        );

        let started = codepipeline_ok(
            &router,
            region,
            case,
            "StartPipelineExecution",
            &json!({"name": pipeline}),
        )
        .await;
        let execution = started["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the start must answer an execution id, got {started}")
            })
            .to_string();

        let status = settled_execution(&router, region, case, &pipeline, &execution).await;
        let records = action_executions(&router, region, case, &pipeline, &execution).await;
        assert_eq!(
            status, row.execution_status,
            "case {case:?}: expected the execution to reach {}, got {status} with the action \
             records {records:?}",
            row.execution_status
        );

        // One record per stage and action the execution ran, the Build action's among them.
        let build_record = records.get("Build/Build").unwrap_or_else(|| {
            panic!("case {case:?}: expected an action execution for Build/Build, got {records:?}")
        });
        assert!(
            records.contains_key("Source/Source"),
            "case {case:?}: expected an action execution for Source/Source, got {records:?}"
        );
        assert_eq!(
            build_record["status"].as_str(),
            Some(row.action_status),
            "case {case:?}: expected the Build action to be reported {}, got {build_record}",
            row.action_status
        );

        // The build the action started, named by the record whether the build succeeded or not,
        // and read back through CodeBuild's own API by that id.
        let build_id = build_record["output"]["executionResult"]["externalExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the Build action must name the build it started, got \
                     {build_record}"
                )
            })
            .to_string();
        let build = settled_build(&router, region, case, &build_id).await;
        assert_eq!(
            build["projectName"].as_str(),
            Some(project.as_str()),
            "case {case:?}: the build named must be one of the stack's own project, got {build}"
        );
        assert_eq!(
            build["buildStatus"].as_str(),
            Some(row.build_status),
            "case {case:?}: expected the build to end {}, got {build}",
            row.build_status
        );
    }
}
