// SPDX-License-Identifier: CC0-1.0

//! The WHOLE AWS Config bring-up declared by ONE CloudFormation stack — the delivery bucket,
//! the bucket policy AWS documents for it, the role the recorder runs as, the configuration
//! recorder and the delivery channel — deployed in the Region the stack is created in.
//!
//! RULE: a call this emulator makes into another emulated service on a caller's behalf is
//! addressed at, and signed for, the Region of the call that asked for it — the Region a
//! stack is created in for every resource that stack provisions, and the Region the delivery
//! bucket belongs to for the policy read and the object write a configuration-snapshot
//! delivery makes. A SigV4 credential scope names the Region whose endpoint a request was
//! built for, so a call signed for one Region and addressed at another Region's endpoint
//! presents a scope that endpoint does not sign under and is refused for its authorization
//! header rather than served (Amazon S3 answers `AuthorizationHeaderMalformed` for exactly
//! that, and serves a bucket only at the endpoint of the Region it was created in).
//!
//! So a bring-up stack reaches `CREATE_COMPLETE` in EVERY Region the emulator serves, Config's
//! own reads answer with the recorder and the channel THAT stack created, and a snapshot
//! delivery through that channel settles `lastStatus` `SUCCESS` with `lastSuccessfulTime` set,
//! no `lastErrorCode`/`lastErrorMessage` and the snapshot object sitting in the stack's own
//! bucket. `DeliverConfigSnapshot` models no error for the delivery itself
//! (`NoSuchDeliveryChannelException` / `NoAvailableConfigurationRecorderException` /
//! `NoRunningConfigurationRecorderException` are its only errors), so once the call is
//! accepted the outcome is raised nowhere but that status and the object.
//!
//! Why it matters: the documented way to stand AWS Config up is one stack carrying the
//! bucket, the recorder and the channel, so a stack whose plain `AWS::S3::Bucket` cannot be
//! created rolls back before the recorder exists and Config cannot be brought up as code at
//! all. And a client that polls `DescribeDeliveryChannelStatus` for a successful snapshot
//! before reading the delivered object never proceeds while the leg reports a failure — a
//! failure whose wording blames the caller's own credentials for an internal address.
//!
//! The rows differ along the one thing the rule generalises over: the Region the stack, the
//! bucket, the recorder and the channel belong to — the Region a request naming none is served
//! in, and three others. Everything else about a row is held constant.
//!
//! Four services are mounted on ONE engine, because the bring-up spans them: CloudFormation
//! makes the provisioning calls, Amazon S3 holds the bucket and answers about its policy, IAM
//! answers whether Config may assume the recorder's role, and Config records and delivers.
//! CloudFormation and Config are driven over the wire, the way a client drives them; the
//! delivered object is read with the AWS SDK for S3 over the emulator's own in-process
//! callback, addressed at the Region the row's bucket lives in.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

// The declarations a stack-provisioned Config delivery pipeline is made of, written ONCE by
// the suite that provisions the bucket, its policy and the recorder's role
// (`cloudformation_provisioned_snapshot_delivery`); this suite adds the recorder and the
// channel to the same three and deploys the lot in each Region.
use crate::cloudformation_provisioned_snapshot_delivery::{
    delivery_bucket_policy, elements, every_object, form_encode, outputs_of,
    recorder_trust_policy, BUCKET_LOGICAL_ID, POLICY_LOGICAL_ID, ROLE_LOGICAL_ID,
};

/// The logical ids this suite's template adds to the three above.
const RECORDER_LOGICAL_ID: &str = "ConfigurationRecorder";
/// See [`RECORDER_LOGICAL_ID`].
const CHANNEL_LOGICAL_ID: &str = "DeliveryChannel";

/// The stack outputs a row reads the provisioned resources' own names out of — each the
/// `Ref` of its resource, which for all three types is the name Config addresses it by.
const BUCKET_OUTPUT: &str = "BucketName";
/// See [`BUCKET_OUTPUT`].
const RECORDER_OUTPUT: &str = "RecorderName";
/// See [`BUCKET_OUTPUT`].
const CHANNEL_OUTPUT: &str = "ChannelName";

/// The terminal status a stack whose every resource was created reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `lastStatus` a delivery that was performed reports. The model spells
/// `com.amazonaws.configservice#DeliveryStatus` as `Success`; the service answers it
/// upper-cased, which is pinned here as a literal.
const SUCCESS: &str = "SUCCESS";

/// The Region a request that states none is served in: "If you don't specify a Region, the
/// bucket is created in the US East (N. Virginia) Region (us-east-1)" (`CreateBucket`).
const DEFAULT_REGION: &str = "us-east-1";

/// How long a poll waits for work the clock owes — the stack's resources, the recorder status
/// transition and the delivery, each due a fraction of a second after the call that made it
/// due. Many spans' worth of slack, so the deadline is here only so a condition that never
/// holds reports what the read did answer instead of hanging; nothing below asserts on how
/// long anything took.
const BUDGET: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The account id every ARN this emulator mints carries.
fn account_id() -> &'static str {
    ::emulator_server::emulator_account_id()
}

/// CloudFormation, Amazon S3, IAM and Config over one shared engine, every call of this
/// harness made in ONE Region.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    region: &'static str,
}

impl Emulator {
    fn new(region: &'static str) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's concern, not any of these services'.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            router,
            callback,
            region,
        }
    }

    /// A SigV4 `Authorization` header whose credential scope names this harness's Region and
    /// `signing_name` — the key the router claims a request by and each handler reads its
    /// Region from. Nothing is verified: this router runs with request authentication off.
    fn authorization(&self, signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{}/{signing_name}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=deadbeef",
            self.region
        )
    }

    /// One CloudFormation action over its awsQuery wire.
    async fn cloudformation(&self, action: &str, members: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-15");
        for (name, value) in members {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "host",
                format!("cloudformation.{}.amazonaws.com", self.region),
            )
            .header("authorization", self.authorization("cloudformation"))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(bytes::Bytes::from(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// One Config call (`awsJson1_1`), answering the status and the parsed body.
    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("config.{}.amazonaws.com", self.region))
            .header("authorization", self.authorization("config"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// A Config call that must answer 200.
    async fn config(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {operation}, got {status} with {parsed}"
        );
        parsed
    }

    /// An S3 client over the in-process callback, addressed at this harness's Region — the
    /// endpoint the buckets of that Region are served at.
    fn s3(&self) -> aws_sdk_s3::Client {
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(self.region.to_string()))
            .endpoint_url(format!("https://s3.{}.amazonaws.com", self.region))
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
}

/// The template a row deploys: the delivery bucket, the documented bucket policy on it, the
/// role the recorder runs as, the configuration recorder itself and the delivery channel it
/// delivers through — with each resource's own `Ref` published as an output, which is what a
/// client reads the provisioned recorder and channel back by.
fn template(bucket: &str, recorder: &str, channel: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "An AWS Config bring-up: delivery bucket, policy, role, recorder, channel",
        "Resources": {
            BUCKET_LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": bucket },
            },
            POLICY_LOGICAL_ID: {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": { "Ref": BUCKET_LOGICAL_ID },
                    "PolicyDocument": delivery_bucket_policy(every_object()),
                },
            },
            ROLE_LOGICAL_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": recorder_trust_policy() },
            },
            RECORDER_LOGICAL_ID: {
                "Type": "AWS::Config::ConfigurationRecorder",
                "Properties": {
                    "Name": recorder,
                    "RoleARN": { "Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"] },
                    "RecordingGroup": {
                        "AllSupported": true,
                        "IncludeGlobalResourceTypes": false,
                    },
                },
            },
            CHANNEL_LOGICAL_ID: {
                "Type": "AWS::Config::DeliveryChannel",
                // Config takes a channel only once it could deliver through it: the bucket's
                // policy has to be in force and the recorder it delivers for has to exist, so
                // the channel is declared to depend on both.
                "DependsOn": [POLICY_LOGICAL_ID, RECORDER_LOGICAL_ID],
                "Properties": {
                    "Name": channel,
                    "S3BucketName": { "Ref": BUCKET_LOGICAL_ID },
                },
            },
        },
        "Outputs": {
            BUCKET_OUTPUT: { "Value": { "Ref": BUCKET_LOGICAL_ID } },
            RECORDER_OUTPUT: { "Value": { "Ref": RECORDER_LOGICAL_ID } },
            CHANNEL_OUTPUT: { "Value": { "Ref": CHANNEL_LOGICAL_ID } },
        },
    })
    .to_string()
}

/// Create the row's stack and read it until it reaches a terminal status; answer the
/// `DescribeStacks` body of that observation.
async fn create_and_settle(case: &str, emulator: &Emulator, stack: &str, template: &str) -> String {
    let (status, body) = emulator
        .cloudformation(
            "CreateStack",
            &[
                ("StackName", stack),
                ("TemplateBody", template),
                // The template declares an IAM role, so the request acknowledges it.
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, described) = emulator
            .cloudformation("DescribeStacks", &[("StackName", stack)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
        );
        let reported = stack_status(&described);
        if reported.ends_with("_COMPLETE") || reported.ends_with("_FAILED") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stack to settle, it is still {reported:?} in {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `StackStatus` a `DescribeStacks` answer reports.
fn stack_status(described: &str) -> String {
    elements(described, "StackStatus")
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// Read the recorder's status until Config reports it recording.
async fn await_recording(case: &str, emulator: &Emulator, recorder: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let reported = emulator
            .config(
                case,
                "DescribeConfigurationRecorderStatus",
                &json!({ "ConfigurationRecorderNames": [recorder] }),
            )
            .await;
        let status = reported["ConfigurationRecordersStatus"][0].clone();
        if status["recording"] == json!(true) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the recorder to be recording, got {status}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Read the channel's `configSnapshotDeliveryInfo` until the delivery reports a terminal
/// status, and answer it.
async fn await_settled_delivery(case: &str, emulator: &Emulator, channel: &str) -> Value {
    let deadline = Instant::now() + BUDGET;
    loop {
        let reported = emulator
            .config(
                case,
                "DescribeDeliveryChannelStatus",
                &json!({ "DeliveryChannelNames": [channel] }),
            )
            .await;
        let info = reported["DeliveryChannelsStatus"][0]["configSnapshotDeliveryInfo"].clone();
        if info["lastStatus"].is_string() {
            return info;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the delivery to reach a terminal lastStatus, got {info}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The object `PutDeliveryChannel` leaves in the bucket it takes: Config's writability
/// probe, written when the CHANNEL is established rather than by any delivery, so the
/// assertions below about what a DELIVERY writes leave it out.
const WRITABILITY_PROBE_FILE: &str = "ConfigWritabilityCheckFile";

/// Every key the delivery bucket holds that a delivery wrote, read at the Region the bucket
/// lives in.
async fn delivered_keys(case: &str, emulator: &Emulator, bucket: &str) -> Vec<String> {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: listing {bucket} must succeed, got {error:?}")
        });
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .filter(|key| !key.ends_with(WRITABILITY_PROBE_FILE))
        .collect()
}

/// Read the delivery bucket until it holds a key carrying `snapshot_id`, and answer every key
/// it holds.
async fn await_delivered_keys(
    case: &str,
    emulator: &Emulator,
    bucket: &str,
    snapshot_id: &str,
) -> Vec<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let keys = delivered_keys(case, emulator, bucket).await;
        if keys.iter().any(|key| key.contains(snapshot_id)) {
            return keys;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a delivered object naming {snapshot_id}, got {keys:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The entry of a Config list read whose `name` is `wanted`.
fn listed_by_name(case: &str, answered: &Value, list: &str, wanted: &str) -> Value {
    answered[list]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: {list} must be a list, got {answered}"))
        .iter()
        .find(|entry| entry["name"] == json!(wanted))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {wanted:?} among the reported {list}, got {answered}")
        })
        .clone()
}

#[tokio::test]
async fn a_stack_declared_bring_up_records_and_delivers_in_the_region_it_was_created_in() {
    // The rows differ along the Region alone: the one a request that names none is served in,
    // and three others of other partitions' shape.
    let regions: [&str; 4] = [DEFAULT_REGION, "us-west-2", "eu-central-1", "ap-southeast-2"];

    for region in regions {
        let case = region;
        let emulator = Emulator::new(region);
        let stack = format!("config-bring-up-{region}");
        let bucket = format!("config-bring-up-{region}");
        let recorder = format!("recorder-{region}");
        let channel = format!("channel-{region}");

        // The bring-up is DECLARED: nothing below is created by hand.
        let described = create_and_settle(
            case,
            &emulator,
            &stack,
            &template(&bucket, &recorder, &channel),
        )
        .await;
        let reported_status = stack_status(&described);
        assert_eq!(
            reported_status, CREATE_COMPLETE,
            "case {case:?}: expected the bring-up stack to create completely, got {described}"
        );

        let outputs = outputs_of(&described);
        let provisioned_bucket = outputs.get(BUCKET_OUTPUT).cloned().unwrap_or_default();
        let provisioned_recorder = outputs.get(RECORDER_OUTPUT).cloned().unwrap_or_default();
        let provisioned_channel = outputs.get(CHANNEL_OUTPUT).cloned().unwrap_or_default();
        assert_eq!(
            (
                provisioned_bucket.as_str(),
                provisioned_recorder.as_str(),
                provisioned_channel.as_str(),
            ),
            (bucket.as_str(), recorder.as_str(), channel.as_str()),
            "case {case:?}: each resource's Ref is the name it was declared under, got \
             {outputs:?}"
        );

        // Config's OWN read answers with the recorder the stack created, running as the role
        // the stack created with it — which is the read a client brings Config up as code by.
        let recorders = emulator
            .config(case, "DescribeConfigurationRecorders", &json!({}))
            .await;
        let reported_recorder =
            listed_by_name(case, &recorders, "ConfigurationRecorders", &recorder);
        let role_prefix = format!("arn:aws:iam::{}:role/", account_id());
        assert!(
            reported_recorder["roleARN"]
                .as_str()
                .is_some_and(|arn| arn.starts_with(&role_prefix)),
            "case {case:?}: the provisioned recorder runs as the stack's own role, got \
             {reported_recorder}"
        );

        // And with the channel the stack created, pointed at the stack's own bucket.
        let channels = emulator
            .config(case, "DescribeDeliveryChannels", &json!({}))
            .await;
        let reported_channel = listed_by_name(case, &channels, "DeliveryChannels", &channel);
        assert_eq!(
            reported_channel["s3BucketName"],
            json!(bucket),
            "case {case:?}: the provisioned channel delivers into the stack's bucket, got \
             {reported_channel}"
        );

        emulator
            .config(
                case,
                "StartConfigurationRecorder",
                &json!({ "ConfigurationRecorderName": recorder }),
            )
            .await;
        await_recording(case, &emulator, &recorder).await;

        // The delivery: accepted, then PERFORMED into a bucket of this Region.
        let answered = emulator
            .config(
                case,
                "DeliverConfigSnapshot",
                &json!({ "deliveryChannelName": channel }),
            )
            .await;
        let snapshot_id = answered["configSnapshotId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a configSnapshotId, got {answered}"))
            .to_string();

        let info = await_settled_delivery(case, &emulator, &channel).await;
        assert_eq!(
            info["lastStatus"],
            json!(SUCCESS),
            "case {case:?}: a delivery that wrote its object reports {SUCCESS}, got {info}"
        );
        for member in ["lastErrorCode", "lastErrorMessage"] {
            assert!(
                info.get(member).is_none(),
                "case {case:?}: a delivery that succeeded reports no {member}, got {info}"
            );
        }
        let attempt = info["lastAttemptTime"].as_f64().unwrap_or_default();
        let successful = info["lastSuccessfulTime"].as_f64().unwrap_or_default();
        assert!(
            attempt > 0.0 && successful >= attempt,
            "case {case:?}: the delivery succeeded at or after it was attempted, got {info}"
        );

        // The object is there, in the bucket of THIS Region, under the delivery path of the
        // account and the Region it was recorded for.
        let keys = await_delivered_keys(case, &emulator, &bucket, &snapshot_id).await;
        assert_eq!(
            keys.len(),
            1,
            "case {case:?}: one delivery writes one object, got {keys:?}"
        );
        let key = keys[0].clone();
        let expected_root = format!("AWSLogs/{}/Config/{region}/", account_id());
        assert!(
            key.starts_with(&expected_root) && key.ends_with(".json.gz"),
            "case {case:?}: expected a gzip-named key under {expected_root:?}, got {key:?}"
        );
    }
}
