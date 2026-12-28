// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint a configuration recorder reads the resources it records at — with request
//! authentication ON, so every call Config makes is judged the way the assembled emulator
//! judges it.
//!
//! RULE: a call this service makes into another emulated service to observe a resource it
//! records is addressed at the endpoint of the REGION it is signed for. A SigV4 credential
//! scope names the Region whose endpoint the request was built for, so a call signed for one
//! Region and addressed at another Region's endpoint presents a scope that endpoint does not
//! sign under and is refused for its authorization header rather than served (Amazon S3
//! answers `AuthorizationHeaderMalformed` for exactly that, and serves a bucket only at the
//! endpoint of the Region it was created in). A recorder therefore records the resources of
//! every Region the emulator serves, not only of the one an unsigned request's resources
//! default to.
//!
//! Why it matters: a read of a resource the recorder cannot reach says nothing about that
//! resource, so no configuration item is recorded for it — while the recorder goes on
//! reporting `lastStatus` `Success`, because recording is running and nothing refused. A
//! client then cannot tell a recorder that records from one that reaches nothing: the status
//! says one thing and the inventory another.
//!
//! The rows differ along what the rule generalises over: the Region the account's buckets,
//! its delivery bucket and its recorder live in — the Region a request that names none is
//! served in, and three others. Everything else about each row is held constant, so what a
//! row changes is the Region alone.
//!
//! Each row asserts the whole observable chain, which is unreachable while the recorder's own
//! reads are refused: the bucket is reported by the discovered-resource read (narrowed to its
//! id and over the whole type), and the configuration item recorded for it carries the
//! versioning state Amazon S3 reports for it — which only a per-bucket read of that bucket
//! can have answered.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Config's `X-Amz-Target` prefix (its model's service shape) and the signing name its
/// credential scope carries.
const CONFIG_TARGET_PREFIX: &str = "StarlingDoveService";
/// See [`CONFIG_TARGET_PREFIX`].
const CONFIG_SIGNING_NAME: &str = "config";

/// Amazon S3's signing name.
const S3_SIGNING_NAME: &str = "s3";

/// The resource type Config records an Amazon S3 general purpose bucket under — an entry of
/// `com.amazonaws.configservice#ResourceType`, from `smithy_query(query="shape",
/// shape="ResourceType")`.
const BUCKET_RESOURCE_TYPE: &str = "AWS::S3::Bucket";

/// The block a bucket's configuration item records its versioning configuration under, from
/// `state::recording`'s own reading of `GetBucketVersioning`
/// (`ConfigurationItem$supplementaryConfiguration`, "a string to string map ... Config
/// returns ... to supplement the information returned for the configuration field").
const BUCKET_VERSIONING_BLOCK: &str = "BucketVersioningConfiguration";

/// The versioning status a bucket carries while versioning is on
/// (`com.amazonaws.s3#BucketVersioningStatus`).
const VERSIONING_ENABLED: &str = "Enabled";

/// The Region a request that states none is served in: "If you don't specify a Region, the
/// bucket is created in the US East (N. Virginia) Region (us-east-1)" (`CreateBucket`).
const DEFAULT_REGION: &str = "us-east-1";

/// How long a poll waits for the recording the clock owes. A pass falls due a fraction of a
/// second after the call that makes it due, so this is many passes' worth of slack and not a
/// span any assertion here depends on.
const RECORDED_WITHIN: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// Config and Amazon S3 over one shared engine, with request authentication ON — which is
/// what publishes the key pair this process signs and verifies with, and so what makes a
/// call's own credential scope something a service judges.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_configservice_starlingdoveservice::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ));
        Self { router }
    }

    /// Dispatch one SIGNED request: the signature is the one the emulator's own verifier
    /// computes, produced by the shared in-process signer rather than by a recipe of this
    /// suite's own.
    async fn send(
        &self,
        signing_name: &str,
        region: &str,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, Vec<u8>) {
        let minted = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning request authentication on publishes this process's key pair");
        let host = url
            .trim_start_matches("https://")
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder
            .body(body.to_vec())
            .expect("the test request must build");
        ::service_common::in_process_sigv4::sign_in_process_request_as(
            &mut request,
            signing_name,
            region,
            &minted.access_key_id,
            &minted.secret_access_key,
        )
        .await
        .expect("the request signs");
        let (parts, signed_body) = request.into_parts();
        let request = http::Request::from_parts(parts, bytes::Bytes::from(signed_body));
        let response = self.router.dispatch(request).await;
        let (parts, answered) = response.into_parts();
        (parts.status.as_u16(), answered.to_vec())
    }

    /// One Config operation in `region`, as its status and parsed body.
    async fn config(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let (status, answered) = self
            .send(
                CONFIG_SIGNING_NAME,
                region,
                "POST",
                &format!("https://{CONFIG_SIGNING_NAME}.{region}.amazonaws.com/"),
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("{CONFIG_TARGET_PREFIX}.{operation}")),
                ],
                body.to_string().as_bytes(),
            )
            .await;
        let parsed = if answered.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&answered).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One Config operation that must be served.
    async fn config_ok(&self, case: &str, region: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.config(region, operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must be served in {region}, got {status} with {parsed}"
        );
        parsed
    }

    /// Create `bucket` at `region`'s own endpoint: a request to any endpoint other than the
    /// default Region's has to STATE that Region as its location constraint.
    async fn create_bucket(&self, case: &str, region: &str, bucket: &str) {
        let configuration = if region == DEFAULT_REGION {
            String::new()
        } else {
            format!(
                "<CreateBucketConfiguration><LocationConstraint>{region}\
                 </LocationConstraint></CreateBucketConfiguration>"
            )
        };
        let (status, answered) = self
            .send(
                S3_SIGNING_NAME,
                region,
                "PUT",
                &format!("https://s3.{region}.amazonaws.com/{bucket}"),
                &[],
                configuration.as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the bucket {bucket:?} must be created in {region}, got {status} \
             with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Turn `bucket`'s versioning on, through Amazon S3's own API at `region`'s endpoint.
    async fn enable_versioning(&self, case: &str, region: &str, bucket: &str) {
        let (status, answered) = self
            .send(
                S3_SIGNING_NAME,
                region,
                "PUT",
                &format!("https://s3.{region}.amazonaws.com/{bucket}?versioning"),
                &[],
                format!(
                    "<VersioningConfiguration><Status>{VERSIONING_ENABLED}</Status>\
                     </VersioningConfiguration>"
                )
                .as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: versioning must be turned on for {bucket:?} in {region}, got \
             {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// Attach the bucket policy a Config delivery channel requires of the bucket it delivers
    /// into, so `PutDeliveryChannel` can be pointed at it.
    async fn policy_for_delivery(&self, case: &str, region: &str, bucket: &str) {
        let (status, answered) = self
            .send(
                S3_SIGNING_NAME,
                region,
                "PUT",
                &format!("https://s3.{region}.amazonaws.com/{bucket}?policy"),
                &[],
                delivery_bucket_policy(bucket).as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            204,
            "case {case:?}: the delivery policy must be attached to {bucket:?} in {region}, \
             got {status} with {}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// The `resourceId`s one discovered-resource read reports.
    async fn discovered(&self, case: &str, region: &str, request: &Value) -> Vec<String> {
        let answered = self
            .config_ok(case, region, "ListDiscoveredResources", request)
            .await;
        answered["resourceIdentifiers"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected resourceIdentifiers, got {answered}")
            })
            .iter()
            .filter_map(|identifier| identifier["resourceId"].as_str().map(ToString::to_string))
            .collect()
    }
}

/// The documented Config delivery policy for `bucket`: the `AWSConfigBucketPermissionsCheck`,
/// `AWSConfigBucketExistenceCheck` and `AWSConfigBucketDelivery` statements, each granting the
/// Config service principal one of the S3 actions a delivery performs.
fn delivery_bucket_policy(bucket: &str) -> String {
    let bucket_arn = format!("arn:aws:s3:::{bucket}");
    let statement = |sid: &str, action: &str, resource: String| {
        json!({
            "Sid": sid,
            "Effect": "Allow",
            "Principal": { "Service": "config.amazonaws.com" },
            "Action": action,
            "Resource": resource,
        })
    };
    json!({
        "Version": "2012-10-17",
        "Statement": [
            statement(
                "AWSConfigBucketPermissionsCheck",
                "s3:GetBucketAcl",
                bucket_arn.clone(),
            ),
            statement(
                "AWSConfigBucketExistenceCheck",
                "s3:ListBucket",
                bucket_arn.clone(),
            ),
            statement(
                "AWSConfigBucketDelivery",
                "s3:PutObject",
                format!("{bucket_arn}/*"),
            ),
        ],
    })
    .to_string()
}

/// Read the discovered resources of the bucket type until `wanted` is among them, and answer
/// what the read that found it reported.
///
/// What is waited for is the recording the running recorder owes, never a span: the assertion
/// that fails at the deadline names what the read did report.
async fn await_discovered(
    case: &str,
    emulator: &Emulator,
    region: &str,
    wanted: &str,
) -> Vec<String> {
    let deadline = Instant::now() + RECORDED_WITHIN;
    loop {
        let reported = emulator
            .discovered(
                case,
                region,
                &json!({ "resourceType": BUCKET_RESOURCE_TYPE }),
            )
            .await;
        if reported.iter().any(|resource_id| resource_id == wanted) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the running recorder to report {wanted:?} among the \
             discovered {BUCKET_RESOURCE_TYPE} resources of {region}, last read {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The versioning status the newest configuration item Config holds for `bucket` records, or
/// `None` where it holds no item or the item records no such block.
async fn recorded_versioning(
    case: &str,
    emulator: &Emulator,
    region: &str,
    bucket: &str,
) -> Option<String> {
    let history = emulator
        .config_ok(
            case,
            region,
            "GetResourceConfigHistory",
            &json!({ "resourceType": BUCKET_RESOURCE_TYPE, "resourceId": bucket }),
        )
        .await;
    let item = history["configurationItems"].as_array()?.first()?.clone();
    let block = item["supplementaryConfiguration"][BUCKET_VERSIONING_BLOCK].as_str()?;
    let parsed: Value = serde_json::from_str(block).ok()?;
    parsed["status"].as_str().map(ToString::to_string)
}

/// RULE: the resources a running recorder records are read at the endpoint of the Region it
/// signs for, so a bucket of any Region the emulator serves is recorded — and the item
/// recorded for it carries what Amazon S3 reports about that bucket.
#[tokio::test]
async fn a_running_recorder_records_the_buckets_of_the_region_it_is_asked_about() {
    // The rows differ along the Region alone: the one a request that names none is served in,
    // and three others of other partitions' shape.
    let regions: [&str; 4] = [DEFAULT_REGION, "us-west-2", "eu-central-1", "ap-southeast-2"];

    for region in regions {
        let case = region;
        let emulator = Emulator::new();
        let delivery = format!("recorded-in-{region}-delivery");
        let subject = format!("recorded-in-{region}-subject");

        // The delivery bucket a channel needs, with the policy Config requires of it.
        emulator.create_bucket(case, region, &delivery).await;
        emulator.policy_for_delivery(case, region, &delivery).await;

        // A recorder recording every supported resource type, started.
        emulator
            .config_ok(
                case,
                region,
                "PutConfigurationRecorder",
                &json!({
                    "ConfigurationRecorder": {
                        "name": "the-recorder",
                        "roleARN": format!(
                            "arn:aws:iam::{}:role/config-recorder",
                            engine::emulator_account_id(),
                        ),
                        "recordingGroup": { "allSupported": true },
                    }
                }),
            )
            .await;
        emulator
            .config_ok(
                case,
                region,
                "PutDeliveryChannel",
                &json!({ "DeliveryChannel": { "s3BucketName": delivery } }),
            )
            .await;
        emulator
            .config_ok(
                case,
                region,
                "StartConfigurationRecorder",
                &json!({ "ConfigurationRecorderName": "the-recorder" }),
            )
            .await;

        // The bucket the recorder is to record, created through Amazon S3's own API in this
        // row's Region and carrying a feature only a read of the bucket itself can report.
        emulator.create_bucket(case, region, &subject).await;
        emulator.enable_versioning(case, region, &subject).await;

        // The rule's own reading: the recorder reaches the bucket, so the discovered-resource
        // read reports it.
        await_discovered(case, &emulator, region, &subject).await;

        // And a read NARROWED to the bucket's own id reports it too: that read observes the
        // named resource for itself before it answers.
        let narrowed = emulator
            .discovered(
                case,
                region,
                &json!({
                    "resourceType": BUCKET_RESOURCE_TYPE,
                    "resourceIds": [subject.clone()],
                }),
            )
            .await;
        assert_eq!(
            narrowed,
            vec![subject.clone()],
            "case {case:?}: a read narrowed to {subject:?} must report it, got {narrowed:?}"
        );

        // What was recorded for it is what Amazon S3 answered about that bucket, which is the
        // part a refused per-bucket read cannot produce.
        let versioning = recorded_versioning(case, &emulator, region, &subject).await;
        assert_eq!(
            versioning.as_deref(),
            Some(VERSIONING_ENABLED),
            "case {case:?}: the configuration item recorded for {subject:?} must carry the \
             versioning state Amazon S3 reports, got {versioning:?}"
        );
    }
}
