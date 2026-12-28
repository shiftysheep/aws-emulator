// SPDX-License-Identifier: CC0-1.0

//! A stack that declares an encrypted, public-access-blocked `AWS::S3::Bucket` with an
//! SSL-enforcing `AWS::S3::BucketPolicy` reaches `CREATE_COMPLETE` in EVERY Region, on an
//! emulator that VERIFIES request signatures.
//!
//! The rule under test: **a client addresses the REGIONAL endpoint of the Region its
//! credential scope names.** A SigV4 credential scope is part of the signing key, so it states
//! which endpoint the request was built for: Amazon S3 answers a request whose scope names
//! another Region than the endpoint it reached with `AuthorizationHeaderMalformed`, and a
//! request addressed at another Region's endpoint than the bucket's own with a redirect to the
//! bucket's Region. CloudFormation's resource providers are clients like any other — they call
//! the owning service for the stack's own Region — so every call they make is addressed at the
//! endpoint of the Region it signs for, and a stack deployed through a Region's endpoint
//! installs its resources there whatever Region that is.
//!
//! The rows differ along the one thing the rule generalises over: the Region the stack is
//! deployed in, including `us-east-1`, whose buckets report an EMPTY `LocationConstraint`
//! ("buckets in Region us-east-1 have a LocationConstraint of null").
//!
//! Each row reads back, through Amazon S3's own operations, the three things the template
//! declared: the bucket's Region (`GetBucketLocation`), its default encryption
//! (`GetBucketEncryption`) and its policy (`GetBucketPolicy`) — the sub-resource calls the
//! provider makes AFTER the bucket exists, which are the calls a wrongly addressed endpoint
//! refuses.
//!
//! This suite needs TWO services on one engine (CloudFormation makes the calls, Amazon S3
//! serves them), so it lives here rather than in either crate. Request authentication is ON, as
//! the emulator serves traffic: the Region judgement under test is only made for a request
//! whose signature this process can reproduce, so a router with authentication off cannot see
//! it.
//!
//! Assembling services costs stack, so the router is built — and the requests driven — on an
//! explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The form encoder and the XML readers this test crate writes ONCE.
use super::query_wire::{block_of, element, form_encode, opt_element, outputs_of};

/// Keep this at or above the size the other assembling suites use.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a row waits for the stack to reach a terminal status, and how often it looks
/// meanwhile. Generous: what is asserted is which status the stack settles at, never how fast
/// the host runs.
const TERMINAL_WAIT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The statuses a `CreateStack` settles at, as `StackStatus` spells them
/// (`smithy_query(query="shape", shape="StackStatus")`).
const TERMINAL_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
];

/// The logical ids the template below gives its two resources, the parameter the bucket's name
/// comes from, and the output the stack publishes the bucket's name under.
const BUCKET_ID: &str = "CsvBucket";
const POLICY_ID: &str = "EnforceSslPolicy";
const NAME_PARAMETER: &str = "BucketName";
const NAME_OUTPUT: &str = "CsvBucketName";

/// The one server-side encryption algorithm the template asks for, as
/// `ServerSideEncryptionByDefault$SSEAlgorithm` spells it.
const ALGORITHM: &str = "AES256";

/// The condition key the bucket policy denies on, which the read-back policy must still carry.
const SECURE_TRANSPORT: &str = "aws:SecureTransport";

/// The key pair this process publishes once request authentication is on. Every call below is
/// signed with it, the way an SDK signs; the secret is used to sign and written nowhere.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// Sign `request` for `signing_name` in `region`, through the ONE signer this test crate
    /// holds.
    fn sign(
        &self,
        request: http::Request<Vec<u8>>,
        signing_name: &str,
        region: &str,
    ) -> http::Request<Vec<u8>> {
        super::sigv4_request_signing::signed_request(
            request,
            signing_name,
            region,
            &self.key_id,
            &self.secret,
        )
    }
}

/// The emulator this suite drives: the two services over one engine, and the key pair every
/// call it makes is signed with.
struct Emulator {
    router: MultiServiceRouter,
    signer: Signer,
}

impl Emulator {
    /// One signed request against the regional endpoint of `signing_name`, answering the status
    /// and the body as answered.
    ///
    /// `form` is the `awsQuery` form body a control-plane action sends, and `None` is the
    /// empty-bodied `GET` every read below makes — the only two request shapes this suite has.
    async fn send(
        &self,
        signing_name: &str,
        region: &str,
        method: &str,
        path: &str,
        form: Option<Vec<u8>>,
    ) -> (u16, String) {
        let host = format!("{signing_name}.{region}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host);
        if form.is_some() {
            builder = builder.header("content-type", "application/x-www-form-urlencoded");
        }
        let body = form.unwrap_or_default();
        // The digest the service verifies the body against, as an Amazon S3 client states it.
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        builder = builder.header("x-amz-content-sha256", digest);
        let built = builder.body(body).expect("the test request is well formed");
        let signed = self.signer.sign(built, signing_name, region);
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
        self.send(
            "cloudformation",
            region,
            "POST",
            "/",
            Some(body.into_bytes()),
        )
        .await
    }

    /// One Amazon S3 read of a bucket's sub-resource: `GET /<bucket>?<sub_resource>`, signed for
    /// `region` and addressed at that Region's own endpoint.
    async fn s3_read(&self, region: &str, bucket: &str, sub_resource: &str) -> (u16, String) {
        self.send("s3", region, "GET", &format!("/{bucket}?{sub_resource}"), None)
            .await
    }

    /// The stack's status, polled until it is terminal or [`TERMINAL_WAIT`] passes — the wait a
    /// client makes on a stack.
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
                "case {case:?}: the stack must reach a terminal status, last reported \
                 {reported:?}"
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
        super::query_wire::elements(&body, "ResourceStatusReason")
    }
}

/// The template every row deploys: a named bucket with default encryption and every public
/// access block on, and a bucket policy denying every S3 action over an insecure transport —
/// the ordinary CloudFormation S3 source-bucket declaration.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an encrypted, public-access-blocked bucket and its SSL-enforcing policy",
        "Parameters": { NAME_PARAMETER: { "Type": "String" } },
        "Resources": {
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "BucketName": { "Ref": NAME_PARAMETER },
                    "BucketEncryption": {
                        "ServerSideEncryptionConfiguration": [
                            { "ServerSideEncryptionByDefault": { "SSEAlgorithm": ALGORITHM } }
                        ]
                    },
                    "PublicAccessBlockConfiguration": {
                        "BlockPublicAcls": true,
                        "BlockPublicPolicy": true,
                        "IgnorePublicAcls": true,
                        "RestrictPublicBuckets": true
                    }
                }
            },
            POLICY_ID: {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": { "Ref": BUCKET_ID },
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "DenyInsecureTransport",
                            "Effect": "Deny",
                            "Principal": "*",
                            "Action": "s3:*",
                            "Resource": [
                                { "Fn::GetAtt": [BUCKET_ID, "Arn"] },
                                { "Fn::Sub": format!("${{{BUCKET_ID}.Arn}}/*") }
                            ],
                            "Condition": { "Bool": { SECURE_TRANSPORT: "false" } }
                        }]
                    }
                }
            }
        },
        "Outputs": { NAME_OUTPUT: { "Value": { "Ref": BUCKET_ID } } }
    })
    .to_string()
}

/// One row: the Region the stack is deployed in, and the `LocationConstraint` a bucket of that
/// Region reports.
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
        case: "a Region of the same partition addressed by its own endpoint",
        region: "us-west-2",
        location: "us-west-2",
    },
    Row {
        case: "a Region on another continent",
        region: "eu-central-1",
        location: "eu-central-1",
    },
];

/// RULE: a stack deployed through a Region's endpoint installs its bucket and bucket policy in
/// that Region, reaching `CREATE_COMPLETE`, and Amazon S3 reports the bucket's Region, its
/// declared encryption and its declared policy back — because every call the provider makes is
/// addressed at the endpoint of the Region it signs for.
#[test]
fn a_bucket_stack_completes_in_the_region_it_is_deployed_in() {
    std::thread::Builder::new()
        .name("cfn-bucket-stack-regions".to_string())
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

/// Every row against one emulator: CloudFormation and Amazon S3 over a single engine, with
/// request authentication ON.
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
        engine,
    ));
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let emulator = Emulator {
        router,
        signer: Signer {
            key_id: published.access_key_id.clone(),
            secret: published.secret_access_key.clone(),
        },
    };

    let body = template();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack_name = format!("csv-source-{index}");
        let bucket = format!("csv-source-{}-{index}", row.region);

        let (status, answered) = emulator
            .cloudformation(
                row.region,
                "CreateStack",
                &[
                    ("StackName", &stack_name),
                    ("TemplateBody", &body),
                    ("Parameters.member.1.ParameterKey", NAME_PARAMETER),
                    ("Parameters.member.1.ParameterValue", &bucket),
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

        let settled = emulator.settled_stack(case, row.region, &stack_id).await;
        if settled != "CREATE_COMPLETE" {
            let reasons = emulator.failure_reasons(row.region, &stack_id).await;
            panic!(
                "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?} with \
                 reasons {reasons:?}"
            );
        }

        // The bucket the stack published, which is the name the template parameter carried.
        let (status, described) = emulator
            .cloudformation(row.region, "DescribeStacks", &[("StackName", &stack_id)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer, got {status} with body {described}"
        );
        let outputs = outputs_of(&described);
        assert_eq!(
            outputs.get(NAME_OUTPUT).map(String::as_str),
            Some(bucket.as_str()),
            "case {case:?}: the stack must publish the declared bucket name, got {outputs:?}"
        );

        // The bucket is in the Region the stack was deployed in...
        let (status, located) = emulator.s3_read(row.region, &bucket, "location").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketLocation must answer, got {status} with body {located}"
        );
        // Read through the reader that admits an attribute on the tag: the element is this
        // answer's own ROOT, which the serializer writes with its XML namespace.
        let reported = block_of(&located, "LocationConstraint")
            .unwrap_or_default()
            .trim()
            .to_string();
        assert_eq!(
            reported, row.location,
            "case {case:?}: expected LocationConstraint {:?}, got {reported:?} in {located}",
            row.location
        );

        // ...it carries the default encryption the template declared...
        let (status, encryption) = emulator.s3_read(row.region, &bucket, "encryption").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketEncryption must answer, got {status} with body {encryption}"
        );
        let algorithm = opt_element(&encryption, "SSEAlgorithm").unwrap_or_default();
        assert_eq!(
            algorithm, ALGORITHM,
            "case {case:?}: expected SSEAlgorithm {ALGORITHM:?}, got {algorithm:?} in {encryption}"
        );

        // ...every public access block the template asked for...
        let (status, blocked) = emulator
            .s3_read(row.region, &bucket, "publicAccessBlock")
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPublicAccessBlock must answer, got {status} with body {blocked}"
        );
        for flag in [
            "BlockPublicAcls",
            "BlockPublicPolicy",
            "IgnorePublicAcls",
            "RestrictPublicBuckets",
        ] {
            let reported = opt_element(&blocked, flag).unwrap_or_default();
            assert_eq!(
                reported, "true",
                "case {case:?}: expected {flag} true, got {reported:?} in {blocked}"
            );
        }

        // ...and the policy the second resource attached to it.
        let (status, policy) = emulator.s3_read(row.region, &bucket, "policy").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketPolicy must answer, got {status} with body {policy}"
        );
        let document: Value = serde_json::from_str(&policy).unwrap_or(Value::Null);
        let condition = document
            .pointer("/Statement/0/Condition/Bool")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            condition,
            json!({ SECURE_TRANSPORT: "false" }),
            "case {case:?}: expected the declared transport condition, got {policy}"
        );
    }
}
