// SPDX-License-Identifier: CC0-1.0

//! What an `aws s3` UPLOAD made by the CLI a layer ships leaves on the object, and what a
//! transfer whose other end is a bucket that does not exist comes to — end to end over the
//! wire, with Lambda, IAM, the token service and Amazon S3 on one engine.
//!
//! RULE under test: **the CLI gives an uploaded object the media type it guesses from the name
//! of the file it carries, so a key the store answers for reports that type; a name whose
//! suffix the guess does not know carries none, and the store then answers its own default. A
//! command whose transfer the store refuses is not performed: the command exits non-zero and
//! nothing is written.**
//!
//! That is what every CDK `BucketDeployment` rides on: the construct publishes a tree with one
//! `aws s3 sync`, and a client reading one of those objects back is answered the media type its
//! own file name implies rather than the store's fallback.
//!
//! The rows differ along what the rule generalises over: WHICH suffix the file carries (markup,
//! a stylesheet, a document, plain text, an archive, an image) and whether the guess knows it at
//! all, and whether the name the type is guessed from is the one the `sync` carried or the one a
//! single-file `cp` named.
//!
//! The suite RUNS a handler, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::given_role;
use crate::event_source_mappings::{await_function_active, call};
use crate::python_layer_aws_cli::{emulator, object_access, publish_layer, s3};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The path a layer that ships the AWS CLI carries it at.
const CLI_PATH: &str = "/opt/awscli/aws";

/// The entry that layer ships at that path.
const CLI_ENTRY: &[u8] = b"#!/usr/bin/env python3\n# the AWS CLI's own entry point\n";

/// The prefix the tree is published under.
const PREFIX: &str = "site";

/// The media type Amazon S3 answers for an object written with none of its own, which is what a
/// name the guess knows no type for leaves behind.
const STORE_DEFAULT: &str = "binary/octet-stream";

/// One file of the published tree: the path it has under the source directory, the text it
/// holds, and the media type a read of the object it became answers.
///
/// SOURCE for each expected type: the media type the suffix maps to in the table every
/// implementation of this guess shares (`text/html`, `text/css`, `application/json`,
/// `text/plain`, `application/zip`, `image/png`), with a suffix the table does not carry
/// answering the store's own default.
struct FileRow {
    path: &'static str,
    text: &'static str,
    content_type: &'static str,
}

const TREE: &[FileRow] = &[
    FileRow {
        path: "index.html",
        text: "<h1>published</h1>",
        content_type: "text/html",
    },
    FileRow {
        path: "css/site.css",
        text: "body { color: teal }",
        content_type: "text/css",
    },
    FileRow {
        path: "data/report.json",
        text: "{\"rows\": 2}",
        content_type: "application/json",
    },
    FileRow {
        path: "notes.txt",
        text: "deployed by the construct",
        content_type: "text/plain",
    },
    FileRow {
        path: "pictures/logo.png",
        text: "not really an image",
        content_type: "image/png",
    },
    // A suffix no media-type table carries: the upload states no type and the store answers
    // the default it gives an object written without one.
    FileRow {
        path: "payload.unknownsuffix",
        text: "bytes of something",
        content_type: STORE_DEFAULT,
    },
];

/// The media type the store answers for one object, read through Amazon S3's own API.
async fn object_content_type(router: &MultiServiceRouter, path: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("HEAD")
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    (response.status().as_u16(), content_type)
}

/// The handler this suite runs: it writes the tree into its own storage, publishes it with one
/// `sync`, carries one file up on its own with `cp`, and reports what every child came to.
const HANDLER_SOURCE: &str = r#"
import os
import subprocess


def _ran(argv):
    try:
        done = subprocess.run(argv, capture_output=True, text=True)
    except OSError as error:
        return "%s: %s" % (type(error).__name__, error.errno)
    return {"status": done.returncode, "stdout": done.stdout, "stderr": done.stderr}


def lambda_handler(event, context):
    aws = event["cli"]
    report = {}
    for path, text in event["tree"]:
        full = "/tmp/contents/" + path
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w") as writing:
            writing.write(text)
    report["publish"] = _ran([
        aws, "s3", "sync", "/tmp/contents",
        "s3://%s/%s" % (event["bucket"], event["prefix"]),
    ])
    report["upload"] = _ran([
        aws, "s3", "cp", "/tmp/contents/notes.txt",
        "s3://%s/%s" % (event["bucket"], event["copy"]),
    ])
    # The same tree published into a bucket nothing created, which the store refuses.
    report["missing_sync"] = _ran([
        aws, "s3", "sync", "--delete", "/tmp/contents",
        "s3://%s/" % event["missing_bucket"],
    ])
    report["missing_upload"] = _ran([
        aws, "s3", "cp", "/tmp/contents/notes.txt",
        "s3://%s/notes.txt" % event["missing_bucket"],
    ])
    return report
"#;

/// Create the function `name`, running as `role_arn`, with the layer `layer`.
async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    layer: &str,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 60,
            "MemorySize": 512,
            "Layers": [layer],
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(HANDLER_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// The whole rule, driven END TO END.
#[tokio::test]
async fn an_upload_carries_the_media_type_its_file_name_implies() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "a tree published with the CLI a layer ships";
    let router = emulator();
    let bucket = "cli-content-type-site";
    let missing = "cli-content-type-never-created";
    let (created, body) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        created, 200,
        "case {case:?}: expected CreateBucket to answer 200, got {created}: {body}"
    );

    let role = given_role(&router, case, "cli-content-type-role", Some(object_access())).await;
    let layer = publish_layer(
        &router,
        case,
        "content-type-awscli",
        &[("awscli/aws", CLI_ENTRY)],
        &[],
    )
    .await;
    let function = "cli-content-type-provider";
    given_function(&router, case, function, &role, &layer).await;

    let tree: Vec<Value> = TREE
        .iter()
        .map(|row| json!([row.path, row.text]))
        .collect();
    let answered = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        &json!({
            "cli": CLI_PATH,
            "bucket": bucket,
            "missing_bucket": missing,
            "prefix": PREFIX,
            "copy": "carried/notes.txt",
            "tree": tree,
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    let report = answered.json();
    for step in ["publish", "upload"] {
        assert_eq!(
            report[step]["status"],
            json!(0),
            "case {step:?}: expected the command to exit 0, got {}",
            report[step]
        );
    }

    // The other half of the rule: a transfer into a bucket nothing created is refused, so the
    // command exits with the status a failed transfer gives it, says what the store answered,
    // and the store holds nothing under that name.
    for step in ["missing_sync", "missing_upload"] {
        assert_eq!(
            report[step]["status"],
            json!(1),
            "case {step:?}: expected a transfer into a bucket that does not exist to fail, got \
             {}",
            report[step]
        );
        let reported = report[step]["stderr"].as_str().unwrap_or_default();
        assert!(
            reported.contains("NoSuchBucket"),
            "case {step:?}: expected the store's own refusal to be reported, got {reported:?}"
        );
    }
    let (status, _) = s3(&router, "GET", &format!("/{missing}/notes.txt"), b"").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected nothing to have been written into the missing bucket, got \
         {status}"
    );

    // Every object of the published tree reports the media type its own file name implies.
    for row in TREE {
        let key = format!("{PREFIX}/{}", row.path);
        let (status, content_type) =
            object_content_type(&router, &format!("/{bucket}/{key}")).await;
        assert_eq!(
            status, 200,
            "case {key:?}: expected the store to hold the published object, got {status}"
        );
        assert_eq!(
            content_type, row.content_type,
            "case {key:?}: expected the media type the file name implies, got {content_type:?}"
        );
    }
    // ... and so does the one carried up by the single-file command, whose type is guessed from
    // the file it carried.
    let (status, content_type) =
        object_content_type(&router, &format!("/{bucket}/carried/notes.txt")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the store to hold the copied object, got {status}"
    );
    assert_eq!(
        content_type, "text/plain",
        "case {case:?}: expected the copied object to carry its file's own type, got \
         {content_type:?}"
    );
}
