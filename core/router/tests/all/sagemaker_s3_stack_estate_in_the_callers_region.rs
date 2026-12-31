// SPDX-License-Identifier: CC0-1.0

//! A stack that composes an `AWS::S3::Bucket` with the SageMaker estate around it reaches
//! `CREATE_COMPLETE` in EVERY Region, on an emulator that VERIFIES request signatures.
//!
//! The rule under test: **every in-process call a deployment makes is addressed at the endpoint
//! of the Region its SigV4 credential scope names, and Amazon S3 serves a bucket at the endpoint
//! of the Region its create placed it in.** A credential scope is part of the signing key, so it
//! states which endpoint the request was built for: S3 answers a request whose scope names
//! another Region than the endpoint it reached with `AuthorizationHeaderMalformed`, and nothing
//! else. CloudFormation's resource providers — and the owning services they call, each of which
//! resolves what a declaration points at — are clients like any other, so a stack deployed
//! through a Region's endpoint installs its bucket, its execution role and its SageMaker
//! resources in that Region whatever Region that is.
//!
//! The rows differ along the one thing the rule generalises over: the Region the caller
//! addresses, including `us-east-1`, whose buckets report an EMPTY `LocationConstraint`
//! ("buckets in Region us-east-1 have a LocationConstraint of null").
//!
//! Each row drives the whole composition in its Region: a bucket holding a model artifact is
//! created through Amazon S3 itself, then a stack declares a second bucket with tags and a bucket
//! policy, the execution role that reads the artifact, the model pointing at it and the endpoint
//! configuration hosting that model. Every resource is read back from the service that OWNS it —
//! the bucket's Region from Amazon S3, the model and the configuration from SageMaker — and the
//! same bucket read, signed for another Region at the same endpoint, must still earn the header
//! refusal, so the rule is not satisfied by a Region comparison that was simply dropped.
//!
//! This suite needs four services on one engine (CloudFormation makes the calls; Amazon S3, IAM
//! and SageMaker serve them), so it lives here rather than in any one crate. Request
//! authentication is ON, as the emulator serves traffic: the Region judgement under test is only
//! made for a request whose signature this process can reproduce, so a router with authentication
//! off cannot see it.
//!
//! Assembling services costs stack, so the router is built — and the requests driven — on an
//! explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The form encoder and the XML readers this test crate writes ONCE.
use super::query_wire::{block_of, element, elements, form_encode, outputs_of, unescape};

/// Keep this at or above the size the other assembling suites use.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a row waits for its stack to reach a terminal status, and how often it looks
/// meanwhile. Generous: what is asserted is which status the stack settles at, never how fast the
/// host runs.
const TERMINAL_WAIT: Duration = Duration::from_secs(90);
/// See [`TERMINAL_WAIT`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The statuses a `CreateStack` settles at, as `StackStatus` spells them
/// (`smithy_query(query="shape", shape="StackStatus")`).
const TERMINAL_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
];

/// The account id every ARN this emulator mints carries.
const ACCOUNT_ID: &str = "000000000000";

/// The key the model artifact is stored under, and the bytes standing in for it.
const ARTIFACT_KEY: &str = "artifacts/model.tar.gz";
/// See [`ARTIFACT_KEY`].
const ARTIFACT_BYTES: &[u8] = b"a model artifact";

/// The image the declared container is pulled from.
const CONTAINER_IMAGE: &str = "000000000000.dkr.ecr.us-east-1.amazonaws.com/inference:1";

/// The variant the endpoint configuration hosts its model on.
const VARIANT: &str = "AllTraffic";

/// The code Amazon S3 answers a request whose credential scope names another Region than the
/// endpoint it reached, and the status it carries.
const MALFORMED_CODE: &str = "AuthorizationHeaderMalformed";
/// See [`MALFORMED_CODE`].
const MALFORMED_STATUS: u16 = 400;

/// The sentence that refusal carries, spelled out here rather than read from the emulator's own
/// constants, so this suite pins AWS's wording and not the implementation's.
fn wrong_region_message(signed_for: &str, expected: &str) -> String {
    format!(
        "The authorization header is malformed; the region '{signed_for}' is wrong; expecting \
         '{expected}'"
    )
}

/// The emulator this suite drives: the four services over one engine, and the key pair every call
/// it makes is signed with. The secret signs and is written nowhere.
struct Emulator {
    router: MultiServiceRouter,
    key_id: String,
    secret: String,
}

/// One request a call below sends: the endpoint it is addressed to, the signing name and Region it
/// is signed for, and the method, path, headers and bytes its protocol gives it.
struct Call<'a> {
    host: String,
    signing_name: &'a str,
    region: &'a str,
    method: &'a str,
    path: String,
    headers: Vec<(&'a str, String)>,
    body: Vec<u8>,
}

impl Emulator {
    /// One signed request, answering the status and the body as answered.
    async fn send(&self, call: Call<'_>) -> (u16, String) {
        let mut builder = http::Request::builder()
            .method(call.method)
            .uri(format!("https://{}{}", call.host, call.path))
            .header("host", &call.host);
        for (name, value) in &call.headers {
            builder = builder.header(*name, value);
        }
        // The digest the service verifies the body against, as an Amazon S3 client states it.
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&call.body));
        builder = builder.header("x-amz-content-sha256", digest);
        let built = builder
            .body(call.body)
            .expect("the test request is well formed");
        let signed = super::sigv4_request_signing::signed_request(
            built,
            call.signing_name,
            call.region,
            &self.key_id,
            &self.secret,
        );
        let (parts, payload) = signed.into_parts();
        let request = http::Request::from_parts(parts, Bytes::from(payload));
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).into_owned())
    }

    /// One CloudFormation action over its `awsQuery` wire, signed for `region`.
    async fn cloudformation(
        &self,
        region: &str,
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
        self.send(Call {
            host: format!("cloudformation.{region}.amazonaws.com"),
            signing_name: "cloudformation",
            region,
            method: "POST",
            path: "/".to_string(),
            headers: vec![(
                "content-type",
                "application/x-www-form-urlencoded".to_string(),
            )],
            body: body.into_bytes(),
        })
        .await
    }

    /// One SageMaker operation over its `awsJson1_1` wire, signed for `region`.
    async fn sagemaker(&self, region: &str, operation: &str, request: &Value) -> (u16, Value) {
        let (status, body) = self
            .send(Call {
                host: format!("api.sagemaker.{region}.amazonaws.com"),
                signing_name: "sagemaker",
                region,
                method: "POST",
                path: "/".to_string(),
                headers: vec![
                    ("content-type", "application/x-amz-json-1.1".to_string()),
                    ("x-amz-target", format!("SageMaker.{operation}")),
                ],
                body: request.to_string().into_bytes(),
            })
            .await;
        let document: Value = serde_json::from_str(&body).unwrap_or(Value::String(body));
        (status, document)
    }

    /// One Amazon S3 request at `endpoint_region`'s own endpoint, signed for `signed_region` —
    /// the two differ only where a case is about the Region a call was built for.
    async fn s3(
        &self,
        endpoint_region: &str,
        signed_region: &str,
        method: &str,
        path: &str,
        body: Vec<u8>,
    ) -> (u16, String) {
        self.send(Call {
            host: format!("s3.{endpoint_region}.amazonaws.com"),
            signing_name: "s3",
            region: signed_region,
            method,
            path: path.to_string(),
            headers: Vec::new(),
            body,
        })
        .await
    }

    /// The stack's status, polled until it is terminal or [`TERMINAL_WAIT`] passes — the wait a
    /// client makes on a stack. The CONDITION is what is waited for, never a span.
    async fn settled_stack(&self, case: &str, region: &str, stack_id: &str) -> String {
        let deadline = Instant::now() + TERMINAL_WAIT;
        loop {
            let (status, body) = self
                .cloudformation(region, "DescribeStacks", &[("StackName", stack_id)])
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeStacks must answer, got {status} with body {body}"
            );
            let reported = element(&body, "StackStatus");
            if TERMINAL_STATUSES.contains(&reported.as_str()) {
                return reported;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stack must reach a terminal status, last reported {reported:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Every `ResourceStatusReason` the stack's events carry, for the failure message of a row
    /// that did not reach `CREATE_COMPLETE`.
    async fn failure_reasons(&self, region: &str, stack_id: &str) -> Vec<String> {
        let (_, body) = self
            .cloudformation(region, "DescribeStackEvents", &[("StackName", stack_id)])
            .await;
        elements(&body, "ResourceStatusReason")
    }
}

/// The `CreateBucket` payload that places a bucket in `region`: the location constraint, and no
/// body at all for the Region an unspecified constraint stands for.
fn placement(region: &str) -> Vec<u8> {
    match region == "us-east-1" {
        true => Vec::new(),
        false => format!(
            "<CreateBucketConfiguration \
             xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><LocationConstraint>{region}\
             </LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    }
}

/// The names one row deploys under, each carrying its Region so two rows never name one resource.
struct Names {
    /// The bucket holding the model artifact, created through Amazon S3 before the stack.
    artifacts: String,
    /// The bucket the STACK declares, which the endpoint configuration captures into.
    data: String,
    role: String,
    model: String,
    config: String,
    stack: String,
}

impl Names {
    fn of(region: &str) -> Self {
        Self {
            artifacts: format!("sagemaker-artifacts-{region}"),
            data: format!("sagemaker-capture-{region}"),
            role: format!("sagemaker-execution-{region}"),
            model: format!("sagemaker-model-{region}"),
            config: format!("sagemaker-config-{region}"),
            stack: format!("sagemaker-estate-{region}"),
        }
    }

    /// The `s3://` URI the model's artifact is declared at.
    fn artifact_uri(&self) -> String {
        format!("s3://{}/{ARTIFACT_KEY}", self.artifacts)
    }

    /// The ARN the role the stack declares carries.
    fn role_arn(&self) -> String {
        format!("arn:aws:iam::{ACCOUNT_ID}:role/{}", self.role)
    }
}

/// The template a row deploys: the capture bucket with tags and a policy letting the execution
/// role write there, that role — granted the read of the artifact the model points at — the model
/// itself, and the endpoint configuration hosting it.
fn template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a SageMaker model over an S3 artifact, with its capture bucket",
        "Resources": {
            "DataBucket": {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "BucketName": names.data,
                    "Tags": [{ "Key": "Purpose", "Value": "inference-capture" }]
                }
            },
            "ExecutionRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "sagemaker.amazonaws.com" },
                            "Action": "sts:AssumeRole"
                        }]
                    },
                    "Policies": [{
                        "PolicyName": "read-model-artifacts",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["s3:GetObject", "s3:ListBucket"],
                                "Resource": [
                                    format!("arn:aws:s3:::{}", names.artifacts),
                                    format!("arn:aws:s3:::{}/*", names.artifacts)
                                ]
                            }]
                        }
                    }]
                }
            },
            "CapturePolicy": {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": { "Ref": "DataBucket" },
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "AllowCaptureWrites",
                            "Effect": "Allow",
                            "Principal": { "AWS": { "Fn::GetAtt": ["ExecutionRole", "Arn"] } },
                            "Action": "s3:PutObject",
                            "Resource": { "Fn::Sub": "${DataBucket.Arn}/*" }
                        }]
                    }
                }
            },
            "Model": {
                "Type": "AWS::SageMaker::Model",
                "Properties": {
                    "ModelName": names.model,
                    "ExecutionRoleArn": { "Fn::GetAtt": ["ExecutionRole", "Arn"] },
                    "PrimaryContainer": {
                        "Image": CONTAINER_IMAGE,
                        "ModelDataUrl": names.artifact_uri()
                    }
                }
            },
            "Config": {
                "Type": "AWS::SageMaker::EndpointConfig",
                "Properties": {
                    "EndpointConfigName": names.config,
                    "ProductionVariants": [{
                        "VariantName": VARIANT,
                        "ModelName": { "Fn::GetAtt": ["Model", "ModelName"] },
                        "InstanceType": "ml.m5.large",
                        "InitialInstanceCount": 1,
                        "InitialVariantWeight": 1
                    }],
                    "DataCaptureConfig": {
                        "EnableCapture": true,
                        "InitialSamplingPercentage": 100,
                        "DestinationS3Uri": format!("s3://{}/capture", names.data),
                        "CaptureOptions": [{ "CaptureMode": "Input" }]
                    }
                }
            }
        },
        "Outputs": {
            "BucketName": { "Value": { "Ref": "DataBucket" } },
            "RoleArn": { "Value": { "Fn::GetAtt": ["ExecutionRole", "Arn"] } },
            "ModelArn": { "Value": { "Ref": "Model" } },
            "ModelName": { "Value": { "Fn::GetAtt": ["Model", "ModelName"] } },
            "ConfigName": { "Value": { "Fn::GetAtt": ["Config", "EndpointConfigName"] } }
        }
    })
    .to_string()
}

/// One row: the Region the whole composition is deployed in, and the `LocationConstraint` a bucket
/// of that Region reports.
struct Row {
    case: &'static str,
    region: &'static str,
    /// Empty for `us-east-1`, whose buckets carry no location constraint at all.
    location: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region whose buckets report no location constraint",
        region: "us-east-1",
        location: "",
    },
    Row {
        case: "the Region of the reported deployment",
        region: "us-west-2",
        location: "us-west-2",
    },
    Row {
        case: "a Region on another continent",
        region: "eu-central-1",
        location: "eu-central-1",
    },
];

/// The Region a row holds its bucket read against: one that is NOT the row's own, so the same read
/// at the same endpoint states a Region the endpoint cannot have signed for.
fn another_region(region: &str) -> &'static str {
    match region == "us-east-1" {
        true => "ap-southeast-2",
        false => "us-east-1",
    }
}

/// RULE: a stack composing an `AWS::S3::Bucket` with the SageMaker estate around it reaches
/// `CREATE_COMPLETE` in the Region its caller addressed, and every resource it reports created is
/// one the owning service answers for there — while the same call signed for another Region still
/// earns `AuthorizationHeaderMalformed`.
#[test]
fn a_sagemaker_estate_over_s3_completes_in_the_region_it_is_deployed_in() {
    std::thread::Builder::new()
        .name("sagemaker-s3-stack-regions".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// Every row against one emulator: the four services over a single engine, with request
/// authentication ON.
async fn drive() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(engine),
    );
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let emulator = Emulator {
        router,
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    for row in ROWS {
        drive_row(&emulator, row).await;
    }
}

/// One row: the artifact in its own bucket, the stack over it, and the read-back of everything the
/// stack reported created.
async fn drive_row(emulator: &Emulator, row: &Row) {
    let case = row.case;
    let region = row.region;
    let names = Names::of(region);

    // The artifact the model points at, in a bucket Amazon S3 itself placed in this Region.
    let (status, created) = emulator
        .s3(
            region,
            region,
            "PUT",
            &format!("/{}", names.artifacts),
            placement(region),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateBucket in {region} must answer 200, got {status} with body {created}"
    );
    let (status, stored) = emulator
        .s3(
            region,
            region,
            "PUT",
            &format!("/{}/{ARTIFACT_KEY}", names.artifacts),
            ARTIFACT_BYTES.to_vec(),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutObject of the artifact must answer 200, got {status} with body {stored}"
    );

    // The stack, deployed through this Region's own CloudFormation endpoint.
    let body = template(&names);
    let (status, answered) = emulator
        .cloudformation(
            region,
            "CreateStack",
            &[
                ("StackName", &names.stack),
                ("TemplateBody", &body),
                ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must be accepted, got {status} with body {answered}"
    );
    let stack_id = element(&answered, "StackId");
    assert!(
        !stack_id.is_empty(),
        "case {case:?}: CreateStack must report a StackId, got {answered}"
    );

    let settled = emulator.settled_stack(case, region, &stack_id).await;
    if settled != "CREATE_COMPLETE" {
        let reasons = emulator.failure_reasons(region, &stack_id).await;
        panic!(
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?} with reasons \
             {reasons:?}"
        );
    }

    let (status, described) = emulator
        .cloudformation(region, "DescribeStacks", &[("StackName", &stack_id)])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStacks must answer, got {status} with body {described}"
    );
    let outputs = outputs_of(&described);
    let model_arn = format!("arn:aws:sagemaker:{region}:{ACCOUNT_ID}:model/{}", names.model);
    for (output, expected) in [
        ("BucketName", names.data.clone()),
        ("RoleArn", names.role_arn()),
        ("ModelArn", model_arn.clone()),
        ("ModelName", names.model.clone()),
        ("ConfigName", names.config.clone()),
    ] {
        assert_eq!(
            outputs.get(output).map(String::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the stack to publish {output} {expected:?}, got {outputs:?}"
        );
    }

    // The bucket the stack declared is in this Region, and Amazon S3 says so at its endpoint.
    let (status, located) = emulator
        .s3(region, region, "GET", &format!("/{}?location", names.data), Vec::new())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetBucketLocation must answer, got {status} with body {located}"
    );
    let reported = block_of(&located, "LocationConstraint")
        .unwrap_or_default()
        .trim()
        .to_string();
    assert_eq!(
        reported, row.location,
        "case {case:?}: expected LocationConstraint {:?}, got {reported:?} in {located}",
        row.location
    );

    // The model exists in SageMaker, pointing at the artifact and running as the declared role.
    let (status, model) = emulator
        .sagemaker(region, "DescribeModel", &json!({ "ModelName": names.model }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeModel must answer 200, got {status} with body {model}"
    );
    assert_eq!(
        model["ModelArn"].as_str(),
        Some(model_arn.as_str()),
        "case {case:?}: expected the model ARN {model_arn:?}, got {model}"
    );
    assert_eq!(
        model["ExecutionRoleArn"].as_str(),
        Some(names.role_arn().as_str()),
        "case {case:?}: expected the declared execution role, got {model}"
    );
    assert_eq!(
        model["PrimaryContainer"]["ModelDataUrl"].as_str(),
        Some(names.artifact_uri().as_str()),
        "case {case:?}: expected the declared model artifact, got {model}"
    );

    // ...and so does the endpoint configuration hosting it.
    let (status, config) = emulator
        .sagemaker(
            region,
            "DescribeEndpointConfig",
            &json!({ "EndpointConfigName": names.config }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeEndpointConfig must answer 200, got {status} with body {config}"
    );
    assert_eq!(
        config["EndpointConfigArn"].as_str(),
        Some(
            format!(
                "arn:aws:sagemaker:{region}:{ACCOUNT_ID}:endpoint-config/{}",
                names.config
            )
            .as_str()
        ),
        "case {case:?}: expected the configuration's ARN in {region}, got {config}"
    );
    assert_eq!(
        config["ProductionVariants"][0]["ModelName"].as_str(),
        Some(names.model.as_str()),
        "case {case:?}: expected the variant to host the stack's model, got {config}"
    );

    // The Region comparison is still made: the SAME read at the SAME endpoint, signed for another
    // Region, is refused for its authorization header and names both Regions.
    let other = another_region(region);
    let (status, refused) = emulator
        .s3(region, other, "GET", &format!("/{}?location", names.data), Vec::new())
        .await;
    assert_eq!(
        status, MALFORMED_STATUS,
        "case {case:?}: a read signed for {other} must be refused, got {status} with body {refused}"
    );
    assert_eq!(
        block_of(&refused, "Code").map(str::trim),
        Some(MALFORMED_CODE),
        "case {case:?}: expected the {MALFORMED_CODE:?} code, got {refused}"
    );
    // The document ESCAPES the quotation marks the sentence puts round each Region, so the text
    // is read back as the sentence rather than as the markup it travelled in.
    let message = block_of(&refused, "Message").map(|text| unescape(text.trim()));
    assert_eq!(
        message.as_deref(),
        Some(wrong_region_message(other, region).as_str()),
        "case {case:?}: expected the sentence naming both Regions, got {refused}"
    );
}
