// SPDX-License-Identifier: CC0-1.0

//! The AWS CLI a LAYER of a function ships, end to end over the wire: `PublishLayerVersion`,
//! `CreateFunction` with that layer and `Invoke`, with Lambda, IAM, the token service and
//! Amazon S3 on ONE engine — and the objects the command line carried read back through the
//! object store's own API.
//!
//! RULE: a program the execution environment's own mounts HOLD is a program a handler's child
//! process runs, and where that program is the AWS CLI its `aws s3` command lines really carry
//! the files they name between the environment's own filesystem and Amazon S3, signed as the
//! function's execution role — so a handler that publishes files into a bucket by running the
//! CLI its layer carries has those objects written. An environment whose mounts ship no such
//! program answers its handler the command search ending with nothing instead.
//!
//! That is the shape of every custom-resource provider that deploys files into a bucket: the
//! provider fetches its source archive with `aws s3 cp` and publishes the tree with
//! `aws s3 sync`, then answers the request it was sent.
//!
//! The rows differ along what the rule generalises over: WHICH command of the group the line
//! names (`cp` down, `cp` up, `sync` up, `sync` down), which DIRECTION it carries in, whether
//! the destination already holds a file at the same size (so the sync carries nothing),
//! whether the line asked for the extras to be pruned (`--delete`), whether its filters leave
//! only one suffix in (`--exclude`/`--include`), whether the file carried is text or bytes that
//! are no text at all, and whether the environment ships the program at all.
//!
//! The suite RUNS a handler, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::given_role;
use crate::event_source_mappings::{await_function_active, call, router_on, Answer};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The path a layer that ships the AWS CLI carries it at, which is the path a provider's
/// handler runs as its child.
const CLI_PATH: &str = "/opt/awscli/aws";

/// The entry that layer ships at that path: the real CLI is a program written for an
/// interpreter this emulator has none of, so what the archive carries is bytes of a foreign
/// program rather than a shell script.
const CLI_ENTRY: &[u8] = b"#!/usr/bin/env python3\n# the AWS CLI's own entry point\n";

/// The object a provider fetches as its source archive, and the bytes it holds — bytes that
/// are no text at all, which is what an archive is.
const ASSET_KEY: &str = "assets/source.zip";
const ASSET_BYTES: &[u8] = &[0x50, 0x4b, 0x03, 0x04, 0x00, 0xff, 0x10, 0xfe];

/// The hexadecimal the handler reports those bytes back as.
const ASSET_HEX: &str = "504b030400ff10fe";

/// The prefix the tree is published under, and the object standing under it before the sync
/// that prunes it away.
const PREFIX: &str = "site";
const STALE_KEY: &str = "site/stale.txt";

/// The files the handler writes into its own storage and then publishes.
const TREE: [(&str, &str); 3] = [
    ("index.html", "<h1>published</h1>"),
    ("css/site.css", "body { color: teal }"),
    ("data/report.json", "{\"rows\": 2}"),
];

/// Lambda, IAM, the token service and Amazon S3 over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them: the command line's own calls are dispatched back into
/// this same router, so the bucket it writes is the bucket this suite reads.
///
/// `pub(crate)` because the sibling suite over a layer that ships its program BESIDE THOUSANDS
/// OF ENTRIES (`layer_program_beside_many_entries.rs`) stands the same four services up, and
/// there is one spelling of that mounting.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(&engine);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One request to Amazon S3, made as a CLIENT makes one.
///
/// `pub(crate)` for the reason [`emulator`] is: the sibling suite reads back the object its own
/// command line carried through this same call.
pub(crate) async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The BYTES one object read answers with, for a row whose object is no text at all: the same
/// request as [`s3`], with the body left as the bytes the store answered.
async fn s3_bytes(router: &MultiServiceRouter, path: &str) -> (u16, Vec<u8>) {
    let request = http::Request::builder()
        .method("GET")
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
    (response.status().as_u16(), response.body().to_vec())
}

/// A .zip archive holding `entries` as the BYTES each of them carries and `links` as the
/// SYMBOLIC LINKS it stores them as, written in memory: how a caller uploads a layer that ships
/// an executable, and one that reaches it through a link.
fn archive(entries: &[(&str, &[u8])], links: &[(&str, &str)]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        for (name, bytes) in entries {
            writer.start_file(*name, options).expect("the entry starts");
            std::io::Write::write_all(&mut writer, bytes).expect("the entry's bytes");
        }
        // A link is stored as an entry whose own file mode names the link TYPE and whose content
        // is the path it points to, which is how every archiver that preserves links writes one.
        for (name, target) in links {
            writer
                .add_symlink((*name).to_string(), (*target).to_string(), options)
                .expect("the link starts");
        }
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Publish one layer version holding `entries` and the symbolic links `links`, answering its
/// version ARN.
///
/// `pub(crate)` for the reason [`emulator`] is.
pub(crate) async fn publish_layer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    entries: &[(&str, &[u8])],
    links: &[(&str, &str)],
) -> String {
    let published: Answer = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &json!({
            "Content": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(archive(entries, links)),
            },
            "CompatibleRuntimes": ["python3.12"],
        }),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {case:?}: expected PublishLayerVersion to answer 201, got {} {}",
        published.status,
        published.text()
    );
    published.json()["LayerVersionArn"]
        .as_str()
        .expect("the published version's ARN")
        .to_string()
}

/// Create the function `name`, running as `role_arn`, with the layers `layers` names.
async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    layers: &[String],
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
            "Layers": layers,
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

/// The policy a role that may read and write the bucket carries.
///
/// `pub(crate)` for the reason [`emulator`] is.
pub(crate) fn object_access() -> Value {
    json!([{ "Effect": "Allow", "Action": "s3:*", "Resource": "*" }])
}

/// The handler this suite runs: the shape of a provider that publishes files into a bucket —
/// it fetches its source archive with the CLI its layer ships, writes the tree it is to
/// publish into its own storage, and publishes it — reporting what every child it started came
/// to, so a refusal is a value of the answer rather than a failed invocation.
const HANDLER_SOURCE: &str = r#"
import os
import subprocess


def _ran(argv):
    """What one child came to: its status and its two streams, or the CLASS and the number of
    the error starting it raised — so a program the environment does not have is a value of
    the report rather than a failed invocation."""
    try:
        done = subprocess.run(argv, capture_output=True, text=True)
    except OSError as error:
        return "%s: %s" % (type(error).__name__, error.errno)
    return {"status": done.returncode, "stdout": done.stdout, "stderr": done.stderr}


def _walked(root):
    """Every file under `root`, as its path below it and the text it holds."""
    held = {}
    for directory, _, names in os.walk(root):
        for name in names:
            path = os.path.join(directory, name)
            with open(path) as reading:
                held[path[len(root) + 1:]] = reading.read()
    return held


def lambda_handler(event, context):
    aws = event["cli"]
    bucket = event["bucket"]
    report = {}

    # The source archive the provider was given, fetched with the CLI its layer ships: an
    # object whose bytes are no text at all, landing in the environment's own storage.
    archive = "/tmp/source.zip"
    report["download"] = _ran([aws, "s3", "cp", "s3://%s/%s" % (bucket, event["asset"]), archive])
    if os.path.exists(archive):
        with open(archive, "rb") as reading:
            report["downloaded"] = reading.read().hex()

    # The tree it then publishes, written into its own storage first.
    for path, text in event["tree"]:
        full = "/tmp/contents/" + path
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w") as writing:
            writing.write(text)
    destination = "s3://%s/%s" % (bucket, event["prefix"])
    report["publish"] = _ran([aws, "s3", "sync", "--delete", "/tmp/contents", destination])
    # The same command again: the destination now holds every file at its own size, so this
    # one carries nothing.
    report["again"] = _ran([aws, "s3", "sync", "--delete", "/tmp/contents", destination])
    # The same tree read back DOWN into the environment.
    report["fetch"] = _ran([aws, "s3", "sync", destination, "/tmp/back"])
    report["fetched"] = _walked("/tmp/back")
    # ... and one published under a second prefix, with only one suffix left in.
    report["filtered"] = _ran([
        aws, "s3", "sync", "--exclude", "*", "--include", "*.css",
        "/tmp/contents", "s3://%s/%s" % (bucket, event["filtered_prefix"]),
    ])
    # One file carried UP on its own, which is the other direction of the single-file command.
    report["upload"] = _ran([aws, "s3", "cp", archive, "s3://%s/%s" % (bucket, event["copy"])])
    # A command of the group this program performs nothing of is a command that did not run.
    report["unperformed"] = _ran([aws, "s3", "website", destination])
    return report
"#;

/// Invoke `name` over `bucket` and answer what the handler returned.
async fn invoked(router: &MultiServiceRouter, case: &str, name: &str, bucket: &str) -> Value {
    let answered = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        &json!({
            "cli": CLI_PATH,
            "bucket": bucket,
            "asset": ASSET_KEY,
            "prefix": PREFIX,
            "filtered_prefix": "filtered",
            "copy": "assets/copied.zip",
            "tree": TREE,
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
    let failure = answered.text();
    assert!(
        !failure.contains("errorType"),
        "case {case:?}: the handler reports each refusal itself, so the invocation carries no \
         function error, got {failure}"
    );
    answered.json()
}

/// The whole rule, driven END TO END: a layer that ships the CLI, a handler that runs it as its
/// child, and the objects the command lines carried read back through the object store's own
/// API.
#[tokio::test]
async fn a_handler_carries_files_with_the_aws_cli_its_layer_ships() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "a provider publishing a tree with the CLI its layer ships";
    let router = emulator();
    let bucket = "layer-cli-deployment";
    let (created, body) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        created, 200,
        "case {case:?}: expected CreateBucket to answer 200, got {created}: {body}"
    );
    let (stored, body) = s3(&router, "PUT", &format!("/{bucket}/{ASSET_KEY}"), ASSET_BYTES).await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected the asset to be stored, got {stored}: {body}"
    );
    // The object standing under the destination prefix that the source does not hold, which
    // the line asking for the extras to be pruned takes away.
    let (stored, body) = s3(
        &router,
        "PUT",
        &format!("/{bucket}/{STALE_KEY}"),
        b"left behind",
    )
    .await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected the stale object to be stored, got {stored}: {body}"
    );

    let role = given_role(&router, case, "layer-cli-role", Some(object_access())).await;
    let layer = publish_layer(&router, case, "awscli", &[("awscli/aws", CLI_ENTRY)], &[]).await;
    let function = "layer-cli-provider";
    given_function(&router, case, function, &role, &[layer]).await;
    let report = invoked(&router, case, function, bucket).await;

    // Every command line the handler ran was PERFORMED, except the one command of the group
    // this program performs nothing of.
    for step in ["download", "publish", "again", "fetch", "filtered", "upload"] {
        assert_eq!(
            report[step]["status"],
            json!(0),
            "case {step:?}: expected the command to exit 0, got {}",
            report[step]
        );
    }
    assert_ne!(
        report["unperformed"]["status"],
        json!(0),
        "case {case:?}: expected a command of the group this program performs nothing of to \
         answer a failure, got {}",
        report["unperformed"]
    );

    // The DOWNLOAD carried the object's own bytes into the environment's storage, whatever is
    // in them.
    assert_eq!(
        report["downloaded"],
        json!(ASSET_HEX),
        "case {case:?}: expected the object's own bytes in the environment, got {}",
        report["downloaded"]
    );

    // The PUBLISH carried every file of the tree, and said so one line per file.
    let published = report["publish"]["stdout"].as_str().unwrap_or_default();
    for (path, _) in TREE {
        let expected = format!("upload: /tmp/contents/{path} to s3://{bucket}/{PREFIX}/{path}");
        assert!(
            published.contains(&expected),
            "case {path:?}: expected the command to report {expected:?}, got {published:?}"
        );
    }
    // ... and took the extra the destination held away, because the line asked for it.
    let expected = format!("delete: s3://{bucket}/{STALE_KEY}");
    assert!(
        published.contains(&expected),
        "case {case:?}: expected the pruned object to be reported as {expected:?}, got \
         {published:?}"
    );

    // The SECOND pass carried nothing: every file is held at its own size already.
    assert_eq!(
        report["again"]["stdout"],
        json!(""),
        "case {case:?}: expected a second sync of the same tree to carry nothing, got {}",
        report["again"]
    );

    // The tree read back DOWN is the tree that was published.
    for (path, text) in TREE {
        assert_eq!(
            report["fetched"][path],
            json!(text),
            "case {path:?}: expected the download to write the file's own text, got {}",
            report["fetched"]
        );
    }

    // What the STORE itself holds: every file of the tree, the pruned object gone, only the
    // one suffix under the filtered prefix, and the single file carried up.
    for (path, text) in TREE {
        let (status, body) = s3(&router, "GET", &format!("/{bucket}/{PREFIX}/{path}"), b"").await;
        assert_eq!(
            status, 200,
            "case {path:?}: expected the store to hold the published object, got {status}: {body}"
        );
        assert_eq!(
            body, text,
            "case {path:?}: expected the published object to carry the file's own text, got \
             {body:?}"
        );
    }
    let (status, _) = s3(&router, "GET", &format!("/{bucket}/{STALE_KEY}"), b"").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the pruned object to be gone from the store, got {status}"
    );
    let (status, body) = s3(&router, "GET", &format!("/{bucket}/filtered/css/site.css"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the filter to leave the one suffix in, got {status}: {body}"
    );
    let (status, _) = s3(&router, "GET", &format!("/{bucket}/filtered/index.html"), b"").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the filter to keep every other suffix out, got {status}"
    );
    let (status, body) = s3_bytes(&router, &format!("/{bucket}/assets/copied.zip")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the single-file upload to be held by the store, got {status}"
    );
    assert_eq!(
        body, ASSET_BYTES,
        "case {case:?}: expected the uploaded object to carry the file's own bytes, got {body:?}"
    );
}

/// The other half of the rule: an environment whose mounts ship NO such program answers the
/// command search ending with nothing, rather than a transfer.
#[tokio::test]
async fn an_environment_that_ships_no_cli_runs_no_transfer() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "a function whose layers ship no AWS CLI";
    let router = emulator();
    let bucket = "layer-cli-absent";
    let (created, body) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        created, 200,
        "case {case:?}: expected CreateBucket to answer 200, got {created}: {body}"
    );
    let (stored, _) = s3(&router, "PUT", &format!("/{bucket}/{ASSET_KEY}"), ASSET_BYTES).await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected the asset to be stored, got {stored}"
    );
    let role = given_role(&router, case, "layer-cli-absent-role", Some(object_access())).await;
    // A layer that ships a data file and no program at all.
    let layer = publish_layer(
        &router,
        case,
        "no-cli",
        &[("python/vendored/table.csv", b"id,total\n1,42\n")],
        &[],
    )
    .await;
    let function = "layer-cli-absent-provider";
    given_function(&router, case, function, &role, &[layer]).await;
    let report = invoked(&router, case, function, bucket).await;

    // The command search ended with nothing, which is the error starting a child raises for a
    // program the environment does not have (`ENOENT`).
    assert_eq!(
        report["download"],
        json!("FileNotFoundError: 2"),
        "case {case:?}: expected the child to report the program as absent, got {}",
        report["download"]
    );
    // ... and nothing was carried: the object the line named is still the only one there.
    let (status, _) = s3(&router, "GET", &format!("/{bucket}/{PREFIX}/index.html"), b"").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected no object to have been published, got {status}"
    );
}
