// SPDX-License-Identifier: CC0-1.0

//! What an endpoint's `DataCaptureConfig` asks to be RECORDED of the invocations it serves, over
//! the wire of both SageMaker services.
//!
//! RULE: an endpoint whose deployment carries a `DataCaptureConfig` asking for capture writes one
//! JSON-lines capture record per SAMPLED invocation under the configuration's `DestinationS3Uri`,
//! as the deployment's execution role — so a destination that role may not write (no
//! `s3:PutObject` on it) leaves no object behind, while the invocation itself is answered exactly
//! as it was either way.
//!
//! The delivery BOUNDARY itself — which grant decides a write, and what two deployments sharing
//! one destination bucket hold — is pinned by the cross-service suites
//! `core/router/tests/all/sagemaker_capture_delivery_authorization.rs` and
//! `.../sagemaker_capture_delivery_between_two_deployments.rs`. What this suite adds are the
//! members of the configuration those rows hold fixed, asserted end to end on the SERVED path:
//! whether `EnableCapture` is stated or left to its documented default, the share
//! `InitialSamplingPercentage` names, which halves of the exchange `CaptureOptions` asks for, and
//! the REGION the destination bucket was created in — a bucket outside the default Region is
//! served at its own Region's endpoint, so a capture write addressed to it has to be made for
//! that Region.
//!
//! The emulator and the wire builders are this crate's own harness
//! ([`crate::invocation_authorization::Aws`]), which mounts both SageMaker services, Amazon S3 and
//! IAM on ONE shared engine and signs every call for the Region a suite chooses — so what the
//! assertions read back is what those services wrote, and nothing about standing the flow up is a
//! second copy. What this file holds is the capture-specific part: the artifact, the execution
//! role's own policy, the deployment carrying a capture configuration, and the readings of the
//! destination. The roles carry the read of the one artifact object and the row's own write grant
//! and NOTHING else, as the recorded execution roles do.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::model_archive;

use crate::invocation_authorization::Aws;

/// The account every ARN in this suite carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The access-key id standing for the account's own published credential, which holds no IAM
/// policies of its own — so what a row observes is the ENDPOINT's execution role rather than the
/// caller's own grant. The same credential the harness makes every fixture with.
const ACCOUNT_KEY: &str = "AKIDEMULATOR000000000";

/// The bucket holding the model artifact the endpoints are deployed with.
const ARTIFACT_BUCKET: &str = "sagemaker-capture-artifacts";

/// The bucket every row's capture destination is in, which is NOT the artifact's: a capture
/// destination is a location of its own.
const CAPTURE_BUCKET: &str = "sagemaker-capture-records";

/// Where the artifact is held, as a container's own `model.tar.gz`.
const ARTIFACT_KEY: &str = "model/xgboost-model.tar.gz";

/// The file the artifact archive carries the model in, as the gradient-boosting container names
/// the model it writes.
const ARTIFACT_ENTRY: &str = "xgboost-model";

/// The one production variant every row's endpoint hosts.
const VARIANT: &str = "AllTraffic";

/// The media type the payloads are offered under, and so the form a capture record of them
/// carries.
const CSV: &str = "text/csv";

/// How long an endpoint is polled for the status it has to reach, and how often. What the poll
/// waits for is the CONDITION, re-read in a loop, so a loaded host cannot fail a case the clock
/// would have served.
const SETTLE_BUDGET: Duration = Duration::from_secs(120);
const SETTLE_POLL: Duration = Duration::from_millis(10);

/// `PUT /<bucket>` — `CreateBucket`, in the emulator's own Region: a Region other than the
/// default is named by `CreateBucketConfiguration$LocationConstraint`, which is "the AWS Region
/// where the bucket resides" and so the Region whose endpoint serves it.
pub(crate) async fn given_bucket(aws: &Aws, bucket: &str) {
    let configuration = match aws.region() {
        "us-east-1" => Vec::new(),
        region => format!(
            "<CreateBucketConfiguration><LocationConstraint>{region}\
             </LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    };
    let (status, body) = aws.s3("PUT", &format!("/{bucket}"), &configuration).await;
    assert_eq!(
        status,
        200,
        "the bucket {bucket} must be created in {}, got {status} {}",
        aws.region(),
        String::from_utf8_lossy(&body)
    );
}

/// `PUT /<bucket>/<key>` — `PutObject`.
pub(crate) async fn given_object(aws: &Aws, bucket: &str, key: &str, body: &[u8]) {
    let (status, answered) = aws.s3("PUT", &format!("/{bucket}/{key}"), body).await;
    assert_eq!(
        status,
        200,
        "the object {key} must be stored, got {status} {}",
        String::from_utf8_lossy(&answered)
    );
}

/// The keys Amazon S3 lists under `prefix`, read through `ListObjectsV2` — and the listing is
/// asserted COMPLETE, so a case can never read a short page as an empty destination.
async fn listed_keys(aws: &Aws, bucket: &str, prefix: &str) -> Vec<String> {
    let (status, body) = aws
        .s3("GET", &format!("/{bucket}?list-type=2&prefix={prefix}"), &[])
        .await;
    assert_eq!(
        status,
        200,
        "the listing of {bucket}/{prefix} must be served, got {status} {}",
        String::from_utf8_lossy(&body)
    );
    let listing = String::from_utf8_lossy(&body).to_string();
    assert!(
        listing.contains("<IsTruncated>false</IsTruncated>"),
        "the listing of {bucket}/{prefix} must hold every key of the prefix, got {listing}"
    );
    listing
        .split("<Key>")
        .skip(1)
        .filter_map(|tail| tail.split_once("</Key>").map(|(key, _)| key.to_string()))
        .collect()
}

/// Hold an execution role in IAM carrying `document`, trusting the SageMaker service principal
/// that assumes a deployment's role, and answer its ARN.
pub(crate) async fn given_execution_role(aws: &Aws, role_name: &str, document: &Value) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "sagemaker.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    });
    aws.role_carrying(role_name, &trust, &[document.to_string()])
        .await
}

/// One real-time invocation of `endpoint` under the account's own credential, carrying the
/// payload as comma-separated values and the inference id the record must report.
async fn invoke(aws: &Aws, endpoint: &str, inference_id: &str, body: &[u8]) -> (u16, Vec<u8>) {
    aws.invoke_payload(
        ACCOUNT_KEY,
        aws.region(),
        &crate::harness::invocations(endpoint),
        &[
            ("content-type", CSV),
            ("x-amzn-sagemaker-inference-id", inference_id),
        ],
        body,
    )
    .await
}

/// Deploy `endpoint` from a model that runs as `role_arn` and a configuration carrying
/// `data_capture`, and poll until the endpoint reports `InService`.
async fn deploy(aws: &Aws, case: &str, endpoint: &str, role_arn: &str, data_capture: &Value) {
    let model = format!("{endpoint}-model");
    let config = format!("{endpoint}-config");
    aws.control(
        "CreateModel",
        &json!({
            "ModelName": model,
            "ExecutionRoleArn": role_arn,
            "PrimaryContainer": {
                "Image": format!("{ACCOUNT}.dkr.ecr.{}.amazonaws.com/xgboost:1", aws.region()),
                "ModelDataUrl": format!("s3://{ARTIFACT_BUCKET}/{ARTIFACT_KEY}"),
            },
        }),
    )
    .await;
    aws.control(
        "CreateEndpointConfig",
        &json!({
            "EndpointConfigName": config,
            "ProductionVariants": [{
                "VariantName": VARIANT,
                "ModelName": model,
                "InitialInstanceCount": 1,
                "InstanceType": "ml.m5.large",
            }],
            "DataCaptureConfig": data_capture,
        }),
    )
    .await;
    aws.control(
        "CreateEndpoint",
        &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
    )
    .await;
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let described = aws
            .control("DescribeEndpoint", &json!({ "EndpointName": endpoint }))
            .await;
        if described["EndpointStatus"].as_str() == Some("InService") {
            assert_eq!(
                described.get("FailureReason"),
                None,
                "case {case:?}: capture permissions do not gate hosting, got {described}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the endpoint never reached InService; last read {described}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The artifact a deployed gradient-boosting container holds: the serialized model of one tree,
/// in the archive the container uploads, under the file name that container writes its model as.
pub(crate) fn artifact() -> Vec<u8> {
    let document = json!({
        "learner": {
            "learner_model_param": { "base_score": "5E-1", "num_feature": "4", "num_class": "0" },
            "objective": { "name": "reg:squarederror" },
            "gradient_booster": {
                "name": "gbtree",
                "model": {
                    "trees": [{
                        "split_indices": [0, 0, 0],
                        "split_conditions": [1.0, -2.0, 3.0],
                        "left_children": [1, -1, -1],
                        "right_children": [2, -1, -1],
                        "base_weights": [0.0, -2.0, 3.0],
                        "default_left": [1, 0, 0],
                    }],
                    "tree_info": [0],
                },
            },
        },
    })
    .to_string()
    .into_bytes();
    model_archive(&[(ARTIFACT_ENTRY.to_string(), document)]).expect("the archive is built")
}

/// The identity-based policy an execution role carries: the read of the one artifact object every
/// row needs, plus the capture write only the granted rows get. Deliberately no `s3:ListBucket`
/// and no bucket-wide grant, so a delivery that needed one would fail every row.
fn execution_policy(may_write_capture: bool) -> Value {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": "s3:GetObject",
        "Resource": format!("arn:aws:s3:::{ARTIFACT_BUCKET}/{ARTIFACT_KEY}"),
    })];
    if may_write_capture {
        statements.push(json!({
            "Effect": "Allow",
            "Action": "s3:PutObject",
            "Resource": format!("arn:aws:s3:::{CAPTURE_BUCKET}/capture/*"),
        }));
    }
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One row of the capture table.
struct Row {
    case: &'static str,
    /// The label the row's own endpoint, role and destination prefix are named after.
    label: &'static str,
    /// Whether the endpoint's execution role is granted `s3:PutObject` on the destination.
    may_write_capture: bool,
    /// `EnableCapture`, left unstated where the row relies on its documented default.
    enable_capture: Option<bool>,
    /// `InitialSamplingPercentage`.
    sampling_percentage: i32,
    /// The `CaptureMode`s `CaptureOptions` asks for.
    capture_modes: &'static [&'static str],
    /// Whether the invocations must leave a capture object behind.
    captured: bool,
}

/// The capture table: the rows differ along the grant in force, whether `EnableCapture` is stated
/// or defaulted, the sampling share, and the halves of the exchange asked for.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the execution role is granted the write",
            label: "withwrite",
            may_write_capture: true,
            enable_capture: Some(true),
            sampling_percentage: 100,
            capture_modes: &["Input", "Output"],
            captured: true,
        },
        Row {
            case: "the execution role holds no grant on the destination",
            label: "nowrite",
            may_write_capture: false,
            enable_capture: Some(true),
            sampling_percentage: 100,
            capture_modes: &["Input", "Output"],
            captured: false,
        },
        Row {
            case: "capture left to its documented default",
            label: "defaulted",
            may_write_capture: true,
            enable_capture: None,
            sampling_percentage: 100,
            capture_modes: &["Input", "Output"],
            captured: true,
        },
        Row {
            case: "capture turned off",
            label: "disabled",
            may_write_capture: true,
            enable_capture: Some(false),
            sampling_percentage: 100,
            capture_modes: &["Input", "Output"],
            captured: false,
        },
        Row {
            case: "no share of the requests sampled",
            label: "unsampled",
            may_write_capture: true,
            enable_capture: Some(true),
            sampling_percentage: 0,
            capture_modes: &["Input", "Output"],
            captured: false,
        },
        Row {
            case: "only the request half asked for",
            label: "inputonly",
            may_write_capture: true,
            enable_capture: Some(true),
            sampling_percentage: 100,
            capture_modes: &["Input"],
            captured: true,
        },
        Row {
            case: "both halves asked for as one option",
            label: "bothhalves",
            may_write_capture: true,
            enable_capture: Some(true),
            sampling_percentage: 100,
            capture_modes: &["InputAndOutput"],
            captured: true,
        },
    ]
}

/// The payloads one row invokes its endpoint with: two records, so two sampled invocations leave
/// two records behind rather than one overwriting the other.
const PAYLOADS: [&str; 2] = ["0.5,0.5,0.5,0.5\n", "1.5,0.5,0.5,0.5\n"];

/// THE RULE, in the default Region: a sampled invocation of an endpoint whose deployment asks for
/// capture leaves one capture record under the configured destination, written as the
/// deployment's execution role — and whatever capture does, the invocation is answered exactly as
/// it was.
#[tokio::test]
async fn a_served_invocation_is_captured_under_the_configured_destination() {
    capture_table("us-east-1").await;
}

/// THE SAME RULE where the destination bucket was created OUTSIDE the default Region: such a
/// bucket is served at its own Region's endpoint, so the capture write has to be addressed there
/// too — a write made for another Region would reach no bucket and deliver nothing.
#[tokio::test]
async fn capture_lands_in_a_destination_bucket_outside_the_default_region() {
    capture_table("us-west-2").await;
}

/// The whole table, driven in `region`: every call of the row is signed for it and both buckets
/// are created in it.
async fn capture_table(region: &'static str) {
    let aws = Aws::in_region(region);
    given_bucket(&aws, ARTIFACT_BUCKET).await;
    given_bucket(&aws, CAPTURE_BUCKET).await;
    given_object(&aws, ARTIFACT_BUCKET, ARTIFACT_KEY, &artifact()).await;

    for row in rows() {
        let case = row.case;
        let role = given_execution_role(
            &aws,
            &format!("capture-{}", row.label),
            &execution_policy(row.may_write_capture),
        )
        .await;
        let endpoint = format!("capture-{}", row.label);
        let prefix = format!("capture/{}", row.label);
        let mut capture = json!({
            "InitialSamplingPercentage": row.sampling_percentage,
            "DestinationS3Uri": format!("s3://{CAPTURE_BUCKET}/{prefix}"),
            "CaptureOptions": row
                .capture_modes
                .iter()
                .map(|mode| json!({ "CaptureMode": mode }))
                .collect::<Vec<Value>>(),
        });
        if let Some(enable) = row.enable_capture {
            capture["EnableCapture"] = json!(enable);
        }
        deploy(&aws, case, &endpoint, &role, &capture).await;

        // Whatever capture does, the inference itself is answered: the model the artifact carries
        // computes the body, and nothing about a capture write reaches the caller.
        for (index, payload) in PAYLOADS.iter().enumerate() {
            let (status, body) = invoke(
                &aws,
                &endpoint,
                &format!("{}-{index}", row.label),
                payload.as_bytes(),
            )
            .await;
            assert_eq!(
                status,
                200,
                "case {case:?} in {region}: expected the invocation to be served, got {status} \
                 with {}",
                String::from_utf8_lossy(&body)
            );
        }

        let keys = listed_keys(&aws, CAPTURE_BUCKET, &format!("{prefix}/")).await;
        if !row.captured {
            assert!(
                keys.is_empty(),
                "case {case:?} in {region}: expected no capture object under {prefix}/, got \
                 {keys:?}"
            );
            continue;
        }
        assert_eq!(
            keys.len(),
            PAYLOADS.len(),
            "case {case:?} in {region}: expected one capture object per sampled invocation under \
             {prefix}/, got {keys:?}"
        );
        // The key is laid out under the destination prefix by endpoint and variant, which is what
        // makes a destination readable per endpoint.
        for key in &keys {
            assert!(
                key.starts_with(&format!("{prefix}/{endpoint}/{VARIANT}/")),
                "case {case:?} in {region}: expected a key under {prefix}/{endpoint}/{VARIANT}/, \
                 got {key:?}"
            );
        }

        // And each record is the exchange the endpoint served: the request half as the text it
        // was, the answer half only where the configuration asked for it.
        let records = captured_records(&aws, case, &keys).await;
        let inputs: Vec<String> = records
            .iter()
            .filter_map(|record| {
                record["captureData"]["endpointInput"]["data"]
                    .as_str()
                    .map(str::to_string)
            })
            .collect();
        for payload in PAYLOADS {
            assert!(
                inputs.iter().any(|data| data == payload),
                "case {case:?} in {region}: expected a record of the payload {payload:?}, got \
                 {inputs:?}"
            );
        }
        let wants_output = row
            .capture_modes
            .iter()
            .any(|mode| *mode == "Output" || *mode == "InputAndOutput");
        for record in &records {
            assert_eq!(
                record["captureData"]["endpointInput"]["encoding"].as_str(),
                Some("CSV"),
                "case {case:?} in {region}: a payload offered as {CSV} is recorded as the text it \
                 was, got {record}"
            );
            assert_eq!(
                record["captureData"]["endpointInput"]["observedContentType"].as_str(),
                Some(CSV),
                "case {case:?} in {region}: the record names the content type the payload arrived \
                 under, got {record}"
            );
            assert_eq!(
                record["captureData"]
                    .get("endpointOutput")
                    .is_some_and(|half| half["data"].is_string()),
                wants_output,
                "case {case:?} in {region}: the answer half is recorded only where CaptureOptions \
                 asks for it, got {record}"
            );
            assert!(
                record["eventMetadata"]["inferenceId"]
                    .as_str()
                    .is_some_and(|id| id.starts_with(row.label)),
                "case {case:?} in {region}: the record carries the InferenceId the request named, \
                 got {record}"
            );
            assert!(
                record["eventMetadata"]["eventId"].as_str().is_some(),
                "case {case:?} in {region}: the record names the event it is, got {record}"
            );
        }
    }
}

/// The records the capture objects `keys` names hold: one JSON document per line, read back
/// through `GetObject`.
async fn captured_records(aws: &Aws, case: &str, keys: &[String]) -> Vec<Value> {
    let mut records = Vec::new();
    for key in keys {
        let (status, body) = aws.s3("GET", &format!("/{CAPTURE_BUCKET}/{key}"), &[]).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: the capture object {key} must be served, got {status} {}",
            String::from_utf8_lossy(&body)
        );
        let text = String::from_utf8_lossy(&body).to_string();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            records.push(serde_json::from_str(line).unwrap_or_else(|error| {
                panic!("case {case:?}: the capture object {key} holds JSON records: {error}")
            }));
        }
    }
    assert!(
        !records.is_empty(),
        "case {case:?}: the capture objects {keys:?} hold records"
    );
    records
}
