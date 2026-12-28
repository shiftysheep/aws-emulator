// SPDX-License-Identifier: CC0-1.0

//! What a published endpoint answers, and what the function's log groups hold, when the
//! revision's own code FAILS TO LOAD — it raised while the package was being started, before
//! anything of it could serve a request.
//!
//! RULE: a run whose code raised while it was being LOADED never reached the point of
//! serving, so the endpoint reports it as the initialization failure it is rather than as an
//! unattributed upstream failure: `502`, with the class of the failure named in the
//! `lambda-web-error-type` response header and the `HTTP Error 502` page naming the response
//! that served it (`lambda-web-request-id`), so a client can tell a deployment whose code
//! will not load from any other failure between the address and the code.
//!
//! RULE: the same classification is what the function's LOG GROUPS report. `LoggingConfig`
//! `logGroup` is "the name of the Amazon CloudWatch Logs log group the web function sends
//! logs to", so a run reports itself there: the lines its own code wrote, an `ERROR` record
//! naming that class and carrying the message the code threw, and a `platform.initReport`
//! whose own `record` names the revision, the request whose environment it was and what the
//! phase came to — `failure` under that class for a run whose code raised while loading,
//! `success` for one that got past loading. Both the group the configuration names and its
//! `.local` twin receive them.
//!
//! Driven over the same router the emulator boots, with Amazon S3 (which holds the
//! deployment packages) and Amazon CloudWatch Logs (which holds the log groups) mounted
//! beside this service on ONE engine, so what a case reads back is what those services really
//! hold.
//!
//! The rows span what the rule generalises over: the module form the package ships its
//! server in, whether the code wrote anything before it raised, what kind of load failure it
//! is, and — for the log groups — the group the revision's configuration names. A serving
//! twin, identical but for the raise, is the positive control in both tables.

use serde_json::{json, Value};

use service_com_amazonaws_lambdaweb_lambdaweb::state::default_log_group;
use service_com_amazonaws_lambdaweb_lambdaweb::state::function_logs::LOCAL_GROUP_SUFFIX;

use super::endpoint_data_plane::{poll_until_the_build_settles, requested};
use super::revision_build_outcome::{archive, create_bucket, stage_object, BUCKET};
use super::web_function_endpoint::poll_until_active;
use super::web_function_lifecycle::{build_config, role_arn, Emulator};

/// The region every request here signs with.
const REGION: &str = "us-east-1";

/// The response header every answer a published address names the response it is by.
const REQUEST_ID_HEADER: &str = "lambda-web-request-id";

/// The response header an answer naming the class of an upstream failure reports it in.
const ERROR_TYPE_HEADER: &str = "lambda-web-error-type";

/// The class a web function whose code raised while being loaded is reported under — written
/// out here independently of the service's own constant.
const INIT_CODE_ERROR: &str = "Application.InitCodeError";

/// The marker the applications below write and raise with, so a record read back out of a
/// log group could only have come from that code.
const MARKER: &str = "orbit";

/// A deployment package whose server logs a line and then SERVES: the twin every failing row
/// is measured against.
fn serving_application() -> Vec<u8> {
    archive(&[(
        "index.js",
        br#"
console.log(process.env.LOG_MARKER + ' boot');
require('http').createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/plain' });
  res.end('up ' + req.url);
}).listen(8080);
"#,
    )])
}

/// The same package but for the raise: it logs the same line and then throws before it
/// listens, which is the single most common deployment failure.
fn throwing_application() -> Vec<u8> {
    archive(&[(
        "index.js",
        br#"
console.log(process.env.LOG_MARKER + ' boot');
throw new Error(process.env.LOG_MARKER + ' refused to start');
"#,
    )])
}

/// The same raise from a package shipped as an ES MODULE, which is the other module form a
/// Node.js package takes.
fn throwing_es_module() -> Vec<u8> {
    archive(&[
        ("package.json", b"{\"main\": \"src/server.mjs\"}"),
        (
            "src/server.mjs",
            br#"
import http from 'node:http';
throw new Error('the es module refused to start');
"#,
        ),
    ])
}

/// A package whose code raises because a module it requires is not there at all — a load
/// failure the resolution raises rather than one the code threw itself.
fn application_missing_a_module() -> Vec<u8> {
    archive(&[("index.js", b"const framework = require('./framework');\n")])
}

/// The `502` page a request that reached a revision whose code failed to load is answered
/// with, naming the response that served it.
///
/// Written out here independently of the document the service builds — one entry per LINE of
/// the page, joined by the newlines that separate them — so a drift in a tag, a sentence or a
/// line break is caught.
fn bad_gateway_page(request_id: &str) -> String {
    [
        "<!DOCTYPE html>",
        "<html>",
        "<head>",
        "    <title>HTTP Error 502</title>",
        "</head>",
        "<body>",
        "    <h1>502 Bad Gateway</h1>",
        "    <p>Request failed due to an application error.</p>",
        &format!("    <p>Request ID: {request_id}</p>"),
        "</body>",
        "</html>",
    ]
    .join("\n")
}

/// Create a web function serving the package staged under `key`, with one
/// `ApplicationManaged` endpoint and `logging` as its logging configuration, and report the
/// `revisionId` the create minted for its first revision.
async fn create_serving(emulator: &Emulator, name: &str, key: &str, logging: Value) -> String {
    let created = emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({
                "functionName": name,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", BUCKET, key, None),
                    "serviceConfig": {
                        "executionRoleArn": role_arn(name),
                        "environmentVariables": { "LOG_MARKER": MARKER },
                        "telemetryConfig": { "loggingConfig": logging },
                    },
                },
                "endpointConfig": {
                    "endpointName": "ep",
                    "endpointType": "HomeRegion",
                    "authType": "ApplicationManaged",
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "CreateWebFunction {name}: expected 202, got {} {:?}",
        created.status, created.body
    );
    created
        .field("revision")
        .and_then(|revision| revision.get("revisionId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One request to a published endpoint, answered by the decision the core's listener serves
/// at that address — read out of the ONE store the emulator's services share.
///
/// Driven through the suite-wide helper ([`super::endpoint_data_plane::requested`]), so this
/// suite puts its request again on the saturation answer by the same policy every other suite
/// that drives a published address does.
async fn request_endpoint(emulator: &Emulator, function_name: &str) -> ::http::Response<Vec<u8>> {
    requested(emulator, function_name, "ep", "GET", "/start", &[]).await
}

/// The value of `name` on `response`, or the empty string when it carries none.
fn header_of(response: &::http::Response<Vec<u8>>, name: &str) -> String {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// The body as text.
fn body_text(response: &::http::Response<Vec<u8>>) -> String {
    String::from_utf8_lossy(response.body()).to_string()
}

/// What one row expects of the endpoint's answer.
enum Answer {
    /// The code served the request itself.
    Served,
    /// The code raised while it was being loaded, so nothing of it served: what the code
    /// WORDED reaches the function's log groups rather than the client, which is asserted by
    /// the sibling test below.
    FailedToLoad,
}

/// RULE: a revision whose code raised while it was being LOADED is answered `502` naming that
/// class, with the page that names the response it is — and the twin that got past loading is
/// served by its own code.
#[tokio::test]
async fn a_revision_whose_code_fails_to_load_is_answered_as_an_initialization_failure() {
    let emulator = Emulator::with_object_store_and_log_groups();
    create_bucket(&emulator).await;
    stage_object(&emulator, "serving.zip", serving_application()).await;
    stage_object(&emulator, "throwing.zip", throwing_application()).await;
    stage_object(&emulator, "throwing-esm.zip", throwing_es_module()).await;
    stage_object(&emulator, "missing-module.zip", application_missing_a_module()).await;

    // (case, the function's name, the package it is built from, what the address answers)
    let rows: [(&str, &str, &str, Answer); 4] = [
        (
            "the serving twin",
            "load-control",
            "serving.zip",
            Answer::Served,
        ),
        (
            "a CommonJS server that throws before it listens",
            "load-throws",
            "throwing.zip",
            Answer::FailedToLoad,
        ),
        (
            "an ES module that throws before it listens",
            "load-throws-esm",
            "throwing-esm.zip",
            Answer::FailedToLoad,
        ),
        (
            "a package requiring a module that is not there",
            "load-missing-module",
            "missing-module.zip",
            Answer::FailedToLoad,
        ),
    ];
    // Every function is created first, so the builds settle alongside one another instead of
    // one span after the other.
    for (_, name, key, _) in &rows {
        let _ = create_serving(&emulator, name, key, json!({})).await;
    }
    for (case, name, _, expected) in &rows {
        poll_until_active(&emulator, name, "ep").await;
        poll_until_the_build_settles(&emulator, name).await;
        let answered = request_endpoint(&emulator, name).await;
        let request_id = header_of(&answered, REQUEST_ID_HEADER);
        assert!(
            !request_id.is_empty(),
            "case {case:?}: every answer names the response it is"
        );
        match expected {
            Answer::Served => {
                assert_eq!(
                    (answered.status().as_u16(), body_text(&answered)),
                    (200, "up /start".to_string()),
                    "case {case:?}: expected the code's own answer, got {} {:?}",
                    answered.status(),
                    body_text(&answered)
                );
                assert_eq!(
                    header_of(&answered, ERROR_TYPE_HEADER),
                    "",
                    "case {case:?}: an answer the code served names no failure class"
                );
            }
            Answer::FailedToLoad => {
                assert_eq!(
                    answered.status().as_u16(),
                    502,
                    "case {case:?}: expected 502, got {} with {:?}",
                    answered.status(),
                    body_text(&answered)
                );
                assert_eq!(
                    header_of(&answered, ERROR_TYPE_HEADER),
                    INIT_CODE_ERROR,
                    "case {case:?}: expected the class of the failure to be named, got {:?}",
                    header_of(&answered, ERROR_TYPE_HEADER)
                );
                assert_eq!(
                    header_of(&answered, "content-type"),
                    "text/html",
                    "case {case:?}: expected the error page's own media type, got {:?}",
                    header_of(&answered, "content-type")
                );
                assert_eq!(
                    body_text(&answered),
                    bad_gateway_page(&request_id),
                    "case {case:?}: expected the error page naming this response, got {:?}",
                    body_text(&answered)
                );
            }
        }
    }
}

/// Every record the log group `group` holds, as a client reads one: `FilterLogEvents` over
/// the whole group.
async fn records(emulator: &Emulator, group: &str) -> Vec<String> {
    let answered = logs_call(
        emulator,
        "FilterLogEvents",
        json!({ "logGroupName": group }),
    )
    .await;
    assert_eq!(
        answered.0, 200,
        "FilterLogEvents({group:?}): expected 200, got {} with {:?}",
        answered.0, answered.1
    );
    answered.1["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event.get("message").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// Call `operation` of the Amazon CloudWatch Logs service mounted on the same router, the way
/// an SDK drives it: `POST /` with `X-Amz-Target: Logs_20140328.<Op>`, signed for that
/// service so the router can name it.
async fn logs_call(emulator: &Emulator, operation: &str, body: Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Logs_20140328.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/logs/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=deadbeef"
            ),
        )
        .body(::bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = emulator.router().dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let read = if bytes.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, read)
}

/// The `level` and `message` of each APPLICATION record of `held`, in the order the group
/// holds them.
fn application_records(held: &[String]) -> Vec<(String, String)> {
    held.iter()
        .filter_map(|record| ::serde_json::from_str::<Value>(record).ok())
        .filter(|record| record.get("type").is_none())
        .map(|record| {
            (
                record["level"].as_str().unwrap_or_default().to_string(),
                record["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Every `platform.initReport` event `held` holds, as the event itself: it names the
/// revision it is of, and its record states what that initialization came to.
fn init_reports(held: &[String]) -> Vec<Value> {
    held.iter()
        .filter_map(|record| ::serde_json::from_str::<Value>(record).ok())
        .filter(|record| record.get("type") == Some(&json!("platform.initReport")))
        .collect()
}

/// RULE: both the log group the revision's configuration names and its `.local` twin receive
/// what the run produced — the code's own output, the `ERROR` record naming the class of a
/// load failure and the message the code threw, and the `platform.initReport` whose `record`
/// names the revision and states what the phase came to.
#[tokio::test]
async fn both_log_groups_hold_the_runs_output_and_what_its_initialization_came_to() {
    let emulator = Emulator::with_object_store_and_log_groups();
    create_bucket(&emulator).await;
    stage_object(&emulator, "logged-serving.zip", serving_application()).await;
    stage_object(&emulator, "logged-throwing.zip", throwing_application()).await;

    // (case, the function's name, the package it is built from, the group its configuration
    // names, whether its code raises while loading)
    let rows: [(&str, &str, &str, Option<&str>, bool); 3] = [
        (
            "the serving twin",
            "logs-control",
            "logged-serving.zip",
            None,
            false,
        ),
        (
            "a server that throws before it listens",
            "logs-throws",
            "logged-throwing.zip",
            None,
            true,
        ),
        (
            "a revision that names a log group of its own",
            "logs-named-group",
            "logged-throwing.zip",
            Some("/aws/lambda/web/chosen-by-the-caller"),
            true,
        ),
    ];
    let mut revisions: Vec<String> = Vec::new();
    for (_, name, key, group, _) in &rows {
        let logging = match group {
            Some(group) => json!({ "logGroup": group }),
            None => json!({}),
        };
        revisions.push(create_serving(&emulator, name, key, logging).await);
    }
    for ((case, name, _, group, raises), revision_id) in rows.iter().zip(&revisions) {
        poll_until_active(&emulator, name, "ep").await;
        poll_until_the_build_settles(&emulator, name).await;
        let answered = request_endpoint(&emulator, name).await;
        assert_eq!(
            answered.status().as_u16(),
            if *raises { 502 } else { 200 },
            "case {case:?}: the request must have reached the code, got {} with {:?}",
            answered.status(),
            body_text(&answered)
        );
        let configured = group.map_or_else(|| default_log_group(name), ToString::to_string);
        for group in [
            configured.clone(),
            format!("{configured}{LOCAL_GROUP_SUFFIX}"),
        ] {
            let held = records(&emulator, &group).await;
            let mut expected = vec![("INFO".to_string(), format!("{MARKER} boot"))];
            if *raises {
                expected.push((
                    "ERROR".to_string(),
                    format!(
                        "Application.InitCodeError: could not load customer code: {MARKER} \
                         refused to start"
                    ),
                ));
            }
            assert_eq!(
                application_records(&held),
                expected,
                "case {case:?}, group {group:?}: expected the run's own records, got {held:?}"
            );
            let reported = init_reports(&held);
            let [report] = reported.as_slice() else {
                panic!(
                    "case {case:?}, group {group:?}: expected one record of the initialization, \
                     got {reported:?}"
                );
            };
            assert_eq!(
                report
                    .get("record")
                    .and_then(|stated| stated.get("revisionId"))
                    .and_then(Value::as_str),
                Some(revision_id.as_str()),
                "case {case:?}, group {group:?}: expected the event to name the revision it is \
                 of, got {report:?}"
            );
            let stated = report.get("record").cloned().unwrap_or(Value::Null);
            let requested = stated
                .get("requestId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !requested.is_empty(),
                "case {case:?}, group {group:?}: expected the event to name the request whose \
                 environment it is of, got {report:?}"
            );
            let mut expected = if *raises {
                json!({ "status": "failure", "errorType": INIT_CODE_ERROR })
            } else {
                json!({ "status": "success" })
            };
            if let Some(members) = expected.as_object_mut() {
                members.insert("revisionId".to_string(), json!(revision_id));
                members.insert("requestId".to_string(), json!(requested));
            }
            assert_eq!(
                stated, expected,
                "case {case:?}, group {group:?}: expected what the phase came to, got {report:?}"
            );
        }
    }
}
