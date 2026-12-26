// SPDX-License-Identifier: CC0-1.0

//! The provider handler the CDK's `BucketDeployment` construct SHIPS, run as it is written,
//! with the bundled CLI layer it attaches: the custom resource settles on that provider's own
//! answer.
//!
//! RULE under test: **what a function's execution environment holds as its READ-ONLY
//! FILESYSTEM — the deployment package under `/var/task` and the layers under `/opt` — is not
//! the memory that function is configured with**, so a provider whose layer ships a whole
//! bundled command-line tool runs under the smallest memory size there is, does its work and
//! PUTs its answer to the request's `ResponseURL`. A provider whose run is ended before its
//! handler is read answers nothing at all, and CloudFormation then fails the resource with
//! "CloudFormation did not receive a response from your Custom Resource" — which this suite
//! asserts is nowhere in the stack's own events.
//!
//! The rule itself is asserted over a table of mounts and memory sizes where it lives, in the
//! AWS Lambda crate (`environment_filesystem_bytes_are_not_the_functions_memory.rs`). What
//! this suite adds is the END TO END path the rule is reached through: CloudFormation
//! publishing the layer version and the provider function a template declares, Lambda
//! extracting that layer into the environment and running the handler, the handler fetching
//! its source archive and publishing the tree with the CLI its layer ships, and the resource
//! settling on the answer it sends back — five services over one engine, every call over its
//! own wire.
//!
//! Beside the sibling suite `cdk_bucket_deployment_provider.rs`, which owns the rule that a
//! program a LAYER ships is a program the provider's handler can run (over a layer of a few
//! thousand small entries): the provider there is a handler written for that suite, and the
//! one here is the construct's own, with a layer larger than the function's whole memory.

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_resource_provider_denied_rollback::logged_lines;
use crate::harness::{create_stack, router_with_engine, xml_text, xml_texts};
use crate::lambda_backed_custom_resources::given_role;
use crate::stack_lifecycle::iam;
use crate::stack_resource_provisioning::s3;

/// The logical ids the template declares its three resources under, as the construct names
/// them: the layer that ships the bundled CLI, the provider function, and the custom resource
/// that provider backs.
const LAYER: &str = "AwsCliLayer";
const PROVIDER: &str = "CustomCDKBucketDeployment";
const DEPLOYMENT: &str = "BucketDeploymentCustomResource";

/// The entry the layer carries at the path the provider runs (`/opt/awscli/aws`): the real CLI
/// is a program written for an interpreter this emulator has none of, so the archive carries
/// the bytes of a foreign program rather than a shell script.
const CLI_ENTRY: &[u8] = b"#!/usr/bin/env python3\n# the AWS CLI's own entry point\n";

/// The keys the toolkit's own staging bucket holds: the deployment's SOURCE asset, the layer's
/// archive and the provider's own deployment package.
const ASSET_KEY: &str = "assets/deployment-source.zip";
const LAYER_KEY: &str = "assets/awscli-layer.zip";
const CODE_KEY: &str = "assets/bucket-deployment-handler.zip";

/// What the physical resource id the construct's own handler mints opens with
/// (`"aws.cdk.s3deployment.%s" % str(uuid4())` in [`SHIPPED_HANDLER`]): the rest is per-run, so
/// only the form is asserted.
const PHYSICAL_ID_PREFIX: &str = "aws.cdk.s3deployment.";

/// How many entries the bundled CLI's own layer ships, and how many bytes each of them holds.
///
/// The real layer is a tree of thousands of files holding well over a hundred megabytes, which
/// is more than the 128 MB the construct configures its provider with — what makes this the
/// shape the rule is about. How MANY entries carry those bytes is what the sibling suite over
/// the same construct varies, so the tree here is the smallest number of entries that carries
/// them.
const LAYER_ENTRIES: usize = 40;
const LAYER_ENTRY_BYTES: usize = 3_300_000;

/// The memory the construct configures its provider function with: the smallest `MemorySize`
/// there is, which the layer above is far larger than.
const MEMORY_SIZE_MB: i64 = 128;

/// The handler the construct ships, as written.
const SHIPPED_HANDLER: &str = r#"
import contextlib
import json
import logging
import os
import shutil
import subprocess
import tempfile
from urllib.request import Request, urlopen
from uuid import uuid4
from zipfile import ZipFile

import boto3

logger = logging.getLogger()
logger.setLevel(logging.INFO)

cloudfront = boto3.client('cloudfront')

CFN_SUCCESS = "SUCCESS"
CFN_FAILED = "FAILED"
ENV_KEY_MOUNT_PATH = "MOUNT_PATH"
ENV_KEY_SKIP_CLEANUP = "SKIP_CLEANUP"

CUSTOM_RESOURCE_OWNER_TAG = "aws-cdk:cr-owned"

AWS_CLI_CONFIG_FILE = "/tmp/aws_cli_config"
os.putenv('AWS_CONFIG_FILE', AWS_CLI_CONFIG_FILE)


def handler(event, context):

    def cfn_error(message=None):
        logger.error("| cfn_error: %s" % message)
        cfn_send(event, context, CFN_FAILED, reason=message, physicalResourceId=physical_id)

    try:
        # We are not logging ResponseURL as it contains a signature
        logger.info("Request: %s", json.dumps({k: v for k, v in event.items() if k != 'ResponseURL'}))

        # cloudformation request type (create/update/delete)
        request_type = event['RequestType']

        # extract resource properties
        props = event['ResourceProperties']
        old_props = event.get('OldResourceProperties', {})
        physical_id = event.get('PhysicalResourceId', None)

        try:
            source_bucket_names = props['SourceBucketNames']
            source_object_keys  = props['SourceObjectKeys']
            source_markers      = props.get('SourceMarkers', None)
            dest_bucket_name    = props['DestinationBucketName']
            dest_bucket_prefix  = props.get('DestinationBucketKeyPrefix', '')
            extract             = props.get('Extract', 'true') == 'true'
            retain_on_delete    = props.get('RetainOnDelete', 'true') == 'true'
            distribution_id     = props.get('DistributionId', '')
            user_metadata       = props.get('UserMetadata', {})
            system_metadata     = props.get('SystemMetadata', {})
            prune               = props.get('Prune', 'true').lower() == 'true'
            exclude             = props.get('Exclude', [])
            include             = props.get('Include', [])
            sign_content        = props.get('SignContent', 'false').lower() == 'true'

            # backwards compatibility - if "SourceMarkers" is not specified,
            # assume all sources have no markers
            if source_markers is None:
                source_markers = [{} for i in range(len(source_bucket_names))]

            default_distribution_path = dest_bucket_prefix
            if not default_distribution_path.endswith("/"):
                default_distribution_path = default_distribution_path + "/"
            if not default_distribution_path.startswith("/"):
                default_distribution_path = "/" + default_distribution_path
            default_distribution_path = default_distribution_path + "*"

            distribution_paths = props.get('DistributionPaths', [default_distribution_path])
        except KeyError as e:
            cfn_error("missing request resource property %s. props: %s" % (str(e), props))
            return

        # configure aws cli options after resetting back to the default
        with open(AWS_CLI_CONFIG_FILE, "w") as f:
            f.write("[default]\n")
            if sign_content:
                f.write("s3 =\n  payload_signing_enabled = true\n")

        # treat "/" as "" since it is the same and avoids a double slash
        if dest_bucket_prefix == "/":
            dest_bucket_prefix = ""

        s3_source_zips = list(map(lambda name, key: "s3://%s/%s" % (name, key), source_bucket_names, source_object_keys))
        s3_dest = "s3://%s/%s" % (dest_bucket_name, dest_bucket_prefix)
        old_s3_dest = "s3://%s/%s" % (old_props.get("DestinationBucketName", ""), old_props.get("DestinationBucketKeyPrefix", ""))

        # @see https://github.com/aws/aws-cdk/issues/15096
        if old_s3_dest == "s3:///":
            old_s3_dest = None

        logger.info("| s3_dest: %s" % s3_dest)
        logger.info("| old_s3_dest: %s" % old_s3_dest)

        # if we are creating a new resource, allocate a physical id for it
        # otherwise, we expect physical id to be relayed by cloudformation
        if request_type == "Create":
            physical_id = "aws.cdk.s3deployment.%s" % str(uuid4())
        else:
            if not physical_id:
                cfn_error("invalid request: request type is '%s' but 'PhysicalResourceId' is not defined" % request_type)
                return

        # delete or create/update (only if "retain_on_delete" is false)
        if request_type == "Delete" and not retain_on_delete:
            aws_command("s3", "rm", s3_dest, "--recursive")

        if request_type == "Update" or request_type == "Create":
            s3_deploy(s3_source_zips, s3_dest, user_metadata, system_metadata, prune, exclude, include, source_markers, extract, sign_content)

        if distribution_id:
            cloudfront_invalidate(distribution_id, distribution_paths)

        cfn_send(event, context, CFN_SUCCESS, physicalResourceId=physical_id, responseData={
            # Passing through the ARN sequences dependencies on the deployment
            'DestinationBucketArn': props.get('DestinationBucketArn'),
            'SourceObjectKeys': props.get('SourceObjectKeys'),
        })
    except KeyError as e:
        cfn_error("invalid request. Missing key %s" % str(e))
    except Exception as e:
        logger.exception(e)
        cfn_error(str(e))


#---------------------------------------------------------------------------------------------------
# populate all files from s3_source_zips to a destination bucket
def s3_deploy(s3_source_zips, s3_dest, user_metadata, system_metadata, prune, exclude, include, source_markers, extract, sign_content):
    # list lengths are equal
    if len(s3_source_zips) != len(source_markers):
        raise Exception("'source_markers' and 's3_source_zips' must be the same length")

    # create a temporary working directory in /tmp or if enabled an attached efs volume
    if ENV_KEY_MOUNT_PATH in os.environ:
        root = os.getenv(ENV_KEY_MOUNT_PATH) + "/"
        logger.info('| mount_path: %s' % root)
    else:
        root = os.getenv('TMPDIR', '/tmp') + "/"
    workdir = tempfile.mkdtemp(dir=root)
    logger.info("| workdir: %s" % workdir)

    # create a directory into which we extract the contents of the zip file
    contents_dir = os.path.join(workdir, 'contents')
    os.mkdir(contents_dir)

    try:
        # download the archive from the source and extract to "contents"
        for i in range(len(s3_source_zips)):
            s3_source_zip = s3_source_zips[i]
            markers = source_markers[i]

            if extract:
                archive = os.path.join(workdir, str(uuid4()))
                logger.info("archive: %s" % archive)
                aws_command("s3", "cp", s3_source_zip, archive)
                logger.info("| extracting archive to: %s\n" % contents_dir)
                logger.info("| markers: %s" % markers)
                extract_and_replace_markers(archive, contents_dir, markers)
            else:
                logger.info("| copying archive to: %s\n" % contents_dir)
                aws_command("s3", "cp", s3_source_zip, contents_dir)

        # sync from "contents" to destination

        s3_command = ["s3", "sync"]

        if prune:
            s3_command.append("--delete")

        if exclude:
            for filter in exclude:
                s3_command.extend(["--exclude", filter])

        if include:
            for filter in include:
                s3_command.extend(["--include", filter])

        s3_command.extend([contents_dir, s3_dest])
        s3_command.extend(create_metadata_args(user_metadata, system_metadata))
        aws_command(*s3_command)
    finally:
        if not os.getenv(ENV_KEY_SKIP_CLEANUP):
            shutil.rmtree(workdir)


#---------------------------------------------------------------------------------------------------
# invalidate files in the CloudFront distribution edge caches
def cloudfront_invalidate(distribution_id, distribution_paths):
    invalidation_resp = cloudfront.create_invalidation(
        DistributionId=distribution_id,
        InvalidationBatch={
            'Paths': {
                'Quantity': len(distribution_paths),
                'Items': distribution_paths
            },
            'CallerReference': str(uuid4()),
        })
    # by default, will wait up to 10 minutes
    cloudfront.get_waiter('invalidation_completed').wait(
        DistributionId=distribution_id,
        Id=invalidation_resp['Invalidation']['Id'])


#---------------------------------------------------------------------------------------------------
# executes an "aws" cli command
def aws_command(*args):
    aws = "/opt/awscli/aws"
    logger.info("| aws %s" % ' '.join(args))
    subprocess.check_call([aws] + list(args))


#---------------------------------------------------------------------------------------------------
# sends a response to cloudformation
def cfn_send(event, context, responseStatus, responseData={}, physicalResourceId=None, noEcho=False, reason=None):

    responseUrl = event['ResponseURL']

    responseBody = {}
    responseBody['Status'] = responseStatus
    responseBody['Reason'] = reason or ('See the details in CloudWatch Log Stream: ' + context.log_stream_name)
    responseBody['PhysicalResourceId'] = physicalResourceId or context.log_stream_name
    responseBody['StackId'] = event['StackId']
    responseBody['RequestId'] = event['RequestId']
    responseBody['LogicalResourceId'] = event['LogicalResourceId']
    responseBody['NoEcho'] = noEcho
    responseBody['Data'] = responseData

    body = json.dumps(responseBody)
    logger.info("| response body:\n" + body)

    headers = {
        'content-type': '',
        'content-length': str(len(body))
    }

    try:
        request = Request(responseUrl, method='PUT', data=bytes(body, 'utf-8'), headers=headers)
        with contextlib.closing(urlopen(request)) as response:
            logger.info("| status code: " + response.reason)
    except Exception as e:
        logger.error("| unable to send response to CloudFormation")
        logger.exception(e)


#---------------------------------------------------------------------------------------------------
# check if an object exists
def extract_and_replace_markers(archive, contents_dir, markers):
    with ZipFile(archive, "r") as zip:
        zip.extractall(contents_dir)

        # replace markers for this source
        for file in zip.namelist():
            file_path = os.path.join(contents_dir, file)
            if os.path.isdir(file_path): continue
            replace_markers(file_path, markers)


def replace_markers(filename, markers):
    # convert the dict of string markers to binary markers
    replace_tokens = dict([(k.encode('utf-8'), v.encode('utf-8')) for k, v in markers.items()])

    outfile = filename + '.new'
    with open(filename, 'rb') as fi, open(outfile, 'wb') as fo:
        for line in fi:
            for token in replace_tokens:
                line = line.replace(token, replace_tokens[token])
            fo.write(line)

    # # delete the original file and rename the new one to the original
    os.remove(filename)
    os.rename(outfile, filename)


def create_metadata_args(raw_user_metadata, raw_system_metadata):
    if len(raw_user_metadata) == 0 and len(raw_system_metadata) == 0:
        return []

    format_system_metadata_key = lambda k: k.lower()
    format_user_metadata_key = lambda k: k.lower()

    system_metadata = {format_system_metadata_key(k): v for k, v in raw_system_metadata.items()}
    user_metadata = {format_user_metadata_key(k): v for k, v in raw_user_metadata.items()}

    flatten = lambda l: [item for sublist in l for item in sublist]
    system_args = flatten([[f"--{k}", v] for k, v in system_metadata.items()])
    user_args = ["--metadata", json.dumps(user_metadata, separators=(',', ':'))] if len(user_metadata) > 0 else []

    return system_args + user_args + ["--metadata-directive", "REPLACE"]
"#;

/// A .zip archive holding `entries` as the BYTES each of them carries, written in memory with
/// the maintained `zip` implementation: a layer's own tree, a deployment's source asset and the
/// provider's package are all archives of arbitrary bytes.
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

/// The statements the provider's execution role carries: the log writes every execution role
/// needs, and what the deployment's own command lines do to the two buckets.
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

/// The template the stack deploys, as the construct synthesizes it: the layer that ships the
/// CLI, the provider function whose code is the staged asset and whose memory is the smallest
/// there is, and the custom resource that provider backs — with an output publishing what `Ref`
/// resolves to for it.
fn template(role_arn: &str, staging: &str, destination: &str, function: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            LAYER: {
                "Type": "AWS::Lambda::LayerVersion",
                "Properties": {
                    "LayerName": "shipped-handler-awscli",
                    "Content": {"S3Bucket": staging, "S3Key": LAYER_KEY},
                    "CompatibleRuntimes": ["python3.11"],
                },
            },
            PROVIDER: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": function,
                    "Runtime": "python3.11",
                    "Handler": "index.handler",
                    "Role": role_arn,
                    "Timeout": 900,
                    "MemorySize": MEMORY_SIZE_MB,
                    "Layers": [{"Ref": LAYER}],
                    "Code": {"S3Bucket": staging, "S3Key": CODE_KEY},
                },
            },
            DEPLOYMENT: {
                "Type": "Custom::CDKBucketDeployment",
                "Properties": {
                    "ServiceToken": {"Fn::GetAtt": [PROVIDER, "Arn"]},
                    "SourceBucketNames": [staging],
                    "SourceObjectKeys": [ASSET_KEY],
                    "SourceMarkers": [{}],
                    "DestinationBucketName": destination,
                    "Prune": "true",
                    "OutputObjectKeys": "true",
                },
            },
        },
        "Outputs": {
            "DeploymentRef": {"Value": {"Ref": DEPLOYMENT}},
        },
    })
    .to_string()
}

/// One bucket, created through Amazon S3's own wire before any stack names it.
async fn given_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let created = s3(router, "PUT", &format!("/{bucket}"), b"").await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: expected the bucket {bucket:?} to be created, got {} with {}",
        created.status,
        created.body
    );
}

/// One object, staged through Amazon S3's own wire the way a toolkit stages an asset.
async fn given_object(router: &MultiServiceRouter, case: &str, path: &str, bytes: &[u8]) {
    let stored = s3(router, "PUT", path, bytes).await;
    assert!(
        (200..300).contains(&stored.status),
        "case {case:?}: expected {path:?} to be stored, got {} with {}",
        stored.status,
        stored.body
    );
}

/// The entries the bundled CLI's layer ships: the tool's own data tree, and the CLI's entry
/// point behind it at the path the provider runs.
fn layer_entries() -> Vec<(String, Vec<u8>)> {
    let mut held: Vec<(String, Vec<u8>)> = (0..LAYER_ENTRIES)
        .map(|index| {
            (
                format!("awscli/botocore/data/module{index:05}.json"),
                format!(
                    "{{\"module\": {index}, \"filler\": \"{}\"}}\n",
                    "x".repeat(LAYER_ENTRY_BYTES)
                )
                .into_bytes(),
            )
        })
        .collect();
    held.push(("awscli/aws".to_string(), CLI_ENTRY.to_vec()));
    held
}

/// The files the deployment's source asset carries, as the tree it publishes.
const PUBLISHED_TREE: &[(&str, &str)] = &[
    ("index.html", "<h1>deployed</h1>"),
    ("css/site.css", "body { color: teal }"),
];

/// The object the destination already holds that the source does not, which the `--delete` the
/// construct passes prunes away.
const STALE_KEY: &str = "left-behind.txt";

/// The sentence CloudFormation words a resource's failure with when no provider answer ever
/// arrives. The fixed text alone: its one variable part is the request id.
const NO_RESPONSE: &str = "CloudFormation did not receive a response from your Custom Resource.";

/// The stack as it reads once it has reached a terminal status, polled rather than slept for,
/// inside the window every suite of this crate gives a settling stack
/// ([`crate::harness::SETTLE_DEADLINE`]).
///
/// It answers whatever the stack reads at the deadline rather than asserting, because the row's
/// own assertion reports the provider's log beside the status — which is the evidence for why a
/// resource was never answered.
async fn settled(router: &MultiServiceRouter, stack: &str) -> String {
    let deadline = std::time::Instant::now() + crate::harness::SETTLE_DEADLINE;
    loop {
        let described = crate::harness::call(
            router,
            "DescribeStacks",
            &[crate::harness::member("StackName", stack)],
        )
        .await
        .1;
        let settled = !xml_text(&described, "StackStatus")
            .unwrap_or_default()
            .ends_with("_IN_PROGRESS");
        if settled || std::time::Instant::now() >= deadline {
            return described;
        }
        tokio::time::sleep(crate::harness::SETTLE_POLL_INTERVAL).await;
    }
}

/// The whole path, end to end: the construct's own provider, the layer that ships the tool it
/// runs, and the objects its command lines carried read back through Amazon S3's own API.
#[tokio::test]
async fn the_shipped_handler_settles_its_resource() {
    let case = "the handler the construct ships, under a layer larger than its memory";
    let stack = "cdk-shipped-bucket-deployment";
    let staging = "cdk-shipped-staging";
    let destination = "cdk-shipped-site";
    let function = "cdk-shipped-provider";
    let (router, _engine) = router_with_engine();
    given_bucket(&router, case, staging).await;
    given_bucket(&router, case, destination).await;
    let held = layer_entries();
    let entries: Vec<(&str, &[u8])> = held
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
        .collect();
    given_object(
        &router,
        case,
        &format!("/{staging}/{LAYER_KEY}"),
        &archive(&entries),
    )
    .await;
    given_object(
        &router,
        case,
        &format!("/{staging}/{CODE_KEY}"),
        &archive(&[("index.py", SHIPPED_HANDLER.as_bytes())]),
    )
    .await;
    let source: Vec<(&str, &[u8])> = PUBLISHED_TREE
        .iter()
        .map(|(path, text)| (*path, text.as_bytes()))
        .collect();
    given_object(
        &router,
        case,
        &format!("/{staging}/{ASSET_KEY}"),
        &archive(&source),
    )
    .await;
    given_object(
        &router,
        case,
        &format!("/{destination}/{STALE_KEY}"),
        b"published by an earlier deployment",
    )
    .await;

    let role_arn = given_role(&router, case, "cdk-shipped-role").await;
    let (code, body) = iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", "cdk-shipped-role"),
            ("PolicyName", "what-the-deployment-may-do"),
            ("PolicyDocument", &role_document(staging, destination)),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the policy to persist, got {code} {body}"
    );

    let (code, answered) = create_stack(
        &router,
        stack,
        &template(&role_arn, staging, destination, function),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} with {answered}"
    );
    let described = settled(&router, stack).await;
    let events = crate::harness::call(
        &router,
        "DescribeStackEvents",
        &[crate::harness::member("StackName", stack)],
    )
    .await
    .1;
    assert_eq!(
        xml_text(&described, "StackStatus").unwrap_or_default(),
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stack to complete on its provider's answer, got \
         {described}\n\nreasons: {:?}\n\nthe provider's log:\n{}",
        xml_texts(&events, "ResourceStatusReason"),
        logged_lines(&router, &format!("/aws/lambda/{function}"))
            .await
            .join("\n")
    );
    // Nothing in the stack's own events says the provider never answered.
    for reason in xml_texts(&events, "ResourceStatusReason") {
        assert!(
            !reason.contains(NO_RESPONSE),
            "case {case:?}: expected no resource to report an unanswered provider, got {reason:?}"
        );
    }

    // What the STORE holds: every file of the source archive, carrying its own text, and the
    // object the source does not hold pruned away — the work the provider really did.
    for (path, text) in PUBLISHED_TREE {
        let read = s3(&router, "GET", &format!("/{destination}/{path}"), b"").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the store to hold {path:?}, got {} with {}",
            read.status, read.body
        );
        assert_eq!(
            read.body, *text,
            "case {case:?}: expected {path:?} to carry the file's own text, got {:?}",
            read.body
        );
    }
    let pruned = s3(&router, "GET", &format!("/{destination}/{STALE_KEY}"), b"").await;
    assert_eq!(
        pruned.status, 404,
        "case {case:?}: expected the object the source does not hold to be pruned, got {} with {}",
        pruned.status, pruned.body
    );

    // ... and what `Ref` resolves to is the physical id that provider answered with, which is
    // the one its own handler mints.
    let outputs: std::collections::BTreeMap<String, String> = xml_texts(&described, "OutputKey")
        .into_iter()
        .zip(xml_texts(&described, "OutputValue"))
        .collect();
    let reported = outputs.get("DeploymentRef").cloned().unwrap_or_default();
    assert!(
        reported.starts_with(PHYSICAL_ID_PREFIX) && reported.len() > PHYSICAL_ID_PREFIX.len(),
        "case {case:?}: expected Ref to resolve to the id the provider answered, got {outputs:?}"
    );
}
