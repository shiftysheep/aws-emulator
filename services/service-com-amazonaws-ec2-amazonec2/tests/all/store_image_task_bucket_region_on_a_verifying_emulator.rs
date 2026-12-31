// SPDX-License-Identifier: CC0-1.0

//! The REGION an AMI object's destination bucket has to be in — on an emulator that VERIFIES
//! request signatures, which is how it serves traffic.
//!
//! THE RULE: Amazon S3 serves a bucket only through the endpoint of the Region that bucket lives
//! in, and `CreateStoreImageTask` writes the AMI object in the Region the request was signed for
//! — so a request naming a bucket in ANY other Region is one that write can never reach, and it
//! is refused `InvalidRequest` (HTTP 400) carrying the answer Amazon S3 gives a request addressed
//! to the wrong Region, with no store task recorded. A bucket in the Region the request was
//! signed for is served, whichever Region that is.
//!
//! What this suite adds beside [`super::store_image_task_bucket_region`], whose rows drive the
//! same table with request authentication OFF, is the axis that suite cannot see. WHERE a bucket
//! is, is Amazon S3's own fact, so EC2 has to ASK — and the object store answers a request for a
//! bucket at another Region's endpoint with the permanent REDIRECT rather than with the bucket's
//! location, a judgement it only makes for a request whose signing key this process published,
//! which is the key its own in-process calls carry once request authentication is on. So on a
//! verifying emulator the question has to be put at the endpoint that is "not an endpoint for any
//! one Region", or EC2 learns nothing at all about exactly the buckets this rule exists for and
//! hands the caller an `ObjectKey` for an object that can never appear. Every call below
//! therefore carries the signature this emulator's own key pair produces.
//!
//! The rows differ along what the rule generalises over: the Region the bucket was created in
//! (the one the unspecified location constraint stands for, and two others), the Region the EC2
//! request itself is signed for, and whether the two are the same.

use std::sync::Arc;

use bytes::Bytes;
use ec2::state::{ImageSpec, INVALID_REQUEST, STORE_IMAGE_OBJECT_KEY_SUFFIX};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use super::ec2_query::{element, error_code, error_message, API_VERSION};

/// The Region an Amazon S3 `CreateBucket` with no `CreateBucketConfiguration` places a bucket
/// in: "if you don't specify a Region, the bucket is created in the US East (N. Virginia) Region
/// (us-east-1) by default" (`CreateBucketConfiguration$LocationConstraint`).
const DEFAULT_LOCATION_REGION: &str = "us-east-1";

/// The fixed text Amazon S3 words its permanent redirect with, up to the Region it names.
/// Spelled here rather than taken from the emulator's own constants, so this suite pins AWS's
/// wording and not the implementation's.
fn redirect_sentence(bucket_region: &str) -> String {
    format!(
        "The bucket is in this region: {bucket_region}. Please use this region to retry the \
         request (Service: Amazon S3; Status Code: 301; Error Code: PermanentRedirect; Request \
         ID: "
    )
}

/// EC2 and Amazon S3 over ONE shared engine, on a router that verifies every request's
/// signature, with a callback into that same router — so the buckets this suite stages are
/// staged by signed calls and the hop EC2 makes to locate one is signed too.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The one configuration in which Amazon S3 judges the Region a request names at all:
        // every call then signs with the pair this process published, whose secret the object
        // store can read.
        router.set_request_authentication(true);
        router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            router,
            callback,
            engine,
        }
    }

    /// The Amazon S3 client addressed to `region`, built by the one shared constructor over the
    /// in-process callback, so this suite's buckets are created the way any in-process call
    /// creates one.
    fn s3_in(&self, region: &str) -> ::aws_sdk_s3::Client {
        ::service_common::s3_client::s3_client(&self.callback, region)
    }

    /// Create `bucket` IN `region`: a bucket outside the Region the unspecified constraint
    /// stands for carries the location constraint that puts it there, exactly as a client
    /// creates one, and is created at that Region's own endpoint.
    async fn given_bucket(&self, case: &str, region: &str, bucket: &str) {
        let mut create = self.s3_in(region).create_bucket().bucket(bucket);
        if region != DEFAULT_LOCATION_REGION {
            create = create.create_bucket_configuration(
                ::aws_sdk_s3::types::CreateBucketConfiguration::builder()
                    .location_constraint(::aws_sdk_s3::types::BucketLocationConstraint::from(
                        region,
                    ))
                    .build(),
            );
        }
        create.send().await.unwrap_or_else(|error| {
            panic!("case {case:?}: creating {bucket} in {region} must succeed: {error:?}")
        });
    }

    /// One AMI of the calling account, the way a register operation stores one.
    fn given_image(&self, name: &str) -> String {
        self.engine
            .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
            .lock()
            .insert_image(ImageSpec {
                name: name.to_string(),
                ..ImageSpec::default()
            })
    }

    /// One ec2Query call signed for `region` the way an in-process call of this emulator is
    /// signed — which is what a verifying front door accepts.
    async fn ec2(&self, case: &str, region: &str, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version={API_VERSION}");
        for (name, value) in params {
            body.push('&');
            body.push_str(&super::ec2_query::form_encode(name));
            body.push('=');
            body.push_str(&super::ec2_query::form_encode(value));
        }
        let host = format!("ec2.{region}.amazonaws.com");
        let mut request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.into_bytes())
            .expect("the request is well formed");
        ::service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            "ec2",
            region,
            &self.callback,
        )
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: signing {action} must succeed: {error}"));
        let (parts, payload) = request.into_parts();
        let response = self
            .router
            .dispatch(::http::Request::from_parts(parts, Bytes::from(payload)))
            .await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// `CreateStoreImageTask` for `image_id` into `bucket`, signed for `region`.
    async fn store(&self, case: &str, region: &str, image_id: &str, bucket: &str) -> (u16, String) {
        self.ec2(
            case,
            region,
            "CreateStoreImageTask",
            &[("ImageId", image_id), ("Bucket", bucket)],
        )
        .await
    }

    /// How many store image tasks this service holds.
    fn stored_tasks(&self) -> usize {
        self.engine
            .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
            .lock()
            .store_image_tasks
            .len()
    }
}

/// One row: the Region the EC2 request is signed for, the Region the bucket lives in, and the
/// bucket's name.
struct Row {
    case: &'static str,
    signed_for: &'static str,
    bucket_region: &'static str,
    bucket: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // The control: the bucket is in the Region the store is asked for, so the write is
        // served.
        case: "a bucket in the Region the store is asked for",
        signed_for: DEFAULT_LOCATION_REGION,
        bucket_region: DEFAULT_LOCATION_REGION,
        bucket: "verified-ami-archive-home",
    },
    Row {
        case: "a bucket in another Region of the same area",
        signed_for: DEFAULT_LOCATION_REGION,
        bucket_region: "us-west-2",
        bucket: "verified-ami-archive-us-west-2",
    },
    Row {
        case: "a bucket in a Region on another continent",
        signed_for: DEFAULT_LOCATION_REGION,
        bucket_region: "eu-west-1",
        bucket: "verified-ami-archive-eu-west-1",
    },
    Row {
        // The Region the request is signed for is not the default one either: what decides the
        // refusal is the two Regions DIFFERING, not which of them is us-east-1.
        case: "a store asked for outside the default Region, for a bucket in the default one",
        signed_for: "ap-southeast-2",
        bucket_region: DEFAULT_LOCATION_REGION,
        bucket: "verified-ami-archive-default-region",
    },
];

/// RULE, on an emulator that verifies signatures: a store task is refused for a bucket that is
/// not in the Region the request was signed for, with Amazon S3's own permanent-redirect sentence
/// naming the Region the bucket IS in — and nothing is recorded for it; a bucket in that Region
/// is served.
#[tokio::test]
async fn a_cross_region_bucket_is_refused_on_a_verifying_emulator() {
    let emulator = Emulator::new();

    // The tasks this service holds, grown by each store that is SERVED — which is what a refused
    // row is judged against.
    let mut served = 0usize;

    for row in ROWS {
        let case = row.case;
        emulator
            .given_bucket(case, row.bucket_region, row.bucket)
            .await;
        let image_id = emulator.given_image(case);

        let (status, body) = emulator
            .store(case, row.signed_for, &image_id, row.bucket)
            .await;

        if row.bucket_region == row.signed_for {
            assert_eq!(
                status, 200,
                "case {case:?}: a bucket in this Region must be written, got {status} with {body}"
            );
            let key = element(&body, "objectKey").unwrap_or_default();
            assert_eq!(
                key,
                format!("{image_id}{STORE_IMAGE_OBJECT_KEY_SUFFIX}"),
                "case {case:?}: the served store must answer the object key, got {body}"
            );
            served += 1;
            assert_eq!(
                emulator.stored_tasks(),
                served,
                "case {case:?}: a served store records its task"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST}, got {body}"
        );
        let message = error_message(&body);
        let expected = redirect_sentence(row.bucket_region);
        assert!(
            message.starts_with(&expected),
            "case {case:?}: expected the refusal to read {expected:?}…, got {message:?}"
        );
        assert!(
            message.ends_with("; Proxy: null)"),
            "case {case:?}: expected the refusal to name the relayed call, got {message:?}"
        );
        assert_eq!(
            emulator.stored_tasks(),
            served,
            "case {case:?}: a refused store records no task"
        );
        // And the task is in no report either: `DescribeStoreImageTasks` for the AMI the refused
        // call named reports nothing at all.
        let (status, described) = emulator
            .ec2(case, row.signed_for, "DescribeStoreImageTasks", &[("ImageId.1", &image_id)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStoreImageTasks must succeed, got {status} with {described}"
        );
        assert_eq!(
            element(&described, "amiId"),
            None,
            "case {case:?}: a refused store leaves no task to describe, got {described}"
        );
    }

    assert!(
        served > 0,
        "the table must carry the control that IS served, got {served} served stores"
    );
}
