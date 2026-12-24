// SPDX-License-Identifier: CC0-1.0

//! A layer that ships a PROGRAM BESIDE THOUSANDS OF OTHER ENTRIES, end to end over the wire:
//! `PublishLayerVersion`, `CreateFunction` with that layer and `Invoke`, with Lambda, IAM, the
//! token service and Amazon S3 on ONE engine.
//!
//! RULE: **every entry a function's deployment package or one of its layers carries is a file of
//! the execution environment's filesystem — whatever KIND of file it is and however many entries
//! sit beside it in the same archive — so a program such an archive ships is a program the
//! handler reads and starts as a child process, a data file behind thousands of modules reads
//! back as itself, and a path the archive stores as a symbolic LINK reads as what it points to.**
//! An environment that mounted only the first entries of one kind would leave the archive's own
//! executable out, and a handler starting it would read the command search ending with nothing
//! ("No such file or directory") for a program its layer really carries.
//!
//! That is the shape of every CloudFormation custom-resource provider the CDK deploys through
//! its `BucketDeployment` construct: a handler of a few lines whose layer is a bundled
//! command-line tool of thousands of files, which it runs as a child process to carry the
//! deployment's objects.
//!
//! The rows differ along what the rule generalises over: how many entries sit beside the program
//! in its archive (none, a thousand, and more than one read of an archive used to examine),
//! WHERE in the archive the program sits (ahead of them and behind them), and which kinds of
//! entry stand beside it (importable modules, a data file that is none, and a symbolic link to
//! that data file).
//!
//! Every row drives the emulator through its own wire — the layer published, the function
//! created and invoked, and the object its command line carried read back through Amazon S3's
//! own API — so a row whose environment reported the program present without being able to run
//! it fails here.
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

/// The path the layer carries its program at, which is the path the handler runs as its child —
/// the path the CDK's own deployment handler runs its bundled CLI at.
const CLI_PATH: &str = "/opt/awscli/aws";

/// The entry the layer ships at that path: the real tool is a program written for an
/// interpreter this emulator has none of, so the archive carries the bytes of a foreign program
/// rather than a shell script.
const CLI_ENTRY: &[u8] = b"#!/usr/bin/env python3\n# the AWS CLI's own entry point\n";

/// A data file the same layer ships, stored BEHIND every module of the archive, and the text it
/// carries: a file a package reads rather than imports, which is as much a file of the mount as
/// the program is.
const DATA_PATH: &str = "/opt/awscli/data/endpoints.json";
const DATA_TEXT: &str = "{\"partitions\": 1}\n";

/// A path the same layer stores as a SYMBOLIC LINK to that data file, relative to its own
/// directory the way an archiver stores one.
const LINK_PATH: &str = "/opt/awscli/data/current.json";
const LINK_TARGET: &str = "endpoints.json";

/// The object the handler's command line fetches, and the text it holds.
const OBJECT_KEY: &str = "assets/payload.txt";
const OBJECT_TEXT: &str = "carried by the layer's own program";

/// Where the handler writes it in its own storage.
const FETCHED_PATH: &str = "/tmp/fetched.txt";

/// The handler this suite runs: it reports what the environment holds at the two paths its
/// layer ships, then runs the program at the first of them as a child process — reporting what
/// that child came to, so a program the environment does not have is a value of the report
/// rather than a failed invocation.
const HANDLER_SOURCE: &str = r#"
import os
import subprocess


def _text(path):
    """The text at `path`, or the CLASS of the error reading it raised."""
    try:
        with open(path) as reading:
            return reading.read()
    except OSError as error:
        return "%s: %s" % (type(error).__name__, error.errno)


def _ran(argv):
    """What one child came to, or the CLASS of the error starting it raised."""
    try:
        done = subprocess.run(argv, capture_output=True, text=True)
    except OSError as error:
        return "%s: %s" % (type(error).__name__, error.errno)
    return {"status": done.returncode, "stdout": done.stdout, "stderr": done.stderr}


def lambda_handler(event, context):
    program = event["program"]
    report = {
        "exists": os.path.exists(program),
        "program": _text(program),
        "data": _text(event["data"]),
        "link": _text(event["link"]),
    }
    report["child"] = _ran([program, "s3", "cp", event["source"], event["target"]])
    if isinstance(report["child"], dict):
        report["fetched"] = _text(event["target"])
    # ... and what a child of this environment reads at the path the archive stored as a LINK,
    # which is a file of the tree that child runs over exactly as the data file itself is.
    report["read_through_the_link"] = _ran(["cat", event["link"]])
    return report
"#;

/// One row: the names its records are created under, and how many modules the layer ships
/// BEFORE and AFTER the program in its own archive.
struct LayerRow {
    case: &'static str,
    slug: &'static str,
    before: usize,
    after: usize,
}

/// The rows: the program alone, the program behind a thousand modules, the program behind more
/// modules than one read of an archive used to examine at all, and the program ahead of that
/// same crowd — which is the same archive with its entries in the other order.
const LAYER_ROWS: &[LayerRow] = &[
    LayerRow {
        case: "a program alone in its layer",
        slug: "alone",
        before: 0,
        after: 0,
    },
    LayerRow {
        case: "a program behind a thousand modules",
        slug: "thousand",
        before: 1_000,
        after: 0,
    },
    LayerRow {
        case: "a program behind more modules than one read once examined",
        slug: "crowded",
        before: 5_000,
        after: 0,
    },
    LayerRow {
        case: "a program ahead of thousands of modules",
        slug: "ahead",
        before: 0,
        after: 5_000,
    },
];

/// The entries one row's layer carries: its modules, the program among them at the row's own
/// position, and the data file behind every one of them.
fn entries_of(row: &LayerRow) -> Vec<(String, Vec<u8>)> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let module = |index: usize| {
        (
            format!("awscli/botocore/module{index:05}.py"),
            format!("# module {index}\nVALUE = {index}\n").into_bytes(),
        )
    };
    for index in 0..row.before {
        entries.push(module(index));
    }
    entries.push((
        CLI_PATH.trim_start_matches("/opt/").to_string(),
        CLI_ENTRY.to_vec(),
    ));
    for index in row.before..row.before + row.after {
        entries.push(module(index));
    }
    entries.push((
        DATA_PATH.trim_start_matches("/opt/").to_string(),
        DATA_TEXT.as_bytes().to_vec(),
    ));
    entries
}

/// Create the function `name`, running as `role_arn`, with `layer` attached.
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

/// The whole rule, driven end to end for every row.
#[tokio::test]
async fn a_program_a_layer_ships_beside_many_entries_is_in_the_environment() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    for row in LAYER_ROWS {
        let case = row.case;
        let router = emulator();
        let bucket = &format!("layer-crowd-{}", row.slug);
        let (created, body) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
        assert_eq!(
            created, 200,
            "case {case:?}: expected CreateBucket to answer 200, got {created}: {body}"
        );
        let (stored, body) = s3(
            &router,
            "PUT",
            &format!("/{bucket}/{OBJECT_KEY}"),
            OBJECT_TEXT.as_bytes(),
        )
        .await;
        assert_eq!(
            stored, 200,
            "case {case:?}: expected the object to be stored, got {stored}: {body}"
        );

        let role = given_role(
            &router,
            case,
            &format!("layer-crowd-{}-role", row.slug),
            Some(object_access()),
        )
        .await;
        let held = entries_of(row);
        let entries: Vec<(&str, &[u8])> = held
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
            .collect();
        let layer = publish_layer(
            &router,
            case,
            &format!("crowded-{}", row.slug),
            &entries,
            // The link the same layer ships, stored as the link it is: the data file under a
            // second name, which is what reading through one answers.
            &[(
                LINK_PATH.trim_start_matches("/opt/"),
                LINK_TARGET,
            )],
        )
        .await;
        let function = &format!("layer-crowd-{}-provider", row.slug);
        given_function(&router, case, function, &role, &layer).await;

        let answered = call(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            &json!({
                "program": CLI_PATH,
                "data": DATA_PATH,
                "link": LINK_PATH,
                "source": format!("s3://{bucket}/{OBJECT_KEY}"),
                "target": FETCHED_PATH,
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
        let report: Value = answered.json();

        // The PROGRAM is a file of the environment, carrying the archive's own bytes.
        assert_eq!(
            report["exists"],
            json!(true),
            "case {case:?}: expected the environment to hold {CLI_PATH:?}, got {report}"
        );
        assert_eq!(
            report["program"].as_str().unwrap_or_default().as_bytes(),
            CLI_ENTRY,
            "case {case:?}: expected {CLI_PATH:?} to carry the archive's own bytes, got {}",
            report["program"]
        );
        // ... and so is the DATA file behind every module of the same archive.
        assert_eq!(
            report["data"],
            json!(DATA_TEXT),
            "case {case:?}: expected {DATA_PATH:?} to carry its own text, got {}",
            report["data"]
        );
        // ... and the path the archive stored as a LINK reads as what it points to, for the
        // handler and for a child of it alike.
        assert_eq!(
            report["link"],
            json!(DATA_TEXT),
            "case {case:?}: expected {LINK_PATH:?} to read as the file it names, got {}",
            report["link"]
        );
        assert_eq!(
            report["read_through_the_link"]["stdout"],
            json!(DATA_TEXT),
            "case {case:?}: expected a child to read {LINK_PATH:?} as the file it names, got {}",
            report["read_through_the_link"]
        );
        // The handler's CHILD found that program and performed its command line, which is what
        // makes the entry a program of the environment rather than only a file of it.
        assert_eq!(
            report["child"]["status"],
            json!(0),
            "case {case:?}: expected the layer's own program to run, got {}",
            report["child"]
        );
        // ... and the object it names really reached the environment's own storage.
        assert_eq!(
            report["fetched"],
            json!(OBJECT_TEXT),
            "case {case:?}: expected the object's own text at {FETCHED_PATH:?}, got {}",
            report["fetched"]
        );
    }
}
