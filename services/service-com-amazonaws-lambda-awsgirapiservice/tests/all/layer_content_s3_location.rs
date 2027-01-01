// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a LAYER ARCHIVE named by a part-stated Amazon S3 location.
//!
//! The rule under test: a layer version's `Content` and a function's `Code` describe an archive
//! held in Amazon S3 over the same members (`smithy_query(query="shape",
//! shape="LayerVersionContentInput,FunctionCode")`: `S3Bucket`, `S3Key`, `S3ObjectVersion`,
//! `S3ObjectStorageMode`, `ZipFile`), and an object there is identified by the bucket AND the key
//! while the rest only qualify it. So every write that names such an archive answers one sentence
//! for a location that states some member without those two — the caller HAS named a source, just
//! not a whole one, and is told which two it needs — and another for a request that named no
//! member of either form, whichever archive it was naming.
//!
//! Why it matters to a client: told it named no source when it named half a location, a caller
//! re-sends the same incomplete pair; told something no other write of the same archive says, a
//! client matching the sentence does not recognise the refusal at all.
//!
//! The rows differ along what the rule generalises over: WHICH member of the location the request
//! states (the bucket alone, the key alone, the object version alone, the storage mode alone, a
//! pair short of the key, the two that identify the object), whether the inline bytes are named
//! beside them, and the WRITE that reads them (`PublishLayerVersion`, whose `Content` carries
//! them, and `CreateFunction`, whose `Code` does).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, zip_file, Answer, ROLE,
};

/// Where `PublishLayerVersion` and the layer-version reads are bound.
fn layer_versions_uri(name: &str) -> String {
    format!("/2018-10-31/layers/{name}/versions")
}

/// The modelled 400 an archive this service will not store is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The sentence an Amazon S3 location short of either identifying member is refused with.
const INCOMPLETE_S3: &str = "S3 Bucket and Key are required for uploading with S3 parameters.";

/// The sentence a request that named no archive member at all is refused with.
const NO_SOURCE: &str = "Please provide a source for function code.";

/// The sentence a request that names the inline bytes AND a location member is refused with.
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

/// One row: the location members a write states, and the sentence it must be refused with — or
/// `None` for a location this service reads as a whole one.
struct Row {
    case: &'static str,
    members: Value,
    refusal: Option<&'static str>,
}

/// The rows, as the members of one archive location in Amazon S3.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the bucket alone",
            members: json!({ "S3Bucket": "layer-archives" }),
            refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the key alone",
            members: json!({ "S3Key": "helpers.zip" }),
            refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the object version alone",
            members: json!({ "S3ObjectVersion": "3HL4kqtJlcpXroDTDmjVBH40Nrjfkd" }),
            refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the storage mode alone",
            members: json!({ "S3ObjectStorageMode": "REFERENCE" }),
            refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the bucket and the object version, with no key",
            members: json!({
                "S3Bucket": "layer-archives",
                "S3ObjectVersion": "3HL4kqtJlcpXroDTDmjVBH40Nrjfkd",
            }),
            refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "the key and the storage mode, with no bucket",
            members: json!({ "S3Key": "helpers.zip", "S3ObjectStorageMode": "COPY" }),
            refusal: Some(INCOMPLETE_S3),
        },
        Row {
            case: "no member of either form",
            members: json!({}),
            refusal: Some(NO_SOURCE),
        },
        Row {
            case: "the inline bytes beside half a location",
            members: json!({ "ZipFile": zip_file(&package_bytes(64)), "S3Bucket": "layer-archives" }),
            refusal: Some(ZIP_FILE_WITH_OTHERS),
        },
        Row {
            case: "the two members that identify the object",
            members: json!({ "S3Bucket": "layer-archives", "S3Key": "helpers.zip" }),
            refusal: None,
        },
        Row {
            case: "the two identifying members with the rest of the location",
            members: json!({
                "S3Bucket": "layer-archives",
                "S3Key": "helpers.zip",
                "S3ObjectVersion": "3HL4kqtJlcpXroDTDmjVBH40Nrjfkd",
                "S3ObjectStorageMode": "REFERENCE",
            }),
            refusal: None,
        },
        Row {
            case: "the inline bytes alone",
            members: json!({ "ZipFile": zip_file(&package_bytes(96)) }),
            refusal: None,
        },
    ]
}

/// Whether the store holds the first version of `layer`, read back through the real
/// `GetLayerVersion`.
async fn holds_first_version(router: &MultiServiceRouter, layer: &str) -> bool {
    let read = json_call(
        router,
        "GET",
        &format!("{}/1", layer_versions_uri(layer)),
        &Value::Null,
    )
    .await;
    read.status == 200
}

/// RULE: `PublishLayerVersion` tells a `Content` short of either identifying member which two the
/// location needs, tells a `Content` that named nothing that it named no source, and mints no
/// version for either.
#[tokio::test]
async fn a_layer_publish_distinguishes_half_a_location_from_no_source_at_all() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        // A layer name of its own per row, so what the store holds afterwards says whether THIS
        // publish minted a version.
        let layer = format!("archive-location-{index}");
        let answer = json_call(
            &router,
            "POST",
            &layer_versions_uri(&layer),
            &json!({ "Content": row.members }),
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
                assert!(
                    !holds_first_version(&router, &layer).await,
                    "case {case:?}: a refused publish must mint no layer version"
                );
            }
            None => {
                assert_eq!(
                    answer.status,
                    201,
                    "case {case:?}: a whole location is read as one, got {} {}",
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    answer.json().get("Version").and_then(Value::as_i64),
                    Some(1),
                    "case {case:?}: a served publish must mint the layer's first version, got {}",
                    String::from_utf8_lossy(&answer.body)
                );
                assert!(
                    holds_first_version(&router, &layer).await,
                    "case {case:?}: a served publish must leave the version behind"
                );
            }
        }
    }
}

/// RULE: the sentence is the SAME for every write naming an archive in Amazon S3 — a layer
/// version's `Content` and a function's `Code` carry the same location members, so the same
/// part-stated location earns the same refusal from both.
#[tokio::test]
async fn a_function_code_and_a_layer_content_are_refused_the_same_sentence() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // The members a function's `Code` carries too: `ImageUri` and `SourceKMSKeyArn` belong to a
    // deployment package alone, and the inline-bytes rows are already shared.
    for (index, row) in rows()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.refusal.is_some())
    {
        let case = row.case;
        let layer = format!("same-sentence-{index}");
        let published = json_call(
            &router,
            "POST",
            &layer_versions_uri(&layer),
            &json!({ "Content": row.members }),
        )
        .await;
        let created = create_function(
            &router,
            &json!({
                "FunctionName": format!("same-sentence-{index}"),
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Code": row.members,
            }),
        )
        .await;

        assert_eq!(
            (
                published.status,
                published.error_code(),
                message(&published)
            ),
            (created.status, created.error_code(), message(&created)),
            "case {case:?}: the layer publish answered {} {} {:?} and the function create \
             answered {} {} {:?}",
            published.status,
            published.error_code(),
            message(&published),
            created.status,
            created.error_code(),
            message(&created)
        );
    }
}
