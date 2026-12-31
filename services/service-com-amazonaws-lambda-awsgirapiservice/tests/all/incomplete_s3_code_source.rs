// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a deployment package named by an INCOMPLETE Amazon S3 location.
//!
//! The rule under test: "enter the Amazon S3 bucket and key of the code .zip file location" — an
//! object in Amazon S3 is identified by the bucket AND the key, and the other members of the
//! location (the object version, how the package is stored) only qualify that object. So a request
//! that names any member of an S3 location while leaving either of those two out HAS named a
//! source, just not a whole one, and is told which two the location needs; only a request that
//! names no package member at all is told it named no source.
//!
//! Why it matters to a client: told it named no source when it named half an S3 location, a caller
//! re-sends the same incomplete pair.
//!
//! The rows differ along what the rule generalises over: WHICH of the location's members the
//! request names (the bucket alone, the key alone, the version alone, the storage mode alone, the
//! two that identify the object), whether it names the inline bytes beside them, and the OPERATION
//! that reads them (`CreateFunction`, whose `Code` member carries them, and `UpdateFunctionCode`,
//! which carries them on the request itself).

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// Where `CreateFunction` and the function writes are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The modelled 400 a package this service will not store is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The sentence an Amazon S3 location short of either identifying member is refused with.
const INCOMPLETE_S3: &str = "S3 Bucket and Key are required for uploading with S3 parameters.";

/// The sentence a request that names NO package member at all is refused with.
const NO_CODE_SOURCE: &str = "Please provide a source for function code.";

/// The sentence a request that names the inline bytes AND another package member is refused with.
const ZIP_FILE_WITH_OTHERS: &str =
    "Please do not provide other FunctionCode parameters when providing a ZipFile.";

/// The `message` of an answer, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(
            || String::from_utf8_lossy(&answer.body).to_string(),
            str::to_string,
        )
}

/// One row: the package members a request names, and the sentence it must be refused with — or
/// `None` for a location this service reads as a whole one.
struct Row {
    case: &'static str,
    members: Value,
    refusal: Option<&'static str>,
    /// The sentence the same members earn on an UPDATE, where that differs: the packaging is the
    /// stored function's there rather than one the request states, so a member that packaging has
    /// no use for is refused as such.
    update_refusal: Option<&'static str>,
}

/// The rows, as the members of one package location.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the bucket alone",
            members: json!({ "S3Bucket": "deployments" }),
            refusal: Some(INCOMPLETE_S3),
            update_refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the key alone",
            members: json!({ "S3Key": "function.zip" }),
            refusal: Some(INCOMPLETE_S3),
            update_refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the object version alone",
            members: json!({ "S3ObjectVersion": "3HL4kqtJlcpXroDTDmjVBH40Nrjfkd" }),
            refusal: Some(INCOMPLETE_S3),
            update_refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the storage mode alone",
            members: json!({ "S3ObjectStorageMode": "COPY" }),
            refusal: Some(INCOMPLETE_S3),
            update_refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the bucket and the object version, with no key",
            members: json!({
                "S3Bucket": "deployments",
                "S3ObjectVersion": "3HL4kqtJlcpXroDTDmjVBH40Nrjfkd",
            }),
            refusal: Some(INCOMPLETE_S3),
            update_refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "no package member at all",
            members: json!({}),
            refusal: Some(NO_CODE_SOURCE),
            update_refusal: Some(NO_CODE_SOURCE),
        },
        Row {
            case: "a container image reference, which is no source of this packaging",
            members: json!({
                "ImageUri": "000000000000.dkr.ecr.us-east-1.amazonaws.com/probe:latest",
            }),
            refusal: Some(NO_CODE_SOURCE),
            update_refusal: Some(
                "Please don't provide ImageUri when updating a function with packageType Zip.",
            ),
        },
        Row {
            case: "the inline bytes beside half a location",
            members: json!({
                "ZipFile": zip_file(&package_bytes(64)),
                "S3Bucket": "deployments",
            }),
            refusal: Some(ZIP_FILE_WITH_OTHERS),
            update_refusal: Some(ZIP_FILE_WITH_OTHERS),
        },
        Row {
            case: "the two members that identify the object",
            members: json!({ "S3Bucket": "deployments", "S3Key": "function.zip" }),
            refusal: None,
            update_refusal: None,
        },
    ]
}

/// RULE: `CreateFunction` tells a `Code` member short of either identifying member which two the
/// location needs, and tells a `Code` member that named nothing that it named no source.
#[tokio::test]
async fn a_create_distinguishes_half_a_location_from_no_source_at_all() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let name = format!("s3-source-create-{index}");
        let answer = create_function(
            &router,
            &json!({
                "FunctionName": name,
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Code": row.members,
            }),
        )
        .await;
        match row.refusal {
            Some(sentence) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (400, INVALID_PARAMETER.to_string()),
                    "case {case:?}: expected 400 {INVALID_PARAMETER}, got {} {} {}",
                    answer.status,
                    answer.error_code(),
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    message(&answer),
                    sentence,
                    "case {case:?}: expected {sentence:?}, got {:?}",
                    message(&answer)
                );
                let read = json_call(
                    &router,
                    "GET",
                    &format!("{FUNCTIONS_URI}/{name}"),
                    &Value::Null,
                )
                .await;
                assert_eq!(
                    read.status, 404,
                    "case {case:?}: a refused create must leave no function behind, got {}",
                    String::from_utf8_lossy(&read.body)
                );
            }
            None => assert_eq!(
                answer.status,
                201,
                "case {case:?}: a whole location is read as one, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            ),
        }
    }
}

/// RULE: `UpdateFunctionCode` reads the same members by the same rule, and a refused update
/// leaves the package the function already serves.
#[tokio::test]
async fn an_update_distinguishes_half_a_location_from_no_source_at_all() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "s3-source-update-target";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: the function must be created, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let deployed = created
        .json()
        .get("CodeSha256")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "setup: the created function must report a CodeSha256, got {}",
                String::from_utf8_lossy(&created.body)
            )
        });

    for row in rows().iter().filter(|row| row.update_refusal.is_some()) {
        let case = row.case;
        make_activation_due(&engine);
        let answer = json_call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/code"),
            &row.members,
        )
        .await;
        let sentence = row.update_refusal.unwrap_or_default();
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, INVALID_PARAMETER.to_string()),
            "case {case:?}: expected 400 {INVALID_PARAMETER}, got {} {} {}",
            answer.status,
            answer.error_code(),
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            message(&answer),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            message(&answer)
        );
        let read = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.json().get("CodeSha256").and_then(Value::as_str),
            Some(deployed.as_str()),
            "case {case:?}: a refused update must leave the package the function serves, got {}",
            String::from_utf8_lossy(&read.body)
        );
    }
}
