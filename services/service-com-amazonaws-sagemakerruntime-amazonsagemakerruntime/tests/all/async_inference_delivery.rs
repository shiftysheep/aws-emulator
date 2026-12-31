// SPDX-License-Identifier: CC0-1.0

//! What an ACCEPTED asynchronous submission does, end to end over the wire of both SageMaker
//! services and Amazon S3.
//!
//! RULE: `InvokeEndpointAsync` answers 202 to the QUEUEING of a submission and reports where
//! its result will be; the service then reads the payload the submission named — the object
//! its `InputLocation` addresses, in either spelling that member admits, or the inline `Body`
//! — hands those exact bytes to the model deployed behind the endpoint, and writes the model's
//! response as an object at the returned `OutputLocation`. Where nothing answered the
//! submission, the failure is written at the returned `FailureLocation` instead and NO object
//! appears at the output location. A client that polls the location it was handed therefore
//! reads the answer there, which is the whole promise-then-poll protocol.
//!
//! The rows span what the rule generalises over: WHICH spelling of the input source the
//! submission carried (an `s3://` URI, the object's virtual-hosted HTTPS URL, its path-style
//! HTTPS URL, an inline body), and where the request asked its objects to be placed
//! (`S3OutputPathExtension` and `Filename`, which name BOTH sides of the placement). Beside
//! the table: the same bytes submitted inline and by reference give the model the same input,
//! and a submission nothing answered lands at the failure location alone.
//!
//! The model is not synthesised anywhere here: the SAME artifact serves a real-time endpoint
//! deployed from the same model, and what the asynchronous object holds is asserted to be what
//! that real-time invocation answers for the same payload.
//!
//! The emulator is this crate's own harness ([`crate::invocation_authorization::Aws`]), which
//! mounts both SageMaker services, Amazon S3 and IAM on ONE shared engine, so every object the
//! assertions read back is one those services wrote.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::data_capture_delivery::{artifact, given_bucket, given_execution_role, given_object};
use crate::harness::async_inference_config;
use crate::invocation_authorization::Aws;

/// The access-key id standing for the account's own published credential, which holds no IAM
/// policies of its own — the same credential the harness makes every fixture with.
const ACCOUNT_KEY: &str = "AKIDEMULATOR000000000";

/// The Region every call of this suite is signed for, and so the Region its bucket lives in.
const REGION: &str = "us-east-1";

/// The one bucket this suite holds: the artifact, the submitted payloads, and both reported
/// locations.
const BUCKET: &str = "sagemaker-async-inference";

/// Where the artifact is held, as a container's own `model.tar.gz`.
const ARTIFACT_KEY: &str = "model/xgboost-model.tar.gz";

/// The endpoint's configured asynchronous-inference paths.
const OUTPUT_PATH: &str = "s3://sagemaker-async-inference/out";
const FAILURE_PATH: &str = "s3://sagemaker-async-inference/fail";

/// The media type the payloads are offered under, which is one a SageMaker inference container
/// reads records in.
const CSV: &str = "text/csv";

/// The one production variant every endpoint of this suite hosts.
const VARIANT: &str = "AllTraffic";

/// How long a condition is polled for, and how often. What a poll waits for is the CONDITION,
/// re-read in a loop, so a loaded host cannot fail a case the clock would have served.
const BUDGET: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(10);

/// The payload one row submits: four feature values, the width the artifact's model was fitted
/// on.
const PAYLOAD: &[u8] = b"0.5,0.5,0.5,0.5\n";

/// A second payload, so a row's answer cannot be mistaken for another row's.
const OTHER_PAYLOAD: &[u8] = b"1.5,0.5,0.5,0.5\n";

/// One row of the input-source table: the case, the payload it submits, the key it stages that
/// payload under (none for an inline submission), and the `InputLocation` it sends — built from
/// that key.
struct Row {
    case: &'static str,
    payload: &'static [u8],
    key: Option<&'static str>,
    location: fn(&str) -> Option<String>,
}

/// The rows: every spelling of an input source `InputLocation`'s own pattern
/// (`^(https|s3)://([^/]+)/?(.*)$`) admits, plus the inline source.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an s3 URI",
            payload: PAYLOAD,
            key: Some("in/by-uri.csv"),
            location: |key| Some(format!("s3://{BUCKET}/{key}")),
        },
        Row {
            case: "a virtual-hosted https object URL",
            payload: OTHER_PAYLOAD,
            key: Some("in/by-virtual-host.csv"),
            location: |key| Some(format!("https://{BUCKET}.s3.{REGION}.amazonaws.com/{key}")),
        },
        Row {
            case: "a path-style https object URL",
            payload: PAYLOAD,
            key: Some("in/by-path.csv"),
            location: |key| Some(format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{key}")),
        },
        Row {
            case: "an inline body",
            payload: OTHER_PAYLOAD,
            key: None,
            location: |_| None,
        },
    ]
}

/// THE RULE: whichever way a submission names its input, the model behind the endpoint is
/// applied to those exact bytes and its response is the object at the returned
/// `OutputLocation`.
#[tokio::test]
async fn an_accepted_submission_writes_the_models_answer_at_the_returned_output_location() {
    let aws = Aws::in_region(REGION);
    let role = given_deployment(&aws).await;
    // The same model behind a REAL-TIME endpoint: what it answers for a payload is what the
    // asynchronous object must hold for the same payload, so nothing here is asserted against
    // a value this suite made up.
    deploy(&aws, "async-realtime", &role, json!({})).await;

    for row in rows() {
        let case = row.case;
        if let Some(key) = row.key {
            given_object(&aws, BUCKET, key, row.payload).await;
        }
        let location = row.key.and_then(row.location);
        let submitted = submit(&aws, "async-served", &location, row.payload, &[]).await;
        assert_eq!(
            submitted.status, 202,
            "case {case:?}: a well-formed submission must be accepted, got {} with {}",
            submitted.status,
            String::from_utf8_lossy(&submitted.body)
        );
        let output = submitted.location("x-amzn-sagemaker-outputlocation");
        assert!(
            output.starts_with(OUTPUT_PATH),
            "case {case:?}: the output location must be under the configured output path, got \
             {output:?}"
        );

        // The promise: an object really appears at the key the answer reported.
        let answered = object_at(&aws, case, &output).await;
        let expected = real_time_answer(&aws, "async-realtime", row.payload).await;
        assert_eq!(
            answered,
            expected,
            "case {case:?}: the object must hold what the model answers for those exact bytes \
             ({}), got {}",
            String::from_utf8_lossy(&expected),
            String::from_utf8_lossy(&answered)
        );
    }
}

/// THE RULE's placement half: `S3OutputPathExtension` and `Filename` name BOTH sides of one
/// submission's placement, so the response object is at
/// `<S3OutputPath>/<extension>/<filename>` and the failure object the same submission would
/// have produced is at `<S3FailurePath>/<extension>/<filename>.error`.
#[tokio::test]
async fn the_path_extension_and_filename_place_both_of_the_reported_objects() {
    let aws = Aws::in_region(REGION);
    given_deployment(&aws).await;
    given_object(&aws, BUCKET, "in/placed.csv", PAYLOAD).await;

    // The rows differ along which of the two members the request sent.
    let cases: [(&str, Option<&str>, Option<&str>); 4] = [
        ("neither member", None, None),
        ("an extension alone", Some("jobs/7"), None),
        ("a filename alone", None, Some("kept.json")),
        ("both members", Some("jobs/7"), Some("kept.json")),
    ];
    for (case, extension, filename) in cases {
        let mut headers: Vec<(&str, &str)> = Vec::new();
        if let Some(extension) = extension {
            headers.push(("x-amzn-sagemaker-s3outputpathextension", extension));
        }
        if let Some(filename) = filename {
            headers.push(("x-amzn-sagemaker-filename", filename));
        }
        let location = Some(format!("s3://{BUCKET}/in/placed.csv"));
        let submitted = submit(&aws, "async-served", &location, PAYLOAD, &headers).await;
        assert_eq!(
            submitted.status, 202,
            "case {case:?}: expected HTTP 202, got {} with {}",
            submitted.status,
            String::from_utf8_lossy(&submitted.body)
        );
        let output = submitted.location("x-amzn-sagemaker-outputlocation");
        let failure = submitted.location("x-amzn-sagemaker-failurelocation");
        let inference_id = submitted.inference_id();

        // Both reported locations are the configured path, the request's extension, and the
        // object's name — the response object's name as the request gave it, the failure
        // object's with the failure extension after it.
        let under = |path: &str| match extension {
            Some(extension) => format!("{path}/{extension}"),
            None => path.to_string(),
        };
        let expected_output = match filename {
            Some(filename) => format!("{}/{filename}", under(OUTPUT_PATH)),
            None => format!("{}/{inference_id}.out", under(OUTPUT_PATH)),
        };
        let expected_failure = match filename {
            Some(filename) => format!("{}/{filename}.error", under(FAILURE_PATH)),
            None => format!("{}/{inference_id}-error.out", under(FAILURE_PATH)),
        };
        assert_eq!(
            output, expected_output,
            "case {case:?}: expected the response object at {expected_output}, got {output}"
        );
        assert_eq!(
            failure, expected_failure,
            "case {case:?}: expected the failure object at {expected_failure}, got {failure}"
        );

        // And the object really lands at the key that was reported, wherever the members
        // placed it.
        let answered = object_at(&aws, case, &output).await;
        assert!(
            !answered.is_empty(),
            "case {case:?}: the object at {output} must hold the model's answer"
        );
    }
}

/// THE RULE's failure half: a submission the model did not answer lands at the returned
/// `FailureLocation` and writes NO object at the output location, so a client waiting on one
/// location learns the outcome at the other.
#[tokio::test]
async fn a_submission_nothing_answered_lands_at_the_failure_location_alone() {
    let aws = Aws::in_region(REGION);
    let role = given_deployment(&aws).await;
    // A sibling deployment whose model names NO artifact: there is nothing to compute from, so
    // the submission fails rather than completing.
    deploy_model(&aws, "async-unserved-model", &role, None).await;
    deploy_from_model(
        &aws,
        "async-unserved",
        "async-unserved-model",
        async_inference_config(OUTPUT_PATH, Some(FAILURE_PATH)),
    )
    .await;
    given_object(&aws, BUCKET, "in/unserved.csv", PAYLOAD).await;

    // The rows differ along the input source, because the failure is the MODEL's and not the
    // source's.
    let cases: [(&str, Option<String>, &[u8]); 2] = [
        (
            "a referenced payload",
            Some(format!("s3://{BUCKET}/in/unserved.csv")),
            b"",
        ),
        ("an inline payload", None, PAYLOAD),
    ];
    for (case, location, body) in cases {
        let submitted = submit(&aws, "async-unserved", &location, body, &[]).await;
        assert_eq!(
            submitted.status, 202,
            "case {case:?}: the submission is still ACCEPTED, got {} with {}",
            submitted.status,
            String::from_utf8_lossy(&submitted.body)
        );
        let output = submitted.location("x-amzn-sagemaker-outputlocation");
        let failure = submitted.location("x-amzn-sagemaker-failurelocation");

        let reported = object_at(&aws, case, &failure).await;
        let document: Value = serde_json::from_slice(&reported).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the failure object holds a JSON document: {error} ({})",
                String::from_utf8_lossy(&reported)
            )
        });
        assert_eq!(
            document["ErrorCode"].as_str(),
            Some("ModelError"),
            "case {case:?}: the failure object names the error the same invocation would be \
             refused with, got {document}"
        );
        let message = document["ErrorMessage"].as_str().unwrap_or_default();
        assert!(
            message.contains("async-unserved-model"),
            "case {case:?}: the failure object states what stopped the inference, got \
             {document}"
        );

        // And nothing is at the output location: the submission produced no response object.
        let (status, _) = get_object(&aws, &output).await;
        assert_eq!(
            status, 404,
            "case {case:?}: no response object may be written for a failed submission, got \
             HTTP {status} at {output}"
        );
    }
}

/// One real-time route of this data plane: the operation's name and the path an SDK
/// addresses it at.
type RealTimeRoute = (&'static str, fn(&str) -> String);

/// THE RULE's boundary: an endpoint whose configuration carries an `AsyncInferenceConfig`
/// hosts the ASYNCHRONOUS invocation type, so a real-time invocation of it is refused with the
/// modelled `ValidationError` (HTTP 400) and writes nothing under either configured path.
#[tokio::test]
async fn a_real_time_invocation_of_an_async_endpoint_is_refused() {
    let aws = Aws::in_region(REGION);
    given_deployment(&aws).await;

    // The rows differ along the real-time route: both of them invoke an endpoint in real time,
    // so both are refused the same way.
    let routes: [RealTimeRoute; 2] = [
        ("InvokeEndpoint", crate::harness::invocations),
        (
            "InvokeEndpointWithResponseStream",
            crate::harness::response_stream,
        ),
    ];
    for (operation, path) in routes {
        let (status, body) = aws
            .invoke_payload(
                ACCOUNT_KEY,
                REGION,
                &path("async-served"),
                &[("content-type", CSV)],
                PAYLOAD,
            )
            .await;
        assert_eq!(
            status,
            400,
            "case {operation:?}: a real-time invocation of an asynchronous endpoint must be \
             refused, got HTTP {status} with {}",
            String::from_utf8_lossy(&body)
        );
        let answered: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let message = answered
            .get("Message")
            .or_else(|| answered.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            message, "Endpoint async-served does not support this inference type.",
            "case {operation:?}: expected the modelled sentence, got {answered}"
        );
    }
}

/// One answer from the asynchronous route.
struct Submitted {
    status: u16,
    headers: http::HeaderMap,
    body: Vec<u8>,
}

impl Submitted {
    /// One reported location header.
    fn location(&self, header: &str) -> String {
        self.headers
            .get(header)
            .map(|value| value.to_str().unwrap_or_default().to_string())
            .unwrap_or_default()
    }

    /// The inference id the answer reported.
    fn inference_id(&self) -> String {
        let parsed: Value = serde_json::from_slice(&self.body).unwrap_or(Value::Null);
        parsed["InferenceId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// Submit one asynchronous invocation of `endpoint`: `location` as its `InputLocation` where
/// the row referenced its payload, and `body` inline where it did not.
async fn submit(
    aws: &Aws,
    endpoint: &str,
    location: &Option<String>,
    body: &[u8],
    extra: &[(&str, &str)],
) -> Submitted {
    let mut headers: Vec<(&str, &str)> = vec![("x-amzn-sagemaker-content-type", CSV)];
    let inline: &[u8] = match location {
        Some(location) => {
            headers.push(("x-amzn-sagemaker-inputlocation", location.as_str()));
            b""
        }
        None => body,
    };
    headers.extend_from_slice(extra);
    let (status, headers, body) = aws
        .invoke_parts(
            ACCOUNT_KEY,
            REGION,
            &crate::harness::async_invocations(endpoint),
            &headers,
            inline,
        )
        .await;
    Submitted {
        status,
        headers,
        body,
    }
}

/// The bytes the object at the `s3://` URI `location` holds, polled until the object is there.
///
/// The object falls due a fixed span after the call that was answered with that location, so
/// what this waits for is the CONDITION — the read, made again in a loop — rather than a span
/// of the wall clock.
async fn object_at(aws: &Aws, case: &str, location: &str) -> Vec<u8> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, body) = get_object(aws, location).await;
        if status == 200 {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the object promised at {location} never appeared; the last read \
             answered HTTP {status} with {}",
            String::from_utf8_lossy(&body)
        );
        tokio::time::sleep(POLL).await;
    }
}

/// One `GetObject` of the `s3://` URI `location`, through Amazon S3's own front door.
async fn get_object(aws: &Aws, location: &str) -> (u16, Vec<u8>) {
    let tail = location.strip_prefix("s3://").unwrap_or(location);
    aws.s3("GET", &format!("/{tail}"), &[]).await
}

/// What the REAL-TIME endpoint `endpoint` answers for `payload`, which is what the model
/// deployed behind it computes for those bytes.
async fn real_time_answer(aws: &Aws, endpoint: &str, payload: &[u8]) -> Vec<u8> {
    let (status, body) = aws
        .invoke_payload(
            ACCOUNT_KEY,
            REGION,
            &crate::harness::invocations(endpoint),
            &[("content-type", CSV)],
            payload,
        )
        .await;
    assert_eq!(
        status,
        200,
        "setup: the real-time endpoint must answer the same payload, got HTTP {status} with {}",
        String::from_utf8_lossy(&body)
    );
    body
}

/// The bucket, the artifact, the execution role and the asynchronous endpoint every test of
/// this suite starts from — and the role's ARN, for a test that deploys more.
async fn given_deployment(aws: &Aws) -> String {
    given_bucket(aws, BUCKET).await;
    given_object(aws, BUCKET, ARTIFACT_KEY, &artifact()).await;
    let role = given_execution_role(
        aws,
        "async-inference-execution",
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": ["s3:GetObject", "s3:PutObject"],
                "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            }],
        }),
    )
    .await;
    deploy(
        aws,
        "async-served",
        &role,
        async_inference_config(OUTPUT_PATH, Some(FAILURE_PATH)),
    )
    .await;
    role
}

/// Deploy `endpoint` from a model of its own carrying the artifact, with `extra` merged into
/// the endpoint configuration.
async fn deploy(aws: &Aws, endpoint: &str, role_arn: &str, extra: Value) {
    let model = format!("{endpoint}-model");
    deploy_model(
        aws,
        &model,
        role_arn,
        Some(format!("s3://{BUCKET}/{ARTIFACT_KEY}")),
    )
    .await;
    deploy_from_model(aws, endpoint, &model, extra).await;
}

/// Hold one model, with `model_data_url` where it carries an artifact at all.
async fn deploy_model(aws: &Aws, model: &str, role_arn: &str, model_data_url: Option<String>) {
    let mut container = json!({
        "Image": format!("{}.dkr.ecr.{REGION}.amazonaws.com/xgboost:1", engine::EMULATOR_ACCOUNT_ID),
    });
    if let Some(uri) = model_data_url {
        container["ModelDataUrl"] = json!(uri);
    }
    aws.control(
        "CreateModel",
        &json!({
            "ModelName": model,
            "ExecutionRoleArn": role_arn,
            "PrimaryContainer": container,
        }),
    )
    .await;
}

/// Deploy `endpoint` from the model `model`, with `extra` merged into the endpoint
/// configuration, and poll until it reports `InService`.
async fn deploy_from_model(aws: &Aws, endpoint: &str, model: &str, extra: Value) {
    let config = format!("{endpoint}-config");
    let mut config_body = json!({
        "EndpointConfigName": config,
        "ProductionVariants": [{
            "VariantName": VARIANT,
            "ModelName": model,
            "InitialInstanceCount": 1,
            "InstanceType": "ml.m5.large",
        }],
    });
    for (member, value) in extra.as_object().cloned().unwrap_or_default() {
        config_body[member] = value;
    }
    aws.control("CreateEndpointConfig", &config_body).await;
    aws.control(
        "CreateEndpoint",
        &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
    )
    .await;
    let deadline = Instant::now() + BUDGET;
    loop {
        let described = aws
            .control("DescribeEndpoint", &json!({ "EndpointName": endpoint }))
            .await;
        if described["EndpointStatus"].as_str() == Some("InService") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup {endpoint}: the endpoint never reached InService; last read {described}"
        );
        tokio::time::sleep(POLL).await;
    }
}
