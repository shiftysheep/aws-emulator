// SPDX-License-Identifier: CC0-1.0

//! A custom resource whose provider PUBLISHES A TREE OF FILES into a bucket by running the AWS
//! CLI its own layer ships — the shape every CDK `BucketDeployment` deploys — settles on the
//! answer that provider sends, and the objects it carried are readable.
//!
//! RULE under test: **a custom resource's provider is an ordinary Lambda function, so a program
//! its LAYER ships is a program its handler can run as a child process; where that program is
//! the AWS CLI, its `aws s3` command lines really carry the files they name, and the provider
//! then answers the request at its `ResponseURL`, which is what takes the resource and the
//! stack to `CREATE_COMPLETE`.** A provider whose child process performs nothing never answers
//! at all, and CloudFormation then fails the resource with "CloudFormation did not receive a
//! response from your Custom Resource" — which this suite asserts is nowhere in the stack's own
//! events.
//!
//! Five services have to agree for that to hold, and this crate's harness mounts them all on
//! one engine: CloudFormation publishes the layer version and the function the stack declares
//! and holds the resource until its provider answers, AWS Lambda extracts the layer into the
//! function's execution environment and runs the handler, IAM holds the execution role the
//! command lines are signed as, the token service mints its session, and Amazon S3 holds the
//! source archive and the objects the deployment wrote.
//!
//! Every row drives the emulator through its own wire: the stack operations over
//! CloudFormation's awsQuery endpoint, the source asset staged through Amazon S3's own API the
//! way a toolkit stages one, the layer and the function created by the stack itself, the
//! transfers made by the provider's own command lines, and the objects read back through Amazon
//! S3's own API — so a row whose provider answered without doing the work fails here.
//!
//! The rows differ along what the rule generalises over: whether the destination is the
//! bucket's own root or a prefix under it, how many files the archive carries and what is in
//! them, whether the destination already holds an object the source does not (which the
//! `--delete` the construct passes prunes away), and how many OTHER entries the layer ships
//! beside the CLI it carries — a bundled command-line tool is thousands of files, and the
//! program the provider runs is one entry among them.

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{create_stack, router_with_engine, settled_stack, xml_text, xml_texts, REGION};
use crate::lambda_backed_custom_resources::given_role;
use crate::stack_lifecycle::iam;
use crate::stack_resource_provisioning::s3;

/// The logical ids the template declares its three resources under.
const LAYER: &str = "AwsCliLayer";
const PROVIDER: &str = "DeploymentProvider";
const DEPLOYMENT: &str = "S3DeployFile";

/// The sentence CloudFormation words a resource's failure with when no provider answer ever
/// arrives — the fixed text, whose one variable part is the request id. No row may produce it.
const NO_RESPONSE: &str = "CloudFormation did not receive a response from your Custom Resource.";

/// The entry the layer carries at the path the provider runs (`/opt/awscli/aws`): the real CLI
/// is a program written for an interpreter this emulator has none of, so the archive carries
/// the bytes of a foreign program rather than a shell script.
const CLI_ENTRY: &[u8] = b"#!/usr/bin/env python3\n# the AWS CLI's own entry point\n";

/// The key the source archive is staged under, the way a toolkit stages an asset.
const ASSET_KEY: &str = "assets/deployment-source.zip";

/// The key the layer's own archive is staged under.
const LAYER_KEY: &str = "assets/awscli-layer.zip";

/// The provider the stack deploys: it fetches the source archive with the CLI its layer ships,
/// extracts it into the environment's own storage, publishes the tree with one `sync` — pruning
/// whatever the destination holds and the source does not, as the construct's own default asks
/// — and answers CloudFormation with the module the service supplies to inline code.
///
/// A `Delete` has nothing of its own to remove here, so it is answered straight away, which is
/// what lets a teardown finish.
const PUBLISHES_THE_TREE_IT_IS_DECLARED_WITH: &str = r#"
import os
import subprocess
import tempfile
from zipfile import ZipFile

import cfnresponse

AWS_CLI = "/opt/awscli/aws"


def aws_command(*args):
    """One AWS CLI command line, run as a child process of this handler."""
    subprocess.check_call([AWS_CLI] + list(args))


def handler(event, context):
    properties = event.get("ResourceProperties") or {}
    physical = "deployment-" + event["LogicalResourceId"]
    try:
        if event["RequestType"] != "Delete":
            workdir = tempfile.mkdtemp(dir="/tmp")
            contents = os.path.join(workdir, "contents")
            os.makedirs(contents, exist_ok=True)
            archive = os.path.join(workdir, "archive.zip")
            aws_command(
                "s3",
                "cp",
                "s3://%s/%s" % (properties["SourceBucketName"], properties["SourceObjectKey"]),
                archive,
            )
            with ZipFile(archive, "r") as held:
                held.extractall(contents)
            destination = "s3://%s/%s" % (
                properties["DestinationBucketName"],
                properties.get("DestinationBucketKeyPrefix", ""),
            )
            aws_command("s3", "sync", "--delete", contents, destination)
        cfnresponse.send(
            event,
            context,
            cfnresponse.SUCCESS,
            {"DestinationBucketName": properties.get("DestinationBucketName", "")},
            physical,
        )
    except Exception as error:
        cfnresponse.send(event, context, cfnresponse.FAILED, {}, physical, reason=str(error))
"#;

/// A .zip archive holding `entries` as the BYTES each of them carries, written in memory with
/// the maintained `zip` implementation.
///
/// Beside this target's one DEPLOYMENT-PACKAGE writer
/// ([`crate::hotswapped_function_code::package`], which archives one module of source): the
/// archives here are a layer's own files and a deployment's SOURCE ASSET, which are several
/// entries of arbitrary bytes rather than one module of text.
fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            writer.start_file(*name, options).expect("the entry starts");
            std::io::Write::write_all(&mut writer, bytes).expect("the entry's bytes");
        }
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The statements one row's execution role carries: the log writes every execution role needs,
/// and what the deployment's own command lines do to the two buckets.
fn role_document(source: &str, destination: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {"Effect": "Allow", "Action": "logs:*", "Resource": "*"},
            {
                "Effect": "Allow",
                "Action": "s3:*",
                "Resource": [
                    format!("arn:aws:s3:::{source}"),
                    format!("arn:aws:s3:::{source}/*"),
                    format!("arn:aws:s3:::{destination}"),
                    format!("arn:aws:s3:::{destination}/*"),
                ],
            },
        ],
    })
    .to_string()
}

/// The template one row deploys: the layer that ships the CLI, the provider function that runs
/// it, and the custom resource that asks for the deployment — with outputs publishing what `Ref`
/// and `Fn::GetAtt` resolve to for it.
fn template(role_arn: &str, staging: &str, source_key: &str, row: &DeploymentRow) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            LAYER: {
                "Type": "AWS::Lambda::LayerVersion",
                "Properties": {
                    "LayerName": row.layer_name,
                    "Content": {"S3Bucket": staging, "S3Key": LAYER_KEY},
                    "CompatibleRuntimes": ["python3.12"],
                },
            },
            PROVIDER: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": row.function,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": role_arn,
                    "Timeout": 300,
                    "MemorySize": 512,
                    "Layers": [{"Ref": LAYER}],
                    "Code": {"ZipFile": PUBLISHES_THE_TREE_IT_IS_DECLARED_WITH},
                },
            },
            DEPLOYMENT: {
                "Type": "Custom::CDKBucketDeployment",
                "Properties": {
                    "ServiceToken": {"Fn::GetAtt": [PROVIDER, "Arn"]},
                    "SourceBucketName": staging,
                    "SourceObjectKey": source_key,
                    "DestinationBucketName": row.destination,
                    "DestinationBucketKeyPrefix": row.prefix,
                },
            },
        },
        "Outputs": {
            "DeploymentRef": {"Value": {"Ref": DEPLOYMENT}},
            "DeployedTo": {
                "Value": {"Fn::GetAtt": [DEPLOYMENT, "DestinationBucketName"]},
            },
        },
    })
    .to_string()
}

/// A bucket, created through Amazon S3's own wire before any stack names it.
async fn given_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let created = s3(router, "PUT", &format!("/{bucket}"), b"").await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: expected the bucket {bucket:?} to be created, got {} with {}",
        created.status,
        created.body
    );
}

/// One object, staged through Amazon S3's own wire.
async fn given_object(router: &MultiServiceRouter, case: &str, path: &str, bytes: &[u8]) {
    let stored = s3(router, "PUT", path, bytes).await;
    assert!(
        (200..300).contains(&stored.status),
        "case {case:?}: expected {path:?} to be stored, got {} with {}",
        stored.status,
        stored.body
    );
}

/// The execution role of one row, created outside the stack with the statements its command
/// lines need. Answers the ARN IAM minted.
async fn given_execution_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    source: &str,
    destination: &str,
) -> String {
    let role_arn = given_role(router, case, name).await;
    let (code, body) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "what-the-deployment-may-do"),
            ("PolicyDocument", &role_document(source, destination)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected PutRolePolicy({name:?}) to persist the policy, got {code} {body}"
    );
    role_arn
}

/// One row: the names its resources are created under, where the tree is published, and the
/// files the source archive carries.
struct DeploymentRow {
    case: &'static str,
    stack: &'static str,
    staging: &'static str,
    destination: &'static str,
    role: &'static str,
    function: &'static str,
    layer_name: &'static str,
    prefix: &'static str,
    files: &'static [(&'static str, &'static str)],
    /// The object the destination already holds that the source does not, which the `--delete`
    /// the deployment passes prunes away.
    stale: &'static str,
    /// How many MODULES the layer ships beside the CLI's own entry: the real bundled tool is a
    /// tree of thousands of files, and the program the provider runs is one entry among them.
    layer_modules: usize,
}

/// The entries one row's layer carries: the thousands of modules a bundled tool is made of,
/// and the CLI's own entry behind them at the path the provider runs.
fn layer_entries(row: &DeploymentRow) -> Vec<(String, Vec<u8>)> {
    let mut entries: Vec<(String, Vec<u8>)> = (0..row.layer_modules)
        .map(|index| {
            (
                format!("awscli/botocore/module{index:05}.py"),
                format!("# module {index}\nVALUE = {index}\n").into_bytes(),
            )
        })
        .collect();
    entries.push(("awscli/aws".to_string(), CLI_ENTRY.to_vec()));
    entries
}

const DEPLOYMENT_ROWS: &[DeploymentRow] = &[
    DeploymentRow {
        case: "a tree published at the destination bucket's own root",
        stack: "bucket-deployment-root",
        staging: "bucket-deployment-root-staging",
        destination: "bucket-deployment-root-site",
        role: "bucket-deployment-root-role",
        function: "bucket-deployment-root-provider",
        layer_name: "bucket-deployment-root-awscli",
        prefix: "",
        files: &[
            ("index.html", "<h1>deployed</h1>"),
            ("css/site.css", "body { color: teal }"),
        ],
        stale: "left-behind.txt",
        layer_modules: 0,
    },
    // A deeper prefix, a single file, and a document body: the rule is about the command lines
    // the provider runs, so neither the shape of the destination nor the number of files
    // changes it.
    DeploymentRow {
        case: "one file published under a prefix",
        stack: "bucket-deployment-prefixed",
        staging: "bucket-deployment-prefixed-staging",
        destination: "bucket-deployment-prefixed-site",
        role: "bucket-deployment-prefixed-role",
        function: "bucket-deployment-prefixed-provider",
        layer_name: "bucket-deployment-prefixed-awscli",
        prefix: "static/v1",
        files: &[("data/report.json", r#"{"rows": 2}"#)],
        stale: "static/v1/stale.json",
        layer_modules: 0,
    },
    // The layer the construct really attaches: the CLI's own entry behind the thousands of
    // modules a bundled tool ships. The rule is about the program the provider runs, so what
    // else that archive carries does not change it — the program is there and the command lines
    // it is run with carry the files.
    DeploymentRow {
        case: "a layer that ships the tool's own tree beside the program",
        stack: "bucket-deployment-bundled",
        staging: "bucket-deployment-bundled-staging",
        destination: "bucket-deployment-bundled-site",
        role: "bucket-deployment-bundled-role",
        function: "bucket-deployment-bundled-provider",
        layer_name: "bucket-deployment-bundled-awscli",
        prefix: "",
        files: &[("index.html", "<h1>bundled</h1>")],
        stale: "gone.txt",
        layer_modules: 5_000,
    },
];

#[tokio::test]
async fn a_provider_that_publishes_with_its_layers_cli_completes_the_stack() {
    for row in DEPLOYMENT_ROWS {
        let case = row.case;
        let (router, _engine) = router_with_engine();
        given_bucket(&router, case, row.staging).await;
        given_bucket(&router, case, row.destination).await;
        // The layer's archive and the deployment's source asset, staged as a toolkit stages
        // them.
        let layer = layer_entries(row);
        let layer: Vec<(&str, &[u8])> = layer
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
            .collect();
        given_object(
            &router,
            case,
            &format!("/{}/{LAYER_KEY}", row.staging),
            &archive(&layer),
        )
        .await;
        let entries: Vec<(&str, &[u8])> = row
            .files
            .iter()
            .map(|(path, text)| (*path, text.as_bytes()))
            .collect();
        given_object(
            &router,
            case,
            &format!("/{}/{ASSET_KEY}", row.staging),
            &archive(&entries),
        )
        .await;
        // ... and the object the destination already holds that the source does not.
        given_object(
            &router,
            case,
            &format!("/{}/{}", row.destination, row.stale),
            b"published by an earlier deployment",
        )
        .await;
        let role_arn =
            given_execution_role(&router, case, row.role, row.staging, row.destination).await;

        let (code, answered) = create_stack(
            &router,
            row.stack,
            &template(&role_arn, row.staging, ASSET_KEY, row),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} with {answered}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").unwrap_or_default(),
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to complete on its provider's answer, got \
             {described}"
        );

        // Nothing in the stack's own events says the provider never answered.
        let events = crate::harness::call(
            &router,
            "DescribeStackEvents",
            &[crate::harness::member("StackName", row.stack)],
        )
        .await
        .1;
        for reason in xml_texts(&events, "ResourceStatusReason") {
            assert!(
                !reason.contains(NO_RESPONSE),
                "case {case:?}: expected no resource to report an unanswered provider, got \
                 {reason:?}"
            );
        }

        // What the STORE holds: every file of the archive, under the declared prefix, carrying
        // its own text — and the object the source does not hold pruned away.
        for (path, text) in row.files {
            let key = match row.prefix.is_empty() {
                true => (*path).to_string(),
                false => format!("{}/{path}", row.prefix),
            };
            let read = s3(&router, "GET", &format!("/{}/{key}", row.destination), b"").await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected the store to hold {key:?}, got {} with {}",
                read.status, read.body
            );
            assert_eq!(
                read.body, *text,
                "case {case:?}: expected {key:?} to carry the file's own text, got {:?}",
                read.body
            );
        }
        let pruned = s3(
            &router,
            "GET",
            &format!("/{}/{}", row.destination, row.stale),
            b"",
        )
        .await;
        assert_eq!(
            pruned.status, 404,
            "case {case:?}: expected the object the source does not hold to be pruned, got {} \
             with {}",
            pruned.status, pruned.body
        );

        // ... and what the resource itself resolves to is what the provider answered.
        let outputs: std::collections::BTreeMap<String, String> = xml_texts(&described, "OutputKey")
            .into_iter()
            .zip(xml_texts(&described, "OutputValue"))
            .collect();
        assert_eq!(
            outputs.get("DeploymentRef").map(String::as_str),
            Some(format!("deployment-{DEPLOYMENT}").as_str()),
            "case {case:?}: expected Ref to resolve to the id the provider answered, got \
             {outputs:?}"
        );
        assert_eq!(
            outputs.get("DeployedTo").map(String::as_str),
            Some(row.destination),
            "case {case:?}: expected Fn::GetAtt to resolve to the Data the provider published, \
             got {outputs:?}"
        );
    }
}

/// The OTHER half of the rule: a deployment whose destination bucket does not exist is a
/// provider whose own command line the object store refuses, so the provider answers FAILED and
/// the resource fails with the reason it sent — the stack rolling back cleanly rather than
/// reporting a deployment that carried nothing as complete.
#[tokio::test]
async fn a_deployment_into_a_bucket_that_does_not_exist_rolls_the_stack_back() {
    let case = "a deployment whose destination bucket nothing created";
    let row = &DeploymentRow {
        case,
        stack: "bucket-deployment-missing",
        staging: "bucket-deployment-missing-staging",
        destination: "bucket-deployment-missing-site",
        role: "bucket-deployment-missing-role",
        function: "bucket-deployment-missing-provider",
        layer_name: "bucket-deployment-missing-awscli",
        prefix: "",
        files: &[("index.html", "<h1>never deployed</h1>")],
        stale: "not-there.txt",
        layer_modules: 0,
    };
    let (router, _engine) = router_with_engine();
    // The staging bucket is created and the source asset staged; the DESTINATION is not.
    given_bucket(&router, case, row.staging).await;
    given_object(
        &router,
        case,
        &format!("/{}/{LAYER_KEY}", row.staging),
        &archive(&[("awscli/aws", CLI_ENTRY)]),
    )
    .await;
    given_object(
        &router,
        case,
        &format!("/{}/{ASSET_KEY}", row.staging),
        &archive(&[("index.html", b"<h1>never deployed</h1>")]),
    )
    .await;
    let role_arn = given_execution_role(&router, case, row.role, row.staging, row.destination).await;

    let (code, answered) = create_stack(
        &router,
        row.stack,
        &template(&role_arn, row.staging, ASSET_KEY, row),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} with {answered}"
    );
    let described = settled_stack(case, &router, REGION, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the stack to roll back on the provider's failure, got {described}"
    );

    // The resource's own failure carries what the PROVIDER answered, not CloudFormation's
    // sentence for a provider that never answered at all.
    let reason = crate::harness::failed_resource_reason(
        case,
        &router,
        REGION,
        row.stack,
        DEPLOYMENT,
        "CREATE_FAILED",
    )
    .await;
    assert!(
        !reason.contains(NO_RESPONSE),
        "case {case:?}: expected the provider's own reason, got {reason:?}"
    );

    // ... and nothing was written: the bucket the deployment named is still not there.
    let read = s3(
        &router,
        "GET",
        &format!("/{}/index.html", row.destination),
        b"",
    )
    .await;
    assert_eq!(
        read.status, 404,
        "case {case:?}: expected the store to hold nothing for the missing bucket, got {} with {}",
        read.status, read.body
    );
}

/// The logical ids the twin template declares its two deployments under.
const TWIN_DEPLOYED: &str = "S3DeployHere";
const TWIN_MISSING: &str = "S3DeployGone";

/// The TWIN shape, which is what a CDK app deploying into one bucket that exists and one that
/// does not synthesises: TWO custom resources of the same type, served by the SAME provider
/// function, in one stack operation.
///
/// Each request is answered on its OWN `ResponseURL`, so the answer to one resource settles that
/// resource and no other: the deployment into the bucket that exists completes, the one into the
/// bucket that does not FAILS with the reason its provider sent, exactly once, and the stack
/// rolls back — taking the completed deployment's resource away with it.
fn twin_template(role_arn: &str, staging: &str, deployed: &str, missing: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            LAYER: {
                "Type": "AWS::Lambda::LayerVersion",
                "Properties": {
                    "LayerName": "bucket-deployment-twin-awscli",
                    "Content": {"S3Bucket": staging, "S3Key": LAYER_KEY},
                    "CompatibleRuntimes": ["python3.12"],
                },
            },
            PROVIDER: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": "bucket-deployment-twin-provider",
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": role_arn,
                    "Timeout": 300,
                    "MemorySize": 512,
                    "Layers": [{"Ref": LAYER}],
                    "Code": {"ZipFile": PUBLISHES_THE_TREE_IT_IS_DECLARED_WITH},
                },
            },
            TWIN_DEPLOYED: {
                "Type": "Custom::CDKBucketDeployment",
                "Properties": {
                    "ServiceToken": {"Fn::GetAtt": [PROVIDER, "Arn"]},
                    "SourceBucketName": staging,
                    "SourceObjectKey": ASSET_KEY,
                    "DestinationBucketName": deployed,
                    "DestinationBucketKeyPrefix": "",
                },
            },
            TWIN_MISSING: {
                "Type": "Custom::CDKBucketDeployment",
                "Properties": {
                    "ServiceToken": {"Fn::GetAtt": [PROVIDER, "Arn"]},
                    "SourceBucketName": staging,
                    "SourceObjectKey": ASSET_KEY,
                    "DestinationBucketName": missing,
                    "DestinationBucketKeyPrefix": "",
                },
            },
        },
    })
    .to_string()
}

#[tokio::test]
async fn one_of_two_deployments_sharing_a_provider_fails_on_its_own_missing_bucket() {
    let case = "two deployments of one provider, one into a bucket nothing created";
    let stack = "bucket-deployment-twin";
    let staging = "bucket-deployment-twin-staging";
    let deployed = "bucket-deployment-twin-site";
    let missing = "bucket-deployment-twin-gone";
    let (router, _engine) = router_with_engine();
    given_bucket(&router, case, staging).await;
    given_bucket(&router, case, deployed).await;
    given_object(
        &router,
        case,
        &format!("/{staging}/{LAYER_KEY}"),
        &archive(&[("awscli/aws", CLI_ENTRY)]),
    )
    .await;
    given_object(
        &router,
        case,
        &format!("/{staging}/{ASSET_KEY}"),
        &archive(&[("index.html", b"<h1>twin</h1>")]),
    )
    .await;
    let role_arn = given_execution_role(&router, case, "bucket-deployment-twin-role", staging, "*").await;

    let (code, answered) = create_stack(
        &router,
        stack,
        &twin_template(&role_arn, staging, deployed, missing),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} with {answered}"
    );
    let described = settled_stack(case, &router, REGION, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the stack to roll back on the one provider failure, got \
         {described}"
    );

    // Exactly one of the two deployments failed, and it is the one whose destination bucket
    // nothing created.
    let events = crate::harness::call(
        &router,
        "DescribeStackEvents",
        &[crate::harness::member("StackName", stack)],
    )
    .await
    .1;
    let failed: Vec<String> = crate::harness::xml_blocks(&events, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "ResourceStatus")
                .is_some_and(|status| status.ends_with("_FAILED"))
                && xml_text(event, "ResourceType").as_deref()
                    == Some("Custom::CDKBucketDeployment")
        })
        .filter_map(|event| xml_text(event, "LogicalResourceId"))
        .collect();
    assert_eq!(
        failed,
        vec![TWIN_MISSING.to_string()],
        "case {case:?}: expected the deployment into the missing bucket to fail once, got \
         {events}"
    );

    // ... and the deployment into the bucket that EXISTS really carried its file before the
    // rollback took the resource away.
    let read = s3(&router, "GET", &format!("/{deployed}/index.html"), b"").await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the deployment into the real bucket to have carried its file, \
         got {} with {}",
        read.status, read.body
    );
    let gone = s3(&router, "GET", &format!("/{missing}/index.html"), b"").await;
    assert_eq!(
        gone.status, 404,
        "case {case:?}: expected nothing under the bucket nothing created, got {} with {}",
        gone.status, gone.body
    );
}
