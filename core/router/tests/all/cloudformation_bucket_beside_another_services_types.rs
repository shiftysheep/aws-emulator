// SPDX-License-Identifier: CC0-1.0

//! A plain `AWS::S3::Bucket` declared BESIDE the resource types of another service deploys: the
//! bucket resource reaches `CREATE_COMPLETE`, Amazon S3 really holds the bucket in the stack's
//! own Region, the resource that reads it through `Ref` is created with that bucket name, and
//! deleting the stack takes all of them away again.
//!
//! The rule under test: **CloudFormation deploys a declaration by calling the service that owns
//! the type as a client of that service's endpoint for the STACK's own Region, signing each call
//! for that Region — so a resource a template declares is created in the Region the stack is
//! deployed in, whatever Region that is and whatever other services' types are declared beside
//! it.** An `AWS::S3::Bucket` carrying nothing but a `BucketName` is the plainest declaration of
//! that type: the provider calls `CreateBucket` for the named bucket in the stack's Region (with
//! `CreateBucketConfiguration$LocationConstraint` set to it for every Region but the one whose
//! buckets report none), propagates the stack's tags to it with `PutBucketTagging`, and the
//! resource reaches `CREATE_COMPLETE` with `Ref` returning the bucket name.
//!
//! Three crates have to agree for that to hold — CloudFormation makes the calls, Amazon S3 serves
//! the bucket ones and Amazon IVS real-time the recording-configuration ones — so the suite lives
//! here rather than in any one of them.
//!
//! Request authentication is ON, as the emulator serves traffic. It has to be: Amazon S3 holds a
//! request's SigV4 credential scope against the Region of the endpoint it reached, and it makes
//! that judgement only for a credential whose secret this process published — so on a router with
//! authentication off no provider call is judged on its Region at all and a row could not see a
//! Region gate that refuses the stack's own Region. What a suite over a stack of S3 resources
//! ALONE cannot see is what is new here: the bucket declared BESIDE another service's types, with
//! that service's resource reading the bucket through `Ref`, which is the shape the documented
//! recording estate has.
//!
//! The rows differ along what the rule generalises over: the Region the stack is deployed in
//! (including the one whose buckets carry an EMPTY `LocationConstraint`), and whether the template
//! spells the bucket's name or leaves it to CloudFormation. Every row declares the bucket beside
//! five `AWS::IVS::*` real-time types, one of which — the storage configuration the documented
//! recording estate puts in the same stack — names the bucket through `Ref`, so a bucket resource
//! that failed would take the whole stack down with it.
//!
//! Nothing here waits out a span: each stack is polled until it rests in a terminal status or a
//! generous deadline passes. Assembling services costs stack, so the router is built — and the
//! requests driven — on an explicitly sized thread.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The form encoder and the XML readers this test crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{
    block_of, elements, form_encode, opt_element, outputs_of, pairs_of, physical_ids_of, tag_set_of,
};

/// Keep this at or above the size the other assembling suites use.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a wait for a stack to settle may run before the suite calls it a failure. Generous by
/// design: what the rows are about is WHICH status the stack rests in, not how fast the host
/// reached it.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait before looking at the stack again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The terminal statuses the rows name, as `StackStatus`/`ResourceStatus` spell them.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The error code CloudFormation refuses a request naming a stack it cannot resolve with — the
/// answer a deleted stack's name earns, which is how a finished deletion reads to a client that
/// holds only the name.
const VALIDATION_ERROR: &str = "ValidationError";

/// The error code Amazon IVS real-time answers for a resource it does not hold.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code Amazon S3 answers for a bucket it does not hold.
const NO_SUCH_BUCKET: &str = "NoSuchBucket";

/// The stack-level tag every row supplies, which CloudFormation propagates to each resource it
/// provisions — the `PutBucketTagging` the bucket's create makes after the bucket exists.
const STACK_TAG: (&str, &str) = ("owner", "broadcast");

/// A public key in the PEM `PUBLIC KEY` block an `AWS::IVS::PublicKey` declares its material as:
/// one P-256 (`id-ecPublicKey`) `SubjectPublicKeyInfo`.
const PUBLIC_KEY_MATERIAL: &str = "-----BEGIN PUBLIC KEY-----\n\
     MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEEVs/o5+uQbTjL3chynL4wXgUg2R9\n\
     q9UU8I5mEovUf86QZ7kOBIjJwqnzD1omageEHWwHdBO6B+dFabmdT9POxg==\n\
     -----END PUBLIC KEY-----\n";

/// WHERE one request goes: the signing name its credential scope names, the host prefix of the
/// endpoint it is addressed at (which is not always that signing name — the real-time surface
/// signs as `ivs`), the Region of both, and the request line and media type its protocol takes.
struct Call<'a> {
    signing_name: &'a str,
    host_prefix: &'a str,
    region: &'a str,
    method: &'a str,
    path: &'a str,
    content_type: Option<&'a str>,
}

/// The emulator one row drives: the three services over one engine, and the key pair this process
/// published when authentication was turned on. The secret is used to sign and written nowhere.
struct Emulator {
    router: MultiServiceRouter,
    key_id: String,
    secret: String,
}

impl Emulator {
    /// The three services this suite exercises, mounted on ONE engine exactly as
    /// `core/router/src/lib.rs` mounts them, with request authentication ON.
    fn build() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_ivsrealtime_amazoninteractivevideoservicerealtime::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        let published = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning authentication on publishes this process's keys");
        Self {
            router,
            key_id: published.access_key_id.clone(),
            secret: published.secret_access_key.clone(),
        }
    }

    /// One SIGNED request against the regional endpoint `call` names, answering the status and the
    /// body as answered. Signed through the ONE signer this test crate holds
    /// (`tests/all/sigv4_request_signing.rs`).
    async fn send(&self, call: Call<'_>, body: Vec<u8>) -> (u16, Vec<u8>) {
        let host = format!("{}.{}.amazonaws.com", call.host_prefix, call.region);
        let mut builder = http::Request::builder()
            .method(call.method)
            .uri(format!("https://{host}{}", call.path))
            .header("host", &host);
        if let Some(media_type) = call.content_type {
            builder = builder.header("content-type", media_type);
        }
        // The digest the service verifies the body against, as an Amazon S3 client states it.
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        builder = builder.header("x-amz-content-sha256", digest);
        let built = builder.body(body).expect("the test request is well formed");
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
        (status, response.body().to_vec())
    }

    /// One CloudFormation action over its awsQuery wire, signed for `region`.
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
        let (status, answered) = self
            .send(
                Call {
                    signing_name: "cloudformation",
                    host_prefix: "cloudformation",
                    region,
                    method: "POST",
                    path: "/",
                    content_type: Some("application/x-www-form-urlencoded"),
                },
                body.into_bytes(),
            )
            .await;
        (status, String::from_utf8_lossy(&answered).into_owned())
    }

    /// One Amazon IVS real-time operation over its restJson1 wire: `POST /<Operation>`, signed for
    /// `region`. That surface signs as `ivs`, the name it shares with the low-latency one, and is
    /// told apart from it by the path.
    async fn ivs(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let (status, answered) = self
            .send(
                Call {
                    signing_name: "ivs",
                    host_prefix: "ivsrealtime",
                    region,
                    method: "POST",
                    path: &format!("/{operation}"),
                    content_type: Some("application/json"),
                },
                serde_json::to_vec(body).expect("the body serializes"),
            )
            .await;
        let document = if answered.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&answered).unwrap_or(Value::Null)
        };
        (status, document)
    }

    /// One Amazon S3 read of a bucket or of one of its sub-resources: `GET /<bucket>?<query>`,
    /// addressed at and signed for `region` — the read a client holding the bucket name makes.
    async fn s3_read(&self, region: &str, bucket: &str, sub_resource: &str) -> (u16, String) {
        let (status, answered) = self
            .send(
                Call {
                    signing_name: "s3",
                    host_prefix: "s3",
                    region,
                    method: "GET",
                    path: &format!("/{bucket}?{sub_resource}"),
                    content_type: None,
                },
                Vec::new(),
            )
            .await;
        (status, String::from_utf8_lossy(&answered).into_owned())
    }

    /// The stack as `DescribeStacks` answers it once it rests in a terminal status — looked at
    /// again until it does or [`TERMINAL_DEADLINE`] passes, so what the suite asserts never turns
    /// on how fast the host ran.
    async fn settled_stack(&self, case: &str, region: &str, stack: &str) -> String {
        let deadline = Instant::now() + TERMINAL_DEADLINE;
        loop {
            let (code, described) = self
                .cloudformation(region, "DescribeStacks", &[("StackName", stack)])
                .await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeStacks must answer 200 for {stack}, got {code} {described}"
            );
            let reported = opt_element(&described, "StackStatus").unwrap_or_default();
            if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
                return described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {stack} to rest in a terminal status within \
                 {TERMINAL_DEADLINE:?}, last read {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Wait out a DELETION: `DescribeStacks` either reports the stack at `DELETE_COMPLETE` or
    /// REFUSES the name — `ValidationError` with the "does not exist" sentence naming it, which
    /// is what a deleted stack's name earns — and anything else terminal is a deletion that did
    /// not finish, reported with the reasons its events carry. Only those two answers end the
    /// wait: any other refusal, and a 200 carrying no status at all, keeps polling, so the reads
    /// that follow cannot race a teardown that never ran.
    async fn settled_deletion(&self, case: &str, region: &str, stack: &str) {
        let deadline = Instant::now() + TERMINAL_DEADLINE;
        loop {
            let (code, described) = self
                .cloudformation(region, "DescribeStacks", &[("StackName", stack)])
                .await;
            let reported = opt_element(&described, "StackStatus").unwrap_or_default();
            let refused_as_absent = code == 400
                && opt_element(&described, "Code").as_deref() == Some(VALIDATION_ERROR)
                && opt_element(&described, "Message").is_some_and(|message| {
                    message.contains(stack) && message.contains("does not exist")
                });
            if refused_as_absent || reported == DELETE_COMPLETE {
                return;
            }
            if code == 200 && !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
                let reasons = self.failure_reasons(region, stack).await;
                panic!(
                    "case {case:?}: expected {stack} to finish deleting, got {reported:?} with \
                     reasons {reasons:?}"
                );
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {stack} to finish deleting within {TERMINAL_DEADLINE:?}, \
                 last read {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Every `ResourceStatusReason` the stack's events carry, for the message of a row whose stack
    /// did not settle where the rule says — the refusal the owning service answered the provider
    /// with.
    async fn failure_reasons(&self, region: &str, stack: &str) -> Vec<String> {
        let (_, events) = self
            .cloudformation(region, "DescribeStackEvents", &[("StackName", stack)])
            .await;
        elements(&events, "ResourceStatusReason")
    }
}

/// The logical ids the template below gives the two resources the rows read back.
const BUCKET_ID: &str = "Bucket";
const STORAGE_ID: &str = "Storage";

/// The names one row gives the five Amazon IVS real-time resources, so two rows deployed against
/// one emulator never collide on a name that service holds.
struct Names {
    encoder: String,
    key: String,
    stage: String,
    ingest: String,
    storage: String,
}

impl Names {
    fn for_row(index: usize) -> Self {
        Self {
            encoder: format!("cfn-bucket-beside-encoder-{index}"),
            key: format!("cfn-bucket-beside-key-{index}"),
            stage: format!("cfn-bucket-beside-stage-{index}"),
            ingest: format!("cfn-bucket-beside-ingest-{index}"),
            storage: format!("cfn-bucket-beside-store-{index}"),
        }
    }
}

/// The template every row deploys: a bucket declared with nothing but (optionally) its name,
/// beside the five Amazon IVS real-time types, with the storage configuration naming the bucket
/// through `Ref` exactly as the documented recording estate does.
fn template(bucket: Option<&str>, names: &Names) -> String {
    let bucket_properties = match bucket {
        Some(name) => json!({ "BucketName": name }),
        None => json!({}),
    };
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUCKET_ID: { "Type": "AWS::S3::Bucket", "Properties": bucket_properties },
            "Encoder": {
                "Type": "AWS::IVS::EncoderConfiguration",
                "Properties": {
                    "Name": names.encoder,
                    "Video": {
                        "Width": 1280,
                        "Height": 720,
                        "Framerate": 30,
                        "Bitrate": 2_500_000
                    }
                }
            },
            "PubKey": {
                "Type": "AWS::IVS::PublicKey",
                "Properties": { "Name": names.key, "PublicKeyMaterial": PUBLIC_KEY_MATERIAL }
            },
            "Stage": {
                "Type": "AWS::IVS::Stage",
                "Properties": { "Name": names.stage }
            },
            "Ingest": {
                "Type": "AWS::IVS::IngestConfiguration",
                "Properties": { "Name": names.ingest, "IngestProtocol": "RTMPS" }
            },
            STORAGE_ID: {
                "Type": "AWS::IVS::StorageConfiguration",
                "Properties": {
                    "Name": names.storage,
                    "S3": { "BucketName": { "Ref": BUCKET_ID } }
                }
            }
        },
        "Outputs": {
            "BucketName": { "Value": { "Ref": BUCKET_ID } },
            "StorageArn": { "Value": { "Ref": STORAGE_ID } }
        }
    })
    .to_string()
}

/// One row: the Region the stack is deployed in, the `LocationConstraint` a bucket of that Region
/// reports, and whether the template spells the bucket's name.
struct Row {
    case: &'static str,
    region: &'static str,
    /// Empty for the Region whose buckets report no location constraint at all.
    location: &'static str,
    /// The name the template declares, or `None` to leave the naming to CloudFormation.
    declared_name: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the Region whose buckets report no location constraint",
        region: "us-east-1",
        location: "",
        declared_name: Some("cfn-bucket-beside-ivs-use1"),
    },
    Row {
        case: "another Region of the same partition",
        region: "us-west-2",
        location: "us-west-2",
        declared_name: Some("cfn-bucket-beside-ivs-usw2"),
    },
    Row {
        case: "a Region on another continent, with the bucket named by CloudFormation",
        region: "eu-central-1",
        location: "eu-central-1",
        declared_name: None,
    },
];

/// RULE: a plain `AWS::S3::Bucket` declared beside another service's types is created in the
/// stack's own Region and reaches `CREATE_COMPLETE`, so the stack reaches `CREATE_COMPLETE` and
/// the resource that reads the bucket through `Ref` is created with the bucket's name.
#[test]
fn a_plain_bucket_deploys_beside_another_services_types() {
    // On the ONE sized thread this target shares, for the reason `sized_thread`'s header states:
    // a suite spawning one inline has the spawn-and-join machinery compiled into this target
    // again.
    crate::sized_thread::on_a_sized_thread("cfn-bucket-beside-types", BOOT_STACK_SIZE, || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("build a current-thread runtime");
        runtime.block_on(drive());
    });
}

/// Every row, each against its own emulator so a bucket name one row spells cannot collide with
/// another's.
async fn drive() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let emulator = Emulator::build();
        let names = Names::for_row(index);
        let stack = format!("cfn-bucket-beside-{index}");
        let body = template(row.declared_name, &names);

        let (code, created) = emulator
            .cloudformation(
                region,
                "CreateStack",
                &[
                    ("StackName", &stack),
                    ("TemplateBody", &body),
                    ("Tags.member.1.Key", STACK_TAG.0),
                    ("Tags.member.1.Value", STACK_TAG.1),
                ],
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {code} with body {created}"
        );

        let described = emulator.settled_stack(case, region, &stack).await;
        let settled = opt_element(&described, "StackStatus").unwrap_or_default();
        if settled != CREATE_COMPLETE {
            let reasons = emulator.failure_reasons(region, &stack).await;
            panic!(
                "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {settled:?} \
                 with reasons {reasons:?}"
            );
        }

        // The bucket resource itself completed, and the handle the stack publishes for it IS the
        // bucket name ("Ref returns the bucket name").
        let (code, resources) = emulator
            .cloudformation(region, "DescribeStackResources", &[("StackName", &stack)])
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {code} {resources}"
        );
        let statuses = pairs_of(&resources, "LogicalResourceId", "ResourceStatus");
        assert_eq!(
            statuses.get(BUCKET_ID).map(String::as_str),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the bucket resource to reach {CREATE_COMPLETE}, got \
             {statuses:?}"
        );
        let bucket = physical_ids_of(&resources)
            .get(BUCKET_ID)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: no physical id for the bucket in {resources}")
            });
        if let Some(declared) = row.declared_name {
            assert_eq!(
                bucket, declared,
                "case {case:?}: expected the declared bucket name, got {bucket:?}"
            );
        }
        let outputs: BTreeMap<String, String> = outputs_of(&described);
        assert_eq!(
            outputs.get("BucketName"),
            Some(&bucket),
            "case {case:?}: expected Ref {BUCKET_ID} to be the bucket name {bucket:?}, got \
             {outputs:?}"
        );

        // Amazon S3 really holds that bucket, in the Region the stack was deployed in...
        let (code, located) = emulator.s3_read(region, &bucket, "location").await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetBucketLocation({bucket}) to answer 200, got {code} \
             {located}"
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

        // ...carrying the stack-level tag the provider propagated to it with the call it makes on
        // the bucket AFTER the create, which is the follow-up every plain declaration reaches.
        let (code, tagged) = emulator.s3_read(region, &bucket, "tagging").await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetBucketTagging({bucket}) to answer 200, got {code} {tagged}"
        );
        assert_eq!(
            tag_set_of(&tagged).get(STACK_TAG.0).map(String::as_str),
            Some(STACK_TAG.1),
            "case {case:?}: expected the propagated stack tag on {bucket}, got {tagged}"
        );

        // ...and the resource that read the bucket through `Ref` was created in ITS owning service
        // naming that same bucket.
        let storage_arn = outputs
            .get("StorageArn")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no published storage ARN in {described}"));
        let (code, answered) = emulator
            .ivs(
                region,
                "GetStorageConfiguration",
                &json!({ "arn": storage_arn }),
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetStorageConfiguration({storage_arn}) to answer 200, got \
             {code} {answered}"
        );
        assert_eq!(
            answered
                .pointer("/storageConfiguration/s3/bucketName")
                .and_then(Value::as_str),
            Some(bucket.as_str()),
            "case {case:?}: expected the storage configuration to name the stack's bucket, got \
             {answered}"
        );

        // Deleting the stack takes the bucket and the storage configuration away again, each
        // through the service that owns it.
        let (code, deleted) = emulator
            .cloudformation(region, "DeleteStack", &[("StackName", &stack)])
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with body {deleted}"
        );
        emulator.settled_deletion(case, region, &stack).await;

        let (code, gone) = emulator.s3_read(region, &bucket, "location").await;
        assert_eq!(
            code, 404,
            "case {case:?}: expected Amazon S3 to hold no {bucket} after the stack was deleted, \
             got {code} {gone}"
        );
        assert_eq!(
            opt_element(&gone, "Code").as_deref(),
            Some(NO_SUCH_BUCKET),
            "case {case:?}: expected {NO_SUCH_BUCKET} for {bucket}, got {gone}"
        );
        let (code, answered) = emulator
            .ivs(
                region,
                "GetStorageConfiguration",
                &json!({ "arn": storage_arn }),
            )
            .await;
        assert_eq!(
            code, 404,
            "case {case:?}: expected the storage configuration to be gone, got {code} {answered}"
        );
        assert_eq!(
            answered.get("__type").and_then(Value::as_str),
            Some(RESOURCE_NOT_FOUND),
            "case {case:?}: expected {RESOURCE_NOT_FOUND} for {storage_arn}, got {answered}"
        );
        assert_eq!(
            answered.get("message").and_then(Value::as_str),
            Some(format!("Resource: {storage_arn} not found").as_str()),
            "case {case:?}: expected the refusal to name the ARN it holds nothing for, got \
             {answered}"
        );
    }
}
