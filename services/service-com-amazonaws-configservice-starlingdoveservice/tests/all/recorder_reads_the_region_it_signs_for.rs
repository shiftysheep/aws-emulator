// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint the in-process calls a configuration recorder OBSERVES its account's
//! resources over are addressed to.
//!
//! RULE under test: a call one emulated service makes to another is addressed to the endpoint
//! of the SAME Region it signs for. A SigV4 credential scope names the Region whose endpoint
//! the request was built for, so a call signed for one Region and addressed to another's is
//! not a call that endpoint can serve at all — Amazon S3 answers it
//! `AuthorizationHeaderMalformed` — and a bucket lives in one Region and is served at that
//! Region's endpoint. So a recorder serving a client in ANY Region reads that Region's
//! buckets, records a configuration item for each with the tags Amazon S3 reports for it, and
//! the rules whose scope covers them reach a verdict.
//!
//! The rows differ along the one thing the rule generalises over: the REGION the recorder,
//! its buckets and its rule belong to — the default Region, which is the one an endpoint built
//! from a fixed label happens to agree with, and two others, one per partition shape. The
//! recorded case is the single non-default Region row.
//!
//! Everything below is driven the way a client drives it: Config over its own wire and Amazon
//! S3 through the AWS SDK over the in-process callback, with both services mounted on ONE
//! shared engine, so the buckets the recorder reports are the ones Amazon S3 really holds.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::config_recorded_resource_compliance::config_delivery_bucket_policy;

/// The resource type Config records an Amazon S3 general purpose bucket under — an entry of
/// `com.amazonaws.configservice#ResourceType`, from
/// `smithy_query(query="shape", shape="ResourceType")`.
const BUCKET_RESOURCE_TYPE: &str = "AWS::S3::Bucket";

/// The AWS managed rule each row writes: "checks if versioning is enabled for your S3
/// buckets", a `Source$SourceIdentifier` of the Config managed-rule list.
const VERSIONING_RULE: &str = "S3_BUCKET_VERSIONING_ENABLED";

/// The two `ComplianceType` values a rule this emulator evaluates places a bucket at
/// (`smithy_query(query="shape", shape="ComplianceType")`).
const COMPLIANT: &str = "COMPLIANT";
/// See [`COMPLIANT`].
const NON_COMPLIANT: &str = "NON_COMPLIANT";

/// The versioning status that makes a bucket compliant with [`VERSIONING_RULE`]
/// (`com.amazonaws.s3#BucketVersioningStatus`).
const ENABLED: &str = "Enabled";

/// The Region a bucket is created in when a create states no location constraint: "if you
/// don't specify a Region, the bucket is created in the US East (N. Virginia) Region"
/// (`CreateBucket`'s own documentation), which is also the one Region the constraint cannot
/// name.
const DEFAULT_REGION: &str = "us-east-1";

/// The tag the tagged bucket of every row carries, so the item the recorder writes has a tag
/// set to report.
const TAG_KEY: &str = "stage";
/// See [`TAG_KEY`].
const TAG_VALUE: &str = "prod";

/// How long a row waits for the recording-and-evaluation passes its calls make due.
///
/// A pass falls due a fraction of a second after the call that owes it and is performed by the
/// in-process pump, so this is a GENEROUS ceiling on a wait for a condition rather than a
/// span anything is expected to take: a row that reaches its condition sooner stops waiting
/// there, and a loaded host still answers inside it.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(30);

/// How long one look at a polled condition waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Config and Amazon S3 over ONE shared engine, serving a client of one Region.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    region: String,
}

impl Emulator {
    /// An emulator whose Config and Amazon S3 are both addressed in `region`.
    fn in_region(region: &str) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            router,
            callback,
            region: region.to_string(),
        }
    }

    /// One Config call, required to answer 200: `POST /` carrying `X-Amz-Target`, signed for
    /// this emulator's own Region.
    async fn config(&self, operation: &str, body: &Value) -> Value {
        let region = &self.region;
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/config/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=deadbeef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("config.{region}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "region {region}: {operation} must answer HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// An Amazon S3 client addressed to THIS emulator's Region, over the in-process callback —
    /// the endpoint a client of that Region reaches, which is also the one a bucket created in
    /// it is served at.
    fn s3(&self) -> aws_sdk_s3::Client {
        let region = &self.region;
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(region.clone()))
            .endpoint_url(format!("https://s3.{region}.amazonaws.com"))
            .force_path_style(true)
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_s3::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_s3::Client::from_conf(config)
    }

    /// Create `bucket` in this emulator's Region, with `tags` on it where it carries any.
    ///
    /// A create in the default Region states NO location constraint: "if you don't specify a
    /// Region, the bucket is created in the US East (N. Virginia) Region" (`CreateBucket`), and
    /// that Region is not a value the constraint takes.
    async fn create_bucket(&self, bucket: &str, tags: &[(&str, &str)]) {
        let region = &self.region;
        let configuration = (region != DEFAULT_REGION).then(|| {
            aws_sdk_s3::types::CreateBucketConfiguration::builder()
                .location_constraint(aws_sdk_s3::types::BucketLocationConstraint::from(
                    region.as_str(),
                ))
                .build()
        });
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .set_create_bucket_configuration(configuration)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("region {region}: creating {bucket} must succeed, got {error:?}")
            });
        if tags.is_empty() {
            return;
        }
        let tag_set: Vec<aws_sdk_s3::types::Tag> = tags
            .iter()
            .map(|(key, value)| {
                aws_sdk_s3::types::Tag::builder()
                    .key(*key)
                    .value(*value)
                    .build()
                    .expect("a tag with a key and a value is well formed")
            })
            .collect();
        self.s3()
            .put_bucket_tagging()
            .bucket(bucket)
            .tagging(
                aws_sdk_s3::types::Tagging::builder()
                    .set_tag_set(Some(tag_set))
                    .build()
                    .expect("a tagging with a tag set is well formed"),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("region {region}: tagging {bucket} must succeed, got {error:?}")
            });
    }

    /// Turn versioning on for `bucket`, through Amazon S3's own API.
    async fn enable_versioning(&self, bucket: &str) {
        let region = &self.region;
        self.s3()
            .put_bucket_versioning()
            .bucket(bucket)
            .versioning_configuration(
                aws_sdk_s3::types::VersioningConfiguration::builder()
                    .status(aws_sdk_s3::types::BucketVersioningStatus::from(ENABLED))
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("region {region}: versioning {bucket} must succeed, got {error:?}")
            });
    }

    /// Put the recorder and the delivery channel, and start recording.
    ///
    /// The delivery bucket is created in this Region first, because `PutDeliveryChannel` names
    /// a bucket that has to exist and whose policy has to admit Config, and is removed again
    /// before recording starts so the only buckets the recorder finds are the row's own.
    async fn recording(&self) {
        let delivery = "config-delivery";
        self.create_bucket(delivery, &[]).await;
        self.s3()
            .put_bucket_policy()
            .bucket(delivery)
            .policy(config_delivery_bucket_policy(delivery))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("policying {delivery} for Config delivery must succeed, got {error:?}")
            });
        self.config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": "the-recorder",
                    "roleARN": "arn:aws:iam::000000000000:role/config-role",
                    "recordingGroup": { "allSupported": true },
                }
            }),
        )
        .await;
        self.config(
            "PutDeliveryChannel",
            &json!({ "DeliveryChannel": { "s3BucketName": delivery } }),
        )
        .await;
        // Amazon S3 refuses to remove a bucket that still holds an object, and
        // `PutDeliveryChannel` leaves its writability probe in the bucket it takes, so the
        // objects go first.
        let held = self
            .s3()
            .list_objects_v2()
            .bucket(delivery)
            .send()
            .await
            .unwrap_or_else(|error| panic!("listing {delivery} must succeed, got {error:?}"));
        for object in held.contents() {
            let Some(key) = object.key() else {
                continue;
            };
            self.s3()
                .delete_object()
                .bucket(delivery)
                .key(key)
                .send()
                .await
                .unwrap_or_else(|error| panic!("removing {key} must succeed, got {error:?}"));
        }
        self.s3()
            .delete_bucket()
            .bucket(delivery)
            .send()
            .await
            .unwrap_or_else(|error| panic!("removing {delivery} must succeed, got {error:?}"));
        self.config(
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": "the-recorder" }),
        )
        .await;
    }

    /// The resource ids `ListDiscoveredResources` reports for `resource_type`.
    async fn discovered(&self, resource_type: &str) -> Vec<String> {
        let body = self
            .config(
                "ListDiscoveredResources",
                &json!({ "resourceType": resource_type }),
            )
            .await;
        body["resourceIdentifiers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|identifier| identifier["resourceId"].as_str().map(ToString::to_string))
            .collect()
    }

    /// The verdict the rule holds per resource, as `GetComplianceDetailsByConfigRule` reports
    /// it: `(resourceId, complianceType)` per recorded result, sorted.
    async fn verdicts(&self, rule: &str) -> Vec<(String, String)> {
        let body = self
            .config(
                "GetComplianceDetailsByConfigRule",
                &json!({ "ConfigRuleName": rule }),
            )
            .await;
        let mut verdicts: Vec<(String, String)> = body["EvaluationResults"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|result| {
                let qualifier = &result["EvaluationResultIdentifier"]["EvaluationResultQualifier"];
                (
                    qualifier["ResourceId"].as_str().unwrap_or_default().to_string(),
                    result["ComplianceType"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        verdicts.sort();
        verdicts
    }

    /// The `ComplianceType` `DescribeComplianceByConfigRule` rolls `rule` up to.
    async fn rule_compliance(&self, rule: &str) -> String {
        let body = self
            .config(
                "DescribeComplianceByConfigRule",
                &json!({ "ConfigRuleNames": [rule] }),
            )
            .await;
        body["ComplianceByConfigRules"][0]["Compliance"]["ComplianceType"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The tags the newest configuration item `GetResourceConfigHistory` reports for `bucket`
    /// records.
    async fn recorded_tags(&self, bucket: &str) -> Vec<(String, String)> {
        let body = self
            .config(
                "GetResourceConfigHistory",
                &json!({ "resourceType": BUCKET_RESOURCE_TYPE, "resourceId": bucket }),
            )
            .await;
        let mut tags: Vec<(String, String)> = body["configurationItems"][0]["tags"]
            .as_object()
            .map(|tags| {
                tags.iter()
                    .map(|(key, value)| {
                        (key.clone(), value.as_str().unwrap_or_default().to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        tags.sort();
        tags
    }
}

/// Look at `condition` until it holds or [`CONVERGENCE_BUDGET`] has passed, and answer the
/// last reading — the wait is for the CONDITION, so a row that reaches it stops there.
async fn poll_until<F, Fut, T>(mut read: F, holds: impl Fn(&T) -> bool) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let reading = read().await;
        if holds(&reading) || Instant::now() >= deadline {
            return reading;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a recorder serving a client of ANY Region reads that Region's buckets — the
/// configuration item it writes carries the tags Amazon S3 reports, and the managed rule whose
/// scope covers the bucket reaches the verdict that bucket's own state earns.
///
/// The rows differ along the Region the whole account is addressed in.
#[tokio::test]
async fn a_recorder_records_the_buckets_of_the_region_it_serves() {
    let regions = [
        ("the default Region", DEFAULT_REGION),
        ("another Region of the same partition", "us-west-2"),
        ("a Region named for another continent", "eu-central-1"),
    ];
    for (case, region) in regions {
        let emulator = Emulator::in_region(region);
        emulator.recording().await;
        emulator
            .create_bucket("plain-bucket", &[(TAG_KEY, TAG_VALUE)])
            .await;
        emulator.create_bucket("versioned-bucket", &[]).await;
        emulator.enable_versioning("versioned-bucket").await;
        emulator
            .config(
                "PutConfigRule",
                &json!({
                    "ConfigRule": {
                        "ConfigRuleName": "versioning",
                        "Source": { "Owner": "AWS", "SourceIdentifier": VERSIONING_RULE },
                        "Scope": { "ComplianceResourceTypes": [BUCKET_RESOURCE_TYPE] },
                    }
                }),
            )
            .await;

        // The inventory: both buckets of this Region, discovered by the recorder's own
        // observation of Amazon S3.
        let discovered = poll_until(
            || emulator.discovered(BUCKET_RESOURCE_TYPE),
            |found: &Vec<String>| {
                found.contains(&"plain-bucket".to_string())
                    && found.contains(&"versioned-bucket".to_string())
            },
        )
        .await;
        for bucket in ["plain-bucket", "versioned-bucket"] {
            assert!(
                discovered.contains(&bucket.to_string()),
                "case {case:?} in {region}: the recorder must discover {bucket}, got \
                 {discovered:?}"
            );
        }

        // The tags the item records are the ones Amazon S3 reports for the bucket, which is
        // what a rule scoped by a tag selects on.
        let tagged = emulator.recorded_tags("plain-bucket").await;
        assert_eq!(
            tagged,
            vec![(TAG_KEY.to_string(), TAG_VALUE.to_string())],
            "case {case:?} in {region}: the recorded item must carry the bucket's tag set, got \
             {tagged:?}"
        );
        let untagged = emulator.recorded_tags("versioned-bucket").await;
        assert!(
            untagged.is_empty(),
            "case {case:?} in {region}: a bucket Amazon S3 reports no tag set for must record \
             none, got {untagged:?}"
        );

        // And the verdict: the unversioned bucket is NON_COMPLIANT, the versioned one
        // COMPLIANT, both read from the state each bucket is really in.
        let verdicts = poll_until(
            || emulator.verdicts("versioning"),
            |placed: &Vec<(String, String)>| placed.len() == 2,
        )
        .await;
        assert_eq!(
            verdicts,
            vec![
                ("plain-bucket".to_string(), NON_COMPLIANT.to_string()),
                ("versioned-bucket".to_string(), COMPLIANT.to_string()),
            ],
            "case {case:?} in {region}: the rule must place each recorded bucket at the verdict \
             its versioning state earns"
        );
        let rolled_up = emulator.rule_compliance("versioning").await;
        assert_eq!(
            rolled_up, NON_COMPLIANT,
            "case {case:?} in {region}: a rule holding a NON_COMPLIANT result must roll up to \
             {NON_COMPLIANT}, got {rolled_up}"
        );
    }
}
