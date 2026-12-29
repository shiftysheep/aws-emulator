// SPDX-License-Identifier: CC0-1.0

//! Which CALL an object was created with, for a bucket whose notification configuration arms a
//! Lambda function: the leg a client walks when it BACKFILLS objects that predate the
//! configuration, or assembles one too large for a single write, and expects the same handler to
//! run on them as on a one-shot write.
//!
//! RULE: an `s3:ObjectCreated:*` configuration covers an object created by ANY of the calls that
//! create one — the enum spells those calls out as the details of the type (`Put`, `Post`,
//! `Copy`, `CompleteMultipartUpload`:
//! `smithy_query(query="shape",shape="Event")`), and the wildcard "stands for every event of that
//! type" — so the destination's handler runs for each of them exactly as it does for a one-shot
//! write, while a call that creates NO object (an upload abandoned before it completed) publishes
//! nothing at all.
//!
//! What only this suite reaches is the CREATING CALL dimension. The sibling
//! [`crate::notification_lambda_handler_run`] pins which KEYS one configuration's filter admits
//! and owns the emulator, the deployment package and the converting handler this suite drives;
//! [`crate::notification_pipeline_dismantling`] pins what happens when a part of the pipeline goes
//! away. Every one of them writes with `PutObject` alone, so an emitter that published only for a
//! one-shot write — leaving a copied or an assembled object unconverted — would pass all of them:
//! it is exactly the backfill of objects written before the configuration was recorded, and the
//! assembly of a large one, that such an emitter would silently drop.
//!
//! The rows differ along what the rule generalises over: the call the object is created with (a
//! one-shot write, a copy of an object the configuration's own filter excludes, a multipart upload
//! completed into the key) and, as the other half of the rule, a call of the same loop that creates
//! nothing (that upload abandoned instead). Each absence is read only after the conversions of the
//! created rows have been observed, so an absence is the delivery Amazon S3 did not make and never
//! lateness.
//!
//! Amazon S3, Lambda, IAM and the token service are mounted on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them, so the bucket this suite reads is the bucket the handler
//! wrote.

use std::time::Instant;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::bucket_lifecycle::elements_of;
use crate::multipart_upload_completion::completion_payload;
use crate::notification_lambda_handler_run::{
    converted_document, converted_key, lambda_configuration, package, Emulator, BUDGET,
    CONVERTING_HANDLER, CSV_BODY, FUNCTIONS_URI, HANDLER, INVOKE_ACTION, LOOK, REGION,
    S3_PRINCIPAL,
};

/// The bucket, the function and the execution role this suite drives.
const BUCKET: &str = "notification-creating-calls";
const FUNCTION: &str = "creating-call-converter";
const ROLE: &str = "creating-call-converter-role";
const ROLE_POLICY: &str = "convert";

/// The event class the configuration covers: the whole-type wildcard, which "stands for every
/// event of that type" — the four `s3:ObjectCreated:<detail>` values the enum publishes
/// (`smithy_query(query="shape",shape="Event")`).
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// The key the COPY row copies FROM: under a prefix the configuration's filter excludes, so the
/// write of the source itself publishes nothing and the only event that can convert the target is
/// the copy's own.
const COPY_SOURCE_KEY: &str = "seed/legacy-ledger.csv";

/// Which call a row creates (or fails to create) its object with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CreatedBy {
    /// `PutObject` — the one-shot write every sibling suite drives.
    OneShotWrite,
    /// `CopyObject` of [`COPY_SOURCE_KEY`], which is how a client backfills an object that
    /// predates the configuration.
    Copy,
    /// `CompleteMultipartUpload` — the call that creates the object a multipart upload assembled.
    MultipartCompletion,
    /// `AbortMultipartUpload` — the call that discards the upload, creating nothing: "After a
    /// multipart upload is aborted, no additional parts can be uploaded using that upload ID"
    /// (`AbortMultipartUpload`'s own documentation).
    AbandonedUpload,
}

impl CreatedBy {
    /// Whether this call leaves an object behind: every one of them but the abandoned upload,
    /// which is the half of the rule that requires silence.
    const fn creates(self) -> bool {
        !matches!(self, Self::AbandonedUpload)
    }
}

/// One row: the call and the key it addresses. Whether an object is created there follows from
/// the call itself ([`CreatedBy::creates`]), so no row can state the two inconsistently.
struct Row {
    case: &'static str,
    created_by: CreatedBy,
    key: &'static str,
}

/// The rows. Every key is one every rule of the configuration's filter admits, so what a row
/// varies is the CALL and nothing else; each key has a stem of its own, so no row's conversion
/// can stand in for another's.
const ROWS: [Row; 4] = [
    Row {
        case: "a one-shot write",
        created_by: CreatedBy::OneShotWrite,
        key: "raw/direct.csv",
    },
    Row {
        case: "a copy of an object the filter excludes",
        created_by: CreatedBy::Copy,
        key: "raw/backfilled.csv",
    },
    Row {
        case: "a multipart upload completed into the key",
        created_by: CreatedBy::MultipartCompletion,
        key: "raw/assembled.csv",
    },
    Row {
        case: "a multipart upload abandoned before it completed",
        created_by: CreatedBy::AbandonedUpload,
        key: "raw/abandoned.csv",
    },
];

/// Carry out this row's creating call against `BUCKET`, and assert the call itself is served —
/// what a client is told about its own call never depends on a delivery.
async fn make_the_call(emulator: &Emulator, row: &Row) {
    let case = row.case;
    match row.created_by {
        CreatedBy::OneShotWrite => {
            let written = emulator
                .s3("PUT", &format!("/{BUCKET}/{}", row.key), CSV_BODY.as_bytes())
                .await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: PutObject({:?}) must succeed, got {} with {}",
                row.key, written.status, written.body
            );
        }
        CreatedBy::Copy => {
            // `x-amz-copy-source` is what separates `CopyObject` from `PutObject` on the same
            // method and path.
            let source = format!("{BUCKET}/{COPY_SOURCE_KEY}");
            let copied = emulator
                .send_with(
                    "s3",
                    "PUT",
                    &format!("/{BUCKET}/{}", row.key),
                    &[
                        ("content-type", "application/octet-stream"),
                        ("x-amz-copy-source", source.as_str()),
                    ],
                    Vec::new(),
                )
                .await;
            assert_eq!(
                copied.status, 200,
                "case {case:?}: CopyObject({COPY_SOURCE_KEY:?} -> {:?}) must succeed, got {} \
                 with {}",
                row.key, copied.status, copied.body
            );
        }
        CreatedBy::MultipartCompletion => {
            let upload = initiated(emulator, case, row.key).await;
            let etag = uploaded_part(emulator, case, row.key, &upload).await;
            let completed = emulator
                .send_with(
                    "s3",
                    "POST",
                    &format!("/{BUCKET}/{}?uploadId={upload}", row.key),
                    &[("content-type", "application/xml")],
                    completion_payload(&[(1, etag)]).into_bytes(),
                )
                .await;
            assert_eq!(
                completed.status, 200,
                "case {case:?}: CompleteMultipartUpload({:?}) must succeed, got {} with {}",
                row.key, completed.status, completed.body
            );
        }
        CreatedBy::AbandonedUpload => {
            let upload = initiated(emulator, case, row.key).await;
            uploaded_part(emulator, case, row.key, &upload).await;
            // The `x-id` literal is part of the operation's own binding, and is what separates
            // the abort from a delete of the object at the same address
            // (`smithy_query(query="operation",operation="AbortMultipartUpload")` reports
            // `http {method: DELETE, code: 204}`).
            let aborted = emulator
                .s3(
                    "DELETE",
                    &format!(
                        "/{BUCKET}/{}?uploadId={upload}&x-id=AbortMultipartUpload",
                        row.key
                    ),
                    &[],
                )
                .await;
            assert_eq!(
                aborted.status, 204,
                "case {case:?}: AbortMultipartUpload({:?}) must succeed, got {} with {}",
                row.key, aborted.status, aborted.body
            );
        }
    }
}

/// `POST /<bucket>/<key>?uploads` — `CreateMultipartUpload`, answering the upload id the store
/// minted.
async fn initiated(emulator: &Emulator, case: &str, key: &str) -> String {
    let answer = emulator
        .s3("POST", &format!("/{BUCKET}/{key}?uploads"), &[])
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: CreateMultipartUpload({key:?}) must succeed, got {} with {}",
        answer.status, answer.body
    );
    elements_of(&answer.body, "UploadId")
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: an initiation must report an UploadId, got {}", answer.body)
        })
}

/// `PUT /<bucket>/<key>?partNumber=1&uploadId=<id>` — `UploadPart`, answering the entity tag the
/// completion then names the part by, read off `ListParts` so nothing here depends on a response
/// header. ONE part carrying the whole CSV: "there is no minimum size limit on the last part of
/// your multipart upload" (Amazon S3 User Guide, *Amazon S3 multipart upload limits*).
async fn uploaded_part(emulator: &Emulator, case: &str, key: &str, upload: &str) -> String {
    let uploaded = emulator
        .s3(
            "PUT",
            &format!("/{BUCKET}/{key}?partNumber=1&uploadId={upload}"),
            CSV_BODY.as_bytes(),
        )
        .await;
    assert_eq!(
        uploaded.status, 200,
        "case {case:?}: UploadPart({key:?}) must succeed, got {} with {}",
        uploaded.status, uploaded.body
    );
    let listed = emulator
        .s3(
            "GET",
            &format!("/{BUCKET}/{key}?uploadId={upload}&x-id=ListParts"),
            &[],
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListParts({key:?}) must succeed, got {} with {}",
        listed.status, listed.body
    );
    let tag = elements_of(&listed.body, "ETag")
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the uploaded part must be reported with its ETag, got {}",
                listed.body
            )
        });
    // An entity tag travels wrapped in double quotes, escaped by the XML document; the parts
    // list names the same part with that pair or without it, so only the pair is trimmed.
    tag.replace("&quot;", "\"").trim_matches('"').to_string()
}

/// Wait until the object at `key` is served, and answer what it held — the delivery is
/// asynchronous, so this waits for the CONDITION rather than for a span of this suite's own
/// choosing.
async fn served_within(emulator: &Emulator, case: &str, key: &str) -> String {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = emulator.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
        if answer.status == 200 {
            return answer.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: nothing was ever served at {key:?} (last read answered {} with {})",
            answer.status,
            answer.body
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: every call that creates an object publishes to the armed configuration, and a call that
/// creates none publishes nothing.
#[tokio::test]
async fn every_call_that_creates_an_object_runs_the_armed_handler() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();
    let function_arn = format!("arn:aws:lambda:{REGION}:{account}:function:{FUNCTION}");

    // ---- the estate: the execution role the handler's own Amazon S3 calls are made as, the
    // function, the grant Amazon S3 publishes under, and the bucket.
    emulator
        .query(
            "setup",
            "iam",
            "CreateRole",
            &[
                ("RoleName", ROLE.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    emulator
        .query(
            "setup",
            "iam",
            "PutRolePolicy",
            &[
                ("RoleName", ROLE.to_string()),
                ("PolicyName", ROLE_POLICY.to_string()),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["s3:GetObject", "s3:PutObject"],
                            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    let created = emulator
        .lambda(
            "POST",
            FUNCTIONS_URI,
            serde_json::to_vec(&json!({
                "FunctionName": FUNCTION,
                "Role": format!("arn:aws:iam::{account}:role/{ROLE}"),
                "Runtime": "python3.12",
                "Handler": HANDLER,
                "Timeout": 30,
                "Code": {
                    "ZipFile": base64::engine::general_purpose::STANDARD
                        .encode(package(CONVERTING_HANDLER)),
                },
            }))
            .expect("the create body serializes"),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case \"setup\": CreateFunction must succeed, got {} with {}",
        created.status, created.body
    );

    // An invocation needs a function in `Active`, which the clock owes: waited for by LOOKING
    // rather than by sleeping a span of this suite's own choosing.
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = emulator
            .lambda("GET", &format!("{FUNCTIONS_URI}/{FUNCTION}"), Vec::new())
            .await;
        assert_eq!(
            read.status, 200,
            "case \"setup\": GetFunction must succeed, got {} with {}",
            read.status, read.body
        );
        let reported: Value = serde_json::from_str(&read.body).unwrap_or(Value::Null);
        let state = reported["Configuration"]["State"].as_str().unwrap_or("");
        if state == "Active" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"setup\": the function never reached Active, last reported {state:?}"
        );
        tokio::time::sleep(LOOK).await;
    }

    let granted = emulator
        .lambda(
            "POST",
            &format!("{FUNCTIONS_URI}/{FUNCTION}/policy"),
            serde_json::to_vec(&json!({
                "StatementId": "s3-invoke",
                "Action": INVOKE_ACTION,
                "Principal": S3_PRINCIPAL,
                "SourceArn": format!("arn:aws:s3:::{BUCKET}"),
            }))
            .expect("the permission body serializes"),
        )
        .await;
    assert_eq!(
        granted.status, 201,
        "case \"setup\": AddPermission must succeed, got {} with {}",
        granted.status, granted.body
    );
    emulator
        .s3_ok("setup", "PUT", &format!("/{BUCKET}"), &[])
        .await;
    emulator
        .s3_ok(
            "setup",
            "PUT",
            &format!("/{BUCKET}?notification"),
            lambda_configuration(&function_arn, OBJECT_CREATED).as_bytes(),
        )
        .await;

    // The object the COPY row copies from, under a prefix no rule of the filter admits: the
    // write that put it there publishes nothing, which is what makes its copy's conversion the
    // copy's own.
    emulator
        .s3_ok(
            "setup",
            "PUT",
            &format!("/{BUCKET}/{COPY_SOURCE_KEY}"),
            CSV_BODY.as_bytes(),
        )
        .await;

    // ---- the rows: each row's own creating call, in table order.
    for row in &ROWS {
        make_the_call(&emulator, row).await;
    }

    // Every row that created an object: the object is there, and the handler ran on its event and
    // wrote what it converted.
    for row in ROWS.iter().filter(|row| row.created_by.creates()) {
        let case = row.case;
        let held = served_within(&emulator, case, row.key).await;
        assert_eq!(
            held, CSV_BODY,
            "case {case:?}: the created object must hold what the call wrote, got {held:?}"
        );
        let target = converted_key(row.key);
        let served = served_within(&emulator, case, &target).await;
        let document: Value = serde_json::from_str(&served).unwrap_or_else(|error| {
            panic!("case {case:?}: expected the handler's converted document, got {error} for {served:?}")
        });
        assert_eq!(
            document,
            converted_document(),
            "case {case:?}: expected {:?} to be converted row for row, got {document}",
            row.key
        );
    }

    // And the call that created nothing published nothing: read only now, with every conversion
    // above already observed, so this absence is an absence rather than lateness.
    for row in ROWS.iter().filter(|row| !row.created_by.creates()) {
        let case = row.case;
        let object = emulator
            .s3("GET", &format!("/{BUCKET}/{}", row.key), &[])
            .await;
        assert_eq!(
            object.status, 404,
            "case {case:?}: no object may exist at {:?}, got {} with {}",
            row.key, object.status, object.body
        );
        let target = converted_key(row.key);
        let converted = emulator.s3("GET", &format!("/{BUCKET}/{target}"), &[]).await;
        assert_eq!(
            converted.status, 404,
            "case {case:?}: nothing was created, so nothing may be written to {target:?}; the \
             read answered {} with {}",
            converted.status, converted.body
        );
    }

    // The excluded source of the copy reached the function not at all, whatever its own write
    // and the copy of it did.
    let source_target = converted_key(COPY_SOURCE_KEY);
    let source_conversion = emulator
        .s3("GET", &format!("/{BUCKET}/{source_target}"), &[])
        .await;
    assert_eq!(
        source_conversion.status, 404,
        "case \"the copy's own source\": {COPY_SOURCE_KEY:?} passes no rule of the filter, so \
         nothing may be written to {source_target:?}; the read answered {} with {}",
        source_conversion.status, source_conversion.body
    );
}
