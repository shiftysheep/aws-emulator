// SPDX-License-Identifier: CC0-1.0

//! `PutModelInvocationLoggingConfiguration` judging its Amazon S3 destinations on an emulator
//! that VERIFIES request signatures, which is how it serves traffic.
//!
//! RULE: a logging configuration names its destination bucket by NAME alone, so where that
//! bucket lives is the very thing the install has to establish — and it is established at the
//! endpoint that serves a bucket wherever it lives, never at one Region's endpoint, which
//! answers a request signed for another Region about its authorization header instead of
//! about the bucket. A destination outside the Region the configuration is being installed in
//! is then refused with the modelled `ValidationException` (HTTP 400) naming that bucket, and
//! the configuration already in force is left exactly as it was.
//!
//! What this suite adds beside [`crate::logging_destination_region`], whose router verifies no
//! signature, is the axis that suite cannot see. The object store holds a request to the Region
//! its credential scope names only when the key it was signed with is one this process
//! publishes, which is the key the emulator's own in-process calls carry once request
//! authentication is on — so a cross-Region destination is exactly the destination a
//! Region-addressed question cannot be answered about, and a put that asked that way installed
//! the unreachable destination instead of refusing it. Every call below therefore carries the
//! signature this emulator's own key pair produces.
//!
//! The rows differ along what the rule generalises over: the Region the caller is in (the one
//! Region a bucket carries no location constraint for, and three Regions that each need one),
//! the Region the bucket is in relative to it, which of the two destination members carries the
//! bucket (`loggingConfig.s3Config` and the CloudWatch Logs destination's
//! `largeDataDeliveryS3Config`), and a bucket the object store holds no record of, about which
//! nothing is established.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The signing name of the Amazon Bedrock control plane, which every call below is signed for.
const BEDROCK: &str = "bedrock";

/// The URI the three model-invocation-logging operations are bound to.
const LOGGING_URI: &str = "/logging/modelinvocations";

/// The one Region a bucket carries no location constraint at all for
/// (`GetBucketLocationOutput$LocationConstraint`: "Buckets in Region us-east-1 have a
/// LocationConstraint of null"), so a create there names none and the location read reports
/// none.
const UNCONSTRAINED_REGION: &str = "us-east-1";

/// A role ARN of this account, for the CloudWatch Logs destination whose `roleArn` is
/// `@required`. Neither IAM nor CloudWatch Logs is mounted here, so nothing is established
/// about the group or the role and those stages admit the configuration — which is what leaves
/// the bucket's Region as the one thing under test.
const LOGGING_ROLE: &str = "arn:aws:iam::000000000000:role/bedrock-logging";

/// The bucket every row installs its BASELINE configuration on, in the caller's own Region: the
/// configuration a refused put must leave in force.
const BASELINE_BUCKET: &str = "bedrock-logs-baseline";

/// The Amazon Bedrock control plane and Amazon S3 over ONE shared engine, on a router that
/// verifies every request's signature, with a callback into that same router.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The one configuration in which Amazon S3 judges the credential scope of the location
        // read at all: the read then signs with the pair this process published, whose secret
        // the object store can read.
        router.set_request_authentication(true);
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::EmulatedService::new(
                engine,
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// Create `bucket` IN `region`, exactly as a client creates one: a bucket outside the one
    /// Region that needs no constraint carries the constraint that places it there.
    async fn bucket_in(&self, bucket: &str, region: &str) {
        let client = service_common::s3_client::s3_client(&self.callback, region);
        let mut create = client.create_bucket().bucket(bucket);
        if region != UNCONSTRAINED_REGION {
            create = create.create_bucket_configuration(
                aws_sdk_s3::types::CreateBucketConfiguration::builder()
                    .location_constraint(aws_sdk_s3::types::BucketLocationConstraint::from(region))
                    .build(),
            );
        }
        create.send().await.unwrap_or_else(|error| {
            panic!("setup: creating {bucket} in {region} must succeed: {error:?}")
        });
    }

    /// One restJson1 call to the model-invocation-logging surface, signed for `region` the way
    /// an in-process call of this emulator is signed — which is what a verifying front door
    /// accepts. Answers the status, the wire error code and the document.
    async fn logging(
        &self,
        region: &str,
        method: &str,
        body: Option<Value>,
    ) -> (u16, String, Value) {
        let host = format!("{BEDROCK}.{region}.amazonaws.com");
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("the test body serializes"))
            .unwrap_or_default();
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{LOGGING_URI}"))
            .header("host", &host);
        if !payload.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        let mut request = builder.body(payload).expect("a well-formed request");
        service_common::in_process_sigv4::sign_callback_request(
            &mut request,
            BEDROCK,
            region,
            &self.callback,
        )
        .await
        .unwrap_or_else(|error| panic!("signing {method} {LOGGING_URI} must succeed: {error}"));
        let (parts, payload) = request.into_parts();
        let response = self
            .router
            .dispatch(::http::Request::from_parts(parts, Bytes::from(payload)))
            .await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(|value| {
                value
                    .split(':')
                    .next()
                    .unwrap_or_default()
                    .rsplit('#')
                    .next()
                    .unwrap_or_default()
                    .to_string()
            })
            .unwrap_or_default();
        let bytes = response.into_body();
        let document: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, code, document)
    }

    /// The configuration in force, as an independent `GetModelInvocationLoggingConfiguration`
    /// reports it.
    async fn reported_config(&self, case: &str, region: &str) -> Value {
        let (status, _, document) = self.logging(region, "GET", None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to answer 200, got {status} with {document}"
        );
        document
            .get("loggingConfig")
            .cloned()
            .unwrap_or(Value::Null)
    }
}

/// The refusal Amazon Bedrock answers for a destination bucket it could not validate: the fixed
/// text of the class, with the BUCKET the request named as its only variable part.
fn expected_refusal(bucket: &str) -> String {
    format!("Failed to validate permissions for bucket: {bucket}. Verify the S3 bucket policy is correct.")
}

/// One row: the Region the caller is in, the buckets the object store is to hold, the
/// configuration the put submits, and whether it is one this Region's logging can deliver into.
struct Row {
    case: &'static str,
    /// The Region every call of this row is signed for.
    caller_region: &'static str,
    /// `(bucket, region)` for every bucket to create beside the baseline one.
    buckets: &'static [(&'static str, &'static str)],
    config: Value,
    /// `true` where the put must be installed, `false` where it must be refused.
    installed: bool,
    /// The bucket a refusal must name — the destination outside the caller's Region.
    refused_bucket: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a destination in the caller's own Region, which needs no constraint",
            caller_region: "us-east-1",
            buckets: &[("bedrock-logs-home-leader", "us-east-1")],
            config: json!({"s3Config": {"bucketName": "bedrock-logs-home-leader"}}),
            installed: true,
            refused_bucket: "",
        },
        Row {
            case: "a destination in the caller's own Region, which carries one",
            caller_region: "us-west-2",
            buckets: &[("bedrock-logs-home-pacific", "us-west-2")],
            config: json!({
                "s3Config": {"bucketName": "bedrock-logs-home-pacific", "keyPrefix": "bedrock/"},
                "textDataDeliveryEnabled": true,
                "imageDataDeliveryEnabled": false,
                "embeddingDataDeliveryEnabled": false,
            }),
            installed: true,
            refused_bucket: "",
        },
        Row {
            case: "a destination one Region over from the caller",
            caller_region: "us-east-1",
            buckets: &[("bedrock-logs-us-east-2", "us-east-2")],
            config: json!({
                "s3Config": {"bucketName": "bedrock-logs-us-east-2", "keyPrefix": "sim2real"},
                "textDataDeliveryEnabled": true,
                "imageDataDeliveryEnabled": false,
                "embeddingDataDeliveryEnabled": false,
            }),
            installed: false,
            refused_bucket: "bedrock-logs-us-east-2",
        },
        Row {
            // The bucket that carries NO location constraint, seen from a caller somewhere
            // else: the absent constraint names the one Region it stands for rather than
            // nothing, so this destination is outside the caller's Region too.
            case: "a destination in the constraint-less Region, from a caller elsewhere",
            caller_region: "us-west-2",
            buckets: &[("bedrock-logs-leader-region", "us-east-1")],
            config: json!({"s3Config": {"bucketName": "bedrock-logs-leader-region"}}),
            installed: false,
            refused_bucket: "bedrock-logs-leader-region",
        },
        Row {
            case: "a destination on another continent again",
            caller_region: "eu-central-1",
            buckets: &[("bedrock-logs-ap-southeast-2", "ap-southeast-2")],
            config: json!({"s3Config": {"bucketName": "bedrock-logs-ap-southeast-2"}}),
            installed: false,
            refused_bucket: "bedrock-logs-ap-southeast-2",
        },
        Row {
            // The OTHER `S3Config` the modelled `LoggingConfig` reaches: the bucket a
            // CloudWatch Logs destination spills a large record into, judged the same way.
            case: "a large-data-delivery destination in another Region",
            caller_region: "us-east-1",
            buckets: &[("bedrock-logs-large-eu-west-1", "eu-west-1")],
            config: json!({"cloudWatchConfig": {
                "logGroupName": "/aws/bedrock/modelinvocations",
                "roleArn": LOGGING_ROLE,
                "largeDataDeliveryS3Config": {"bucketName": "bedrock-logs-large-eu-west-1"},
            }}),
            installed: false,
            refused_bucket: "bedrock-logs-large-eu-west-1",
        },
        Row {
            // Nothing is established about a bucket the object store holds no record of, so
            // the configuration is admitted rather than refused on a guess.
            case: "a bucket the object store holds no record of",
            caller_region: "ap-south-1",
            buckets: &[],
            config: json!({"s3Config": {"bucketName": "bedrock-logs-nothing-holds"}}),
            installed: true,
            refused_bucket: "",
        },
    ]
}

/// RULE: a destination bucket outside the Region the configuration is installed in is refused
/// with `ValidationException` (HTTP 400) naming that bucket, and the configuration already in
/// force stays exactly as it was; a destination in the caller's own Region is installed and read
/// back. Where the bucket lives is established wherever it lives, so the refusal holds on an
/// emulator that verifies the signature of the question it asks the object store.
#[tokio::test]
async fn a_destination_outside_the_callers_region_is_refused_on_a_verifying_emulator() {
    for row in rows() {
        let case = row.case;
        let region = row.caller_region;
        let emulator = Emulator::new();
        emulator.bucket_in(BASELINE_BUCKET, region).await;
        for (bucket, bucket_region) in row.buckets {
            emulator.bucket_in(bucket, bucket_region).await;
        }

        // The configuration in force before the row's own put: a destination in the caller's
        // own Region, which is installed.
        let baseline = json!({"s3Config": {"bucketName": BASELINE_BUCKET}});
        let (status, code, answered) = emulator
            .logging(region, "PUT", Some(json!({"loggingConfig": baseline.clone()})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the baseline configuration to install, got {status} {code} \
             with {answered}"
        );
        assert_eq!(
            emulator.reported_config(case, region).await,
            baseline,
            "case {case:?}: expected the baseline configuration to be in force"
        );

        let (status, code, answered) = emulator
            .logging(
                region,
                "PUT",
                Some(json!({"loggingConfig": row.config.clone()})),
            )
            .await;

        if row.installed {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the configuration to install, got {status} {code} with \
                 {answered}"
            );
            assert_eq!(
                emulator.reported_config(case, region).await,
                row.config,
                "case {case:?}: expected the submitted configuration to be the one in force"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected the cross-Region destination to be refused, got {status} \
             {code} with {answered}"
        );
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?} with {answered}"
        );
        let message = answered["message"].as_str().unwrap_or_default();
        let expected = expected_refusal(row.refused_bucket);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // A refused put installs NOTHING: the configuration in force is still the baseline, so
        // no working destination was replaced by an unreachable one.
        assert_eq!(
            emulator.reported_config(case, region).await,
            baseline,
            "case {case:?}: expected the refused put to leave the baseline configuration in \
             force"
        );
    }
}
