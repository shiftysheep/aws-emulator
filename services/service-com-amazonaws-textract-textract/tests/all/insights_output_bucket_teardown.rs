// SPDX-License-Identifier: CC0-1.0

//! What a document insights job LEAVES in the caller's own bucket, and whether that bucket
//! can then be torn down.
//!
//! THE RULE UNDER TEST: everything a job writes into the location its `OutputConfiguration`
//! named stands inside the folder that job's own identifier names, and what stands there is
//! what the job's configuration asked for — the standard extraction a project's
//! `ExtractionConfiguration` defines, the per-segment custom extraction its blueprints
//! define, the additional file where one was asked for, the metadata that indexes them, and
//! the object that established the location could be written at all. Nothing is left at the
//! caller's own prefix, where it would outlive every job the location ever served. Amazon
//! S3's teardown rule then follows from what is really held: "All objects (including all
//! object versions and delete markers) in the bucket must be deleted before the bucket itself
//! can be deleted" (`DeleteBucket`), so a client that deletes the objects it staged and the
//! objects the job wrote is answered 204 No Content with an empty body and the bucket stops
//! existing, while any object is still held the same delete is refused 409 `BucketNotEmpty`.
//!
//! Two services have to agree for that to hold: textract writes the results, Amazon S3
//! holds, lists and deletes them. The Amazon S3 crate is a dependency of this one — a job's
//! results ARE objects of that store — so both mount on one engine inside this crate's own
//! test target (`crate::s3_sourced_documents::emulator`).
//!
//! The rows differ along what the rule generalises over: WHERE under the bucket the results
//! were asked for (a nested prefix, a single-component prefix, the bucket root), WHICH
//! outputs the configuration defines (a blueprint's custom extraction alone, a project's
//! standard extraction alone, both with the additional plain-text file a project can ask
//! for), and whether the configuration comes from a project or from blueprints alone.

use std::time::{Duration, Instant};

use image::ImageFormat;
use serde_json::{json, Value};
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

/// The code Amazon S3 refuses the delete of a bucket that still holds something with.
/// Written out rather than read off the service's own constant: it is fixed by the Amazon S3
/// API, so a literal here is what catches a wrong wire code.
const BUCKET_NOT_EMPTY: &str = "BucketNotEmpty";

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

/// One raw path-style request to the emulator's Amazon S3 front door, with the status and
/// the answer's own bytes: this is how a client lists, fetches and deletes what a bucket
/// holds.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", S3_AUTHORIZATION)
        .body(bytes::Bytes::new())
        .expect("the request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body().as_ref()).to_string(),
    )
}

/// Every key `ListObjectsV2` reports for the bucket, which is what a client reads to learn
/// what it still has to delete.
async fn listed_keys(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, document) = s3(router, "GET", &format!("/{BUCKET}?list-type=2")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the listing must answer 200, got {status} with {document:?}"
    );
    document
        .split("<Key>")
        .skip(1)
        .filter_map(|rest| rest.split("</Key>").next())
        .map(str::to_string)
        .collect()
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
        let (status, body) = call(router, "GetDocumentInsights", &json!({ "JobArn": job_arn })).await;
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

/// `CreateProject`, and the `ProjectArn` it minted.
async fn create_project(router: &MultiServiceRouter, case: &str, request: &Value) -> String {
    let (status, body) = call(router, "CreateProject", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateProject must succeed, got {status} with {body}"
    );
    string_member(&body, "ProjectArn")
}

/// One row: where the document was read from, where the results were asked for, and which
/// results the job produces.
struct Case {
    name: &'static str,
    /// The key the page is staged under — the one object the CLIENT put in the bucket.
    input_key: &'static str,
    /// The path under the bucket the `OutputConfiguration` names, empty for the bucket root.
    output_prefix: &'static str,
    /// Whether the job runs under a blueprint, so whether a custom extraction is produced.
    under_a_blueprint: bool,
    /// Whether the job runs under a project, and whether that project asks for the
    /// additional plain-text file beside the primary output.
    under_a_project: bool,
    additional_file: bool,
}

/// The key one of the job's output objects takes under this row's output location.
fn output_key(case: &Case, job_id: &str, object: &str) -> String {
    if case.output_prefix.is_empty() {
        format!("{job_id}/{object}")
    } else {
        format!("{}/{job_id}/{object}", case.output_prefix)
    }
}

/// Every object this row's job writes under the caller's location: the object that
/// established the location can be written, the standard extraction where the project
/// defines one, the additional plain-text file where it asked for one, the custom extraction
/// where a blueprint was in play, and the metadata that indexes them.
fn written_objects(case: &Case, job_id: &str) -> Vec<String> {
    let mut keys = vec![output_key(
        case,
        job_id,
        &insights::segment_output_object(
            insights::ONLY_SEGMENT_INDEX,
            insights::ACCESS_CHECK_OBJECT,
        ),
    )];
    if case.under_a_project {
        keys.push(output_key(case, job_id, insights::STANDARD_OUTPUT_OBJECT));
    }
    if case.additional_file {
        keys.push(output_key(case, job_id, insights::STANDARD_TEXT_OBJECT));
    }
    if case.under_a_blueprint {
        keys.push(output_key(
            case,
            job_id,
            &insights::custom_output_object(insights::ONLY_SEGMENT_INDEX, 0),
        ));
    }
    keys.push(output_key(case, job_id, insights::JOB_METADATA_OBJECT));
    keys
}

/// RULE: the objects an output location holds after a job are the ones the job wrote inside
/// its own folder and nothing else, so deleting the staged input and those objects empties
/// the bucket and the delete of the bucket is answered 204 — while anything is still held it
/// is refused 409.
#[tokio::test]
async fn a_job_leaves_only_its_results_so_the_bucket_can_be_torn_down() {
    let cases = [
        Case {
            name: "blueprints alone, results under a nested prefix",
            input_key: "documents/invoice.png",
            output_prefix: "out/nested",
            under_a_blueprint: true,
            under_a_project: false,
            additional_file: false,
        },
        Case {
            name: "a project with no blueprint, results at the bucket root",
            input_key: "documents/plain.png",
            output_prefix: "",
            under_a_blueprint: false,
            under_a_project: true,
            additional_file: false,
        },
        Case {
            name: "a project that asks for an additional file, with a blueprint",
            input_key: "documents/extra/invoice.png",
            output_prefix: "out",
            under_a_blueprint: true,
            under_a_project: true,
            additional_file: true,
        },
    ];
    // The published blueprint the matching rows run under: one of the catalogue this service
    // publishes, so no row depends on a blueprint of its own making.
    let published = intelligence::PUBLIC_BLUEPRINTS
        .iter()
        .find(|entry| entry.blueprint_name == "public-invoice")
        .expect("the published catalogue names an invoice blueprint");

    for case in &cases {
        // One emulator per row: each row drives ONE bucket through its whole life, from the
        // client's create to the delete that ends it.
        let router = emulator();
        given_bucket(&router).await;
        let page = encode(&render(PAGE_LINES, paper()), ImageFormat::Png);
        given_object(&router, case.input_key, &page).await;

        let mut request = json!({
            "InputConfiguration": { "S3Uri": format!("s3://{BUCKET}/{}", case.input_key) },
            "OutputConfiguration": {
                "S3Uri": if case.output_prefix.is_empty() {
                    format!("s3://{BUCKET}")
                } else {
                    format!("s3://{BUCKET}/{}", case.output_prefix)
                },
            },
        });
        if case.under_a_blueprint {
            request["Blueprints"] = json!([{
                "BlueprintArn": intelligence::public_blueprint_arn(REGION, published.blueprint_name),
            }]);
        }
        if case.under_a_project {
            let additional = if case.additional_file {
                insights::STATE_ENABLED
            } else {
                insights::STATE_DISABLED
            };
            let project = create_project(
                &router,
                case.name,
                &json!({
                    "ProjectName": format!("teardown-{}", case.input_key.len()),
                    "ExtractionConfiguration": {
                        "BoundingBox": { "State": insights::STATE_DISABLED },
                        "Granularity": { "Types": [insights::GRANULARITY_LINE] },
                        "OutputFormat": {
                            "AdditionalFileFormat": { "State": additional },
                            "TextFormat": { "Types": [insights::TEXT_FORMAT_PLAIN_TEXT] },
                        },
                    },
                }),
            )
            .await;
            request["ProjectArn"] = json!(project);
        }

        let job_arn = start_job(&router, case.name, &request).await;
        let job_id = job_id_of(&job_arn);
        let answer = settled(&router, case.name, &job_arn).await;
        assert_eq!(
            answer.get("Status").and_then(Value::as_str),
            Some(intelligence::JOB_STATUS_SUCCEEDED),
            "case {:?}: the job must run to completion, got {answer}",
            case.name
        );

        // What the bucket really holds: the one object the client staged, and the objects the
        // job wrote inside its own folder. Nothing stands beside them.
        let mut expected = vec![case.input_key.to_string()];
        expected.extend(written_objects(case, &job_id));
        expected.sort();
        let mut held = listed_keys(&router, case.name).await;
        held.sort();
        assert_eq!(
            held, expected,
            "case {:?}: the bucket must hold the staged input and the objects the job wrote \
             and nothing else",
            case.name
        );

        // While any of it is held the teardown's last step is refused, with the code Amazon
        // S3 states that refusal in and the bucket left in place.
        let (status, body) = s3(&router, "DELETE", &format!("/{BUCKET}")).await;
        assert_eq!(
            status, 409,
            "case {:?}: deleting a bucket that still holds objects must be refused with 409, \
             got {status} with {body:?}",
            case.name
        );
        assert!(
            body.contains(BUCKET_NOT_EMPTY),
            "case {:?}: the refusal must carry {BUCKET_NOT_EMPTY}, got {body:?}",
            case.name
        );

        // The documented teardown: delete every object, then the bucket.
        for key in &held {
            let (status, body) = s3(&router, "DELETE", &format!("/{BUCKET}/{key}")).await;
            assert_eq!(
                status, 204,
                "case {:?}: deleting {key:?} must answer 204, got {status} with {body:?}",
                case.name
            );
        }
        let left = listed_keys(&router, case.name).await;
        assert!(
            left.is_empty(),
            "case {:?}: the emptied bucket must hold nothing, found {left:?}",
            case.name
        );
        let (status, body) = s3(&router, "DELETE", &format!("/{BUCKET}")).await;
        assert_eq!(
            status, 204,
            "case {:?}: deleting the emptied bucket must answer 204, got {status} with \
             {body:?}",
            case.name
        );
        assert!(
            body.is_empty(),
            "case {:?}: a 204 No Content carries no body, got {body:?}",
            case.name
        );

        // And the bucket is really gone: the name it held is free again.
        let (status, body) = s3(&router, "GET", &format!("/{BUCKET}?list-type=2")).await;
        assert_eq!(
            status, 404,
            "case {:?}: the deleted bucket must be gone, got {status} with {body:?}",
            case.name
        );
    }
}
