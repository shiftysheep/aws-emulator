// SPDX-License-Identifier: CC0-1.0

//! WHERE a document insights job writes the CUSTOM extraction of a segment, and the path its
//! own metadata names that extraction by.
//!
//! THE RULE UNDER TEST: a job's custom result is addressed per SEGMENT and then per
//! BLUEPRINT — under the folder the job's identifier names, the key is the segment's own
//! index, the literal element `custom`, the index of the blueprint that extracted the
//! segment, and `result.json` — and the key the job's metadata names a segment's extraction
//! by (`output_metadata[].segment_metadata[].custom_path`) is the key the object was really
//! written at, so a caller that follows the metadata and a caller that constructs the key
//! itself reach the same object.
//!
//! The rows differ along what the rule generalises over: how many blueprints the job runs
//! under (so which blueprint index the match can land on), where under the bucket the
//! results were asked for (a nested prefix, a single-level prefix, the bucket root), and
//! which object the document was read from. Nothing here predicts WHICH blueprint the
//! document matched: the index in the key is checked against the blueprint the written
//! object itself names, so the assertion holds whichever one the reading picked.

use std::time::{Duration, Instant};

use image::ImageFormat;
use serde_json::{json, Map, Value};
use service_com_amazonaws_textract_textract::state::{insights, intelligence};
use smithy_server_runtime::MultiServiceRouter;

use crate::raster_documents::{encode, render, Paper};
use crate::s3_sourced_documents::{call, emulator, given_bucket, given_object, BUCKET};

/// The Region both services are addressed in, as `crate::s3_sourced_documents` addresses
/// them.
const REGION: &str = "us-east-1";

/// A SigV4 credential scope naming Amazon S3, which is what routes a raw request to the
/// object store. No authenticator is registered, so the signature is never checked.
const S3_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// How long a poll loop waits for a job's completion to be reported before calling it a
/// defect. Generous on purpose: nothing here asserts on how long anything took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often the loop looks again. The loop waits for the CONDITION, not for a time.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The lines every staged page is drawn from: labelled fields, so a blueprint has something
/// to extract.
const PAGE_LINES: &[&str] = &["INVOICE NUMBER: 7781", "TOTAL AMOUNT: 1250.00"];

/// The paper the staged page is drawn on: large enough for the recogniser to read the
/// characters back.
fn paper() -> Paper {
    Paper {
        scale: 4,
        ..Paper::plain()
    }
}

fn string_member(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One raw path-style `GetObject` against the emulator's Amazon S3 front door: the status
/// and the object's own bytes.
async fn s3_get(router: &MultiServiceRouter, key: &str) -> (u16, Vec<u8>) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{key}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", S3_AUTHORIZATION)
        .body(bytes::Bytes::new())
        .expect("the request builds");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), response.body().to_vec())
}

/// A blueprint schema naming `fields`, in the form `CreateBlueprint` accepts.
fn schema(fields: &[&str]) -> String {
    let properties: Map<String, Value> = fields
        .iter()
        .map(|field| ((*field).to_string(), json!({ "type": "string" })))
        .collect();
    json!({ "class": "document", "properties": Value::Object(properties) }).to_string()
}

/// `CreateBlueprint`, and the `BlueprintArn` it minted.
async fn create_blueprint(router: &MultiServiceRouter, name: &str, fields: &[&str]) -> String {
    let (status, body) = call(
        router,
        "CreateBlueprint",
        &json!({ "BlueprintName": name, "Schema": schema(fields) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateBlueprint must succeed, got {status} with {body}"
    );
    string_member(&body, "BlueprintArn")
}

/// `StartDocumentInsights`, and the `JobArn` it minted.
async fn start_job(router: &MultiServiceRouter, case: &str, request: &Value) -> String {
    let (status, body) = call(router, "StartDocumentInsights", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartDocumentInsights must succeed, got {status} with {body}"
    );
    string_member(&body, "JobArn")
}

/// The identifier a `JobArn` carries, which is what names the objects the job wrote.
fn job_id_of(job_arn: &str) -> String {
    job_arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// Look again at `job_arn` until its completion is reported, and hand back that answer.
async fn settled(router: &MultiServiceRouter, case: &str, job_arn: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            call(router, "GetDocumentInsights", &json!({ "JobArn": job_arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDocumentInsights must succeed, got {status} with {body}"
        );
        if body.get("Status").and_then(Value::as_str) != Some(intelligence::JOB_STATUS_IN_PROGRESS)
        {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reported its completion, last answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row: where the document was read from, where the results were asked for, and the
/// blueprints the job runs under — each named by the fields its schema asks for, in the
/// order the request lists them.
struct Case {
    name: &'static str,
    input_key: &'static str,
    /// The path under the bucket the `OutputConfiguration` names, empty for the bucket root.
    output_prefix: &'static str,
    blueprint_fields: &'static [&'static [&'static str]],
}

impl Case {
    /// The folder the job's own outputs live under, with no trailing separator.
    fn job_folder(&self, job_id: &str) -> String {
        if self.output_prefix.is_empty() {
            job_id.to_string()
        } else {
            format!("{}/{job_id}", self.output_prefix)
        }
    }

    /// The `OutputConfiguration$S3Uri` this row asks for.
    fn output_uri(&self) -> String {
        if self.output_prefix.is_empty() {
            format!("s3://{BUCKET}")
        } else {
            format!("s3://{BUCKET}/{}", self.output_prefix)
        }
    }
}

/// RULE: the custom extraction of a segment is written at
/// `<output-prefix>/<jobId>/<segment>/custom/<blueprint>/result.json`, and that is the key
/// the job's metadata names it by.
#[tokio::test]
async fn a_segments_custom_result_is_keyed_by_its_segment_then_its_blueprint() {
    let cases = [
        Case {
            name: "one blueprint, results under a nested prefix",
            input_key: "custom-key/nested/invoice.png",
            output_prefix: "out/nested",
            blueprint_fields: &[&["INVOICE NUMBER", "TOTAL AMOUNT"]],
        },
        Case {
            name: "two blueprints, results at the bucket root",
            input_key: "custom-key/rooted/invoice.png",
            output_prefix: "",
            blueprint_fields: &[
                &["CARRIER NAME", "SHIPPED WEIGHT"],
                &["INVOICE NUMBER", "TOTAL AMOUNT"],
            ],
        },
        Case {
            name: "three blueprints, results under a prefix",
            input_key: "custom-key/plain/invoice.png",
            output_prefix: "out",
            blueprint_fields: &[
                &["CARRIER NAME"],
                &["TOTAL AMOUNT"],
                &["INVOICE NUMBER", "TOTAL AMOUNT"],
            ],
        },
    ];

    let router = emulator();
    given_bucket(&router).await;
    let page = encode(&render(PAGE_LINES, paper()), ImageFormat::Png);
    for case in &cases {
        given_object(&router, case.input_key, &page).await;
    }

    for (row, case) in cases.iter().enumerate() {
        // The blueprints this row runs under, in request order: the position of one in this
        // list is the index the key addresses its extraction by.
        let mut blueprint_arns: Vec<String> = Vec::new();
        for (index, fields) in case.blueprint_fields.iter().enumerate() {
            blueprint_arns
                .push(create_blueprint(&router, &format!("custom-key-{row}-{index}"), fields).await);
        }
        let job_arn = start_job(
            &router,
            case.name,
            &json!({
                "InputConfiguration": { "S3Uri": format!("s3://{BUCKET}/{}", case.input_key) },
                "OutputConfiguration": { "S3Uri": case.output_uri() },
                "Blueprints": blueprint_arns
                    .iter()
                    .map(|arn| json!({ "BlueprintArn": arn }))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;
        let job_id = job_id_of(&job_arn);
        let answer = settled(&router, case.name, &job_arn).await;
        assert_eq!(
            answer.get("Status").and_then(Value::as_str),
            Some(intelligence::JOB_STATUS_SUCCEEDED),
            "case {:?}: the job must run to completion, got {answer}",
            case.name
        );

        let folder = case.job_folder(&job_id);
        let (status, body) = s3_get(&router, &format!("{folder}/{}", insights::JOB_METADATA_OBJECT))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: the job's metadata object must be fetchable, got HTTP {status}",
            case.name
        );
        let metadata = serde_json::from_slice::<Value>(&body).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the metadata must be the JSON document it is: {error}",
                case.name
            )
        });
        let segment = metadata
            .get("output_metadata")
            .and_then(Value::as_array)
            .and_then(|assets| assets.first())
            .and_then(|asset| asset.get("segment_metadata"))
            .and_then(Value::as_array)
            .and_then(|segments| segments.first())
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            string_member(&segment, "custom_status"),
            insights::CUSTOM_STATUS_MATCH,
            "case {:?}: a job run under blueprints reports a match, got {metadata}",
            case.name
        );
        let custom_path = string_member(&segment, "custom_path");
        let key = custom_path
            .strip_prefix(&format!("s3://{BUCKET}/"))
            .unwrap_or_default()
            .to_string();
        let tail = key
            .strip_prefix(&format!("{folder}/"))
            .unwrap_or_default()
            .to_string();
        assert!(
            !tail.is_empty(),
            "case {:?}: expected the custom result under {folder:?}, got {custom_path:?}",
            case.name
        );

        // The key below the job's folder is the segment's index, the literal element, the
        // blueprint's index, and the result object: four elements, in that order.
        let elements: Vec<&str> = tail.split('/').collect();
        assert_eq!(
            elements.len(),
            4,
            "case {:?}: expected <segment>/{}/<blueprint>/result.json, got {tail:?}",
            case.name,
            insights::CUSTOM_OUTPUT_ELEMENT
        );
        assert_eq!(
            elements[0],
            insights::ONLY_SEGMENT_INDEX.to_string(),
            "case {:?}: the first element is the segment's own index, got {tail:?}",
            case.name
        );
        assert_eq!(
            elements[1],
            insights::CUSTOM_OUTPUT_ELEMENT,
            "case {:?}: the element after the segment is the custom one, got {tail:?}",
            case.name
        );
        assert_eq!(
            elements[3], "result.json",
            "case {:?}: the custom result is a result document, got {tail:?}",
            case.name
        );
        let blueprint_index: usize = elements[2].parse().unwrap_or_else(|error| {
            panic!(
                "case {:?}: the element after {:?} must be a blueprint index, got {tail:?}: \
                 {error}",
                case.name,
                insights::CUSTOM_OUTPUT_ELEMENT
            )
        });
        assert!(
            blueprint_index < blueprint_arns.len(),
            "case {:?}: the blueprint index must address one of the job's {} blueprints, got \
             {tail:?}",
            case.name,
            blueprint_arns.len()
        );

        // The path the metadata names holds the object, and the index it names is the
        // position of the blueprint that object itself reports as the match.
        let (status, body) = s3_get(&router, &key).await;
        assert_eq!(
            status, 200,
            "case {:?}: the custom result must be stored at {key:?}, got HTTP {status}",
            case.name
        );
        let custom = serde_json::from_slice::<Value>(&body).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the custom result must be the JSON document it is: {error}",
                case.name
            )
        });
        let matched = custom
            .get("matched_blueprint")
            .map(|blueprint| string_member(blueprint, "arn"))
            .unwrap_or_default();
        assert_eq!(
            matched,
            blueprint_arns[blueprint_index],
            "case {:?}: the index {blueprint_index} must address the blueprint the result \
             names, got {custom}",
            case.name
        );

        // The result is written at that key ALONE: a key that drops the segment dimension
        // holds nothing, so no caller can reach a segment's result by a key that names no
        // segment.
        let collapsed = format!(
            "{folder}/{}/{blueprint_index}/result.json",
            insights::CUSTOM_OUTPUT_ELEMENT
        );
        let (status, _) = s3_get(&router, &collapsed).await;
        assert_eq!(
            status, 404,
            "case {:?}: nothing must stand at {collapsed:?}, which names no segment, got HTTP \
             {status}",
            case.name
        );
    }
}
