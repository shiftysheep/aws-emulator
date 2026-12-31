// SPDX-License-Identifier: CC0-1.0

//! `TestConnectionFunction` end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The rules under test are:
//!
//! * "Tests a connection function": a connection function's code runs with the connection it
//!   decides about in scope as the global `connection` — and is handed that connection where
//!   it declares a `handler` — so the result is what the STORED code of the addressed stage DID
//!   with the submitted connection object: the DECISION it took (`connection.allow()` or
//!   `connection.deny()`), reported as that function's RESULT document — the connection status
//!   the decision set and the custom log data it was taken with, never the connection object
//!   the request submitted — the lines it logged in the order it logged them, and — when it
//!   failed — the error message of that failure, beside the summary of
//!   the stage that ran and the share of the allowed execution time the run took. Code that
//!   takes no decision and fails at nothing reports no decision document and no error;
//! * a result that is served at all reports BOTH halves of the run: the output member is
//!   present on every 200 and carries the empty JSON object for a run that took no decision
//!   at all, and the error-message member is present on every 200 and carries the
//!   EMPTY STRING for a run that reported no error;
//! * the stage decides WHICH stored record runs: a request naming no stage tests the stage a
//!   connection function is created in, `LIVE` tests what a publish copied there, and a stage
//!   no stored connection function has — the `LIVE` stage of one nothing published among
//!   them — is an entity that was not found (`EntityNotFound`, HTTP 404), as is an id of the
//!   shape those ids take that the store holds nothing under;
//! * `IfMatch` is "The current version (ETag value) of the connection function", checked
//!   against the version of the STAGE being tested: a header that is no version token at all
//!   is missing or not valid (`InvalidIfMatchVersion`, HTTP 400) and a well-formed token that
//!   is not that stage's current one is a failed precondition (`PreconditionFailed`,
//!   HTTP 412);
//! * a connection object that is no JSON object describes no connection a function can be
//!   handed, so the request is refused as the invalid argument it carries (`InvalidArgument`,
//!   HTTP 400) and nothing runs;
//! * a test REPORTS, so it persists nothing: the connection function, its version tokens and
//!   its code stand exactly as they did before it.
//!
//! The table rows differ along everything the first rule generalises over — WHICH decision the
//! code takes (allow, deny, none), what it attaches to it (nothing, text it computed from the
//! connection), HOW it states it (on the connection in scope, from a handler it declared, from
//! inside a promise, as the result that handler returns), what else it did (changed the
//! connection, logged, raised, did not compile, never returned) and which connection object it
//! is handed — because the result is a property of the RUN rather than of any one script.

use ::serde_json::Value as Json;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_CUSTOM_LOG_DATA_BYTES, MAX_OUTPUT_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_lifecycle::{
    create_connection_function, describe_connection_function, member, Create,
};
// The publish call path, from the suite that owns the publish surface: one copy of it rather
// than a second here.
use crate::connection_function_publish::{
    awaited_publish, publish_connection_function, STATUS_UNASSOCIATED,
};
use crate::distribution_lifecycle::{call, emulator, Answer, Node, API_VERSION};
use crate::function_lifecycle::base64;

/// The two values the modelled `FunctionStage` enum admits (`smithy_query(query="shape",
/// shape="FunctionStage")`), spelled out here so a wrong constant in the crate cannot make
/// these assertions pass.
const STAGE_DEVELOPMENT: &str = "DEVELOPMENT";
const STAGE_LIVE: &str = "LIVE";

/// A version token that is well formed — `E` + 13 characters of the shape this service mints
/// — but that no connection function in a fresh emulator holds, so a precondition carrying
/// it is stale rather than malformed.
const UNHELD_VERSION_TOKEN: &str = "E1ABCDEFGHIJKL";

/// The document a result reports for a run that produced none: the custom log data it
/// attached, which is the empty string for a run that attached none, and no status at all — a
/// literal here rather than the crate's own constant, so a wrong constant in the crate cannot
/// make these assertions pass.
const EMPTY_OUTPUT_DOCUMENT: &str = r#"{"customLogData":""}"#;

/// A connection object a client submits: the connection a connection function decides about,
/// carrying the viewer and the TLS details of it. Its content is the CALLER's, so what a row
/// proves is that the script is handed exactly this document.
///
/// `pub(crate)` for the reason [`test_connection_function`] is.
pub(crate) const CONNECTION_OBJECT: &str = r#"{"version":"1.0",
     "context":{"distributionDomainName":"d111111abcdef8.cloudfront.net",
     "distributionId":"EDFDVBD6EXAMPLE","connectionId":"c-1"},
     "viewer":{"ip":"198.51.100.11","tls":{"version":"TLSv1.3",
     "cipher":"TLS_AES_128_GCM_SHA256","sni":"example.com"}}}"#;

/// A second connection object, differing in every value the rows below read off one, so no
/// assertion can pass on a document this suite only submitted once.
const OTHER_CONNECTION_OBJECT: &str = r#"{"version":"1.0",
     "context":{"distributionDomainName":"d222222abcdef8.cloudfront.net",
     "distributionId":"E2CDEFGHEXAMPLE","connectionId":"c-2"},
     "viewer":{"ip":"203.0.113.7","tls":{"version":"TLSv1.2",
     "cipher":"ECDHE-RSA-AES128-GCM-SHA256","sni":"shop.example.com"}}}"#;

// ---------------------------------------------------------------------------
// Calling the test
// ---------------------------------------------------------------------------

/// `POST /2020-05-31/connection-function/{Id}/test`, carrying the connection object as the
/// base64 blob member a restXml request puts it in, the stage when the request names one,
/// and `if_match` as the `If-Match` header the operation binds its required `IfMatch` member
/// to.
///
/// `pub(crate)` so a sibling suite that tests a connection function goes over this one wire
/// path rather than growing a copy of it.
pub(crate) async fn test_connection_function(
    router: &MultiServiceRouter,
    id: &str,
    stage: Option<&str>,
    connection_object: &[u8],
    if_match: &str,
) -> Answer {
    let stage_element = match stage {
        Some(stage) => format!("<Stage>{stage}</Stage>"),
        None => String::new(),
    };
    let body = format!(
        "<TestConnectionFunctionRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         {stage_element}<ConnectionObject>{}</ConnectionObject>\
         </TestConnectionFunctionRequest>",
        base64(connection_object)
    );
    call(
        router,
        "POST",
        &format!("/{API_VERSION}/connection-function/{id}/test"),
        Some(&body),
        Some(if_match),
    )
    .await
}

/// What one create handed back: the id it minted and the version token of the `DEVELOPMENT`
/// stage it stored, which is the version a test of that stage is checked against.
pub(crate) struct Created {
    pub(crate) id: String,
    pub(crate) etag: String,
}

/// Create the connection function `name` with `code` and answer what the create minted.
pub(crate) async fn create_one(router: &MultiServiceRouter, name: &str, code: &str) -> Created {
    let create = Create {
        case: "a connection function under test",
        name: name.to_string(),
        comment: "runs under test".to_string(),
        runtime: "cloudfront-js-2.0",
        code: code.as_bytes().to_vec(),
        associations: Vec::new(),
        tags: Vec::new(),
    };
    let answer = create_connection_function(router, &create.xml()).await;
    assert_eq!(
        answer.status, 201,
        "the create of {name} must answer HTTP 201, got {} with {}",
        answer.status, answer.raw
    );
    Created {
        id: member(answer.root(), "Id", create.case, &answer.raw),
        etag: answer.header("etag").to_string(),
    }
}

/// The text of one member of the `ConnectionFunctionTestResult` document, or `None` when it
/// carries none.
pub(crate) fn result_text<'a>(result: &'a Node, name: &str) -> Option<&'a str> {
    result.text_at(name)
}

/// The log lines the result reports, in the order they appear in it.
pub(crate) fn result_logs(result: &Node) -> Vec<String> {
    result
        .at("ConnectionFunctionExecutionLogs")
        .map(|logs| {
            logs.children
                .iter()
                .map(|line| line.text().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// `text` as JSON, or a panic naming the case: the output member carries a JSON document, so
/// it is compared as a document rather than as text.
fn json(text: &str, case: &str) -> Json {
    ::serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case}: expected JSON, got {text:?} ({error})"))
}

// ---------------------------------------------------------------------------
// The runs under test
// ---------------------------------------------------------------------------

/// One run: the code a connection function was stored with, the connection object it is
/// handed, and what the result must report.
struct Run {
    case: &'static str,
    code: &'static str,
    /// The connection object the request carries, as the JSON text a client submits.
    connection_object: &'static str,
    /// The decision the `ConnectionFunctionOutput` document must report — the connection
    /// status and the custom log data it was taken with — or `None` for a run that took none.
    decision: Option<(&'static str, &'static str)>,
    /// The log lines the result must report, in order.
    logs: Vec<&'static str>,
    /// A fragment the reported error message must contain, or `Some("")` for a run that must
    /// report SOME error message whose wording is the engine's own. `None` where the run must
    /// report no error at all.
    error: Option<&'static str>,
}

/// The two connection statuses a decision sets, spelled out here as literals so a wrong
/// constant in the crate cannot make these assertions pass.
const STATUS_ALLOWED: &str = "ALLOWED";
const STATUS_DENIED: &str = "DENIED";

/// The result document a run that decided reports: the status it set and the custom log data
/// it was taken with, and nothing of the connection it decided about.
fn reported(status: &str, custom_log_data: &str) -> String {
    ::serde_json::json!({
        "connectionStatus": status,
        "customLogData": custom_log_data,
    })
    .to_string()
}

/// Every rule below is asserted over these runs.
fn run_table() -> Vec<Run> {
    vec![
        Run {
            case: "a script that allows the connection it was handed",
            code: "connection.allow();\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_ALLOWED, "")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a script that denies the connection it was handed",
            code: "connection.deny();\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_DENIED, "")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a script that allows the other connection object",
            code: "connection.allow();\n",
            connection_object: OTHER_CONNECTION_OBJECT,
            decision: Some((STATUS_ALLOWED, "")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a script that allows with custom log data computed from the connection",
            code: "connection.allow('sni=' + connection.viewer.tls.sni);\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_ALLOWED, "sni=example.com")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a script that denies with custom log data read off the other connection",
            code: "connection.deny(connection.viewer.ip);\n",
            connection_object: OTHER_CONNECTION_OBJECT,
            decision: Some((STATUS_DENIED, "203.0.113.7")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a script that changes the connection before allowing it, which the result \
                   does not report",
            code: "connection.decided = { by: 'tls', value: connection.viewer.tls.version };\n\
                   connection.allow();\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_ALLOWED, "")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a script that computes over a loop, which the step budget leaves room for",
            code: "var total = 0;\n\
                   for (var index = 0; index < 10000; index++) { total += index; }\n\
                   connection.allow(String(total));\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_ALLOWED, "49995000")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a handler the code declared, which denies the connection it is handed",
            code: "function handler(connection) {\n\
                   \x20   connection.deny(Object.keys(connection).join(','));\n\
                   }\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_DENIED, "version,context,viewer")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a script that allows the connection from inside a promise",
            code: "Promise.resolve('TLSv1.3').then(function (version) {\n\
                   \x20   connection.allow(String(version === connection.viewer.tls.version));\n\
                   });\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_ALLOWED, "true")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "a handler that states its decision as the result it returns",
            code: "function handler(connection) {\n\
                   \x20   return { connectionStatus: 'DENIED', customLogData: 'from the result' };\n\
                   }\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_DENIED, "from the result")),
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "lines written through the console, in the order they were written",
            code: "console.log('ip', connection.viewer.ip);\n\
                   console.log(connection.viewer.tls);\n\
                   console.error('deciding');\n\
                   connection.allow();\n",
            connection_object: CONNECTION_OBJECT,
            decision: Some((STATUS_ALLOWED, "")),
            logs: vec![
                "ip 198.51.100.11",
                "{\"version\":\"TLSv1.3\",\"cipher\":\"TLS_AES_128_GCM_SHA256\",\
                 \"sni\":\"example.com\"}",
                "deciding",
            ],
            error: None,
        },
        Run {
            case: "a script that raises, after logging",
            code: "console.log('about to fail');\n\
                   throw new Error('no route for ' + connection.viewer.tls.sni);\n",
            connection_object: CONNECTION_OBJECT,
            decision: None,
            logs: vec!["about to fail"],
            error: Some("Error: no route for example.com"),
        },
        Run {
            case: "a script that decides nothing about the connection, which reports no \
                   decision",
            code: "var unused = connection.viewer.ip;\n",
            connection_object: CONNECTION_OBJECT,
            decision: None,
            logs: Vec::new(),
            error: None,
        },
        Run {
            case: "code that does not compile",
            code: "connection.allow(;\n",
            connection_object: CONNECTION_OBJECT,
            decision: None,
            logs: Vec::new(),
            error: Some("SyntaxError"),
        },
        Run {
            case: "a script that never returns, which a bound stops",
            code: "while (true) { }\n",
            connection_object: CONNECTION_OBJECT,
            decision: None,
            logs: Vec::new(),
            error: Some("stopped"),
        },
    ]
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// The result is what the stored code DID with the submitted connection object: the decision
/// it took, as the JSON document naming it; the lines it logged, in order; and the error
/// message of a run that failed, with no output beside it. Every result reports a compute
/// utilization that is a whole-number percentage of the allowed execution time, and the
/// summary of the stage that ran.
#[tokio::test]
async fn a_test_reports_what_the_stored_code_did_with_the_connection_object() {
    let router = emulator();

    for (index, run) in run_table().into_iter().enumerate() {
        let case = run.case;
        let name = format!("connection_run_{index}");
        let created = create_one(&router, &name, run.code).await;

        let answer = test_connection_function(
            &router,
            &created.id,
            None,
            run.connection_object.as_bytes(),
            &created.etag,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected HTTP 200 from the test, got {} with {}",
            answer.status, answer.raw
        );
        let result = answer.root();
        assert_eq!(
            result.name(),
            "ConnectionFunctionTestResult",
            "case {case}: expected the ConnectionFunctionTestResult payload, got {}",
            answer.raw
        );

        // "The connection function summary": the stage that ran, projected from the stored
        // record.
        assert_eq!(
            result.text_at("ConnectionFunctionSummary/Name"),
            Some(name.as_str()),
            "case {case}: expected the tested connection function's name in the summary, got {}",
            answer.raw
        );
        assert_eq!(
            result.text_at("ConnectionFunctionSummary/Id"),
            Some(created.id.as_str()),
            "case {case}: expected the Id the create minted in the summary, got {}",
            answer.raw
        );
        assert_eq!(
            result.text_at("ConnectionFunctionSummary/Stage"),
            Some(STAGE_DEVELOPMENT),
            "case {case}: expected the summary of the stage that ran, got {}",
            answer.raw
        );

        // "The connection function compute utilization" — a percentage of the allowed
        // execution time, so a whole number no greater than 100.
        let utilization = result_text(result, "ComputeUtilization").unwrap_or_else(|| {
            panic!(
                "case {case}: the result carries no ComputeUtilization: {}",
                answer.raw
            )
        });
        let utilization: u32 = utilization.parse().unwrap_or_else(|error| {
            panic!("case {case}: expected a whole-number percentage, got {utilization:?} ({error})")
        });
        assert!(
            utilization <= 100,
            "case {case}: expected a percentage of the allowed time, got {utilization}"
        );

        // Both halves of the run are reported on every result that is served at all: the
        // decision it took — the empty JSON object for a run that took none — and the
        // error message, which is the empty string for a run that reported none.
        let output = result_text(result, "ConnectionFunctionOutput").unwrap_or_else(|| {
            panic!(
                "case {case}: the result carries no ConnectionFunctionOutput: {}",
                answer.raw
            )
        });
        assert_eq!(
            json(output, case),
            json(
                &run.decision.map_or_else(
                    || EMPTY_OUTPUT_DOCUMENT.to_string(),
                    |(status, custom_log_data)| reported(status, custom_log_data)
                ),
                case
            ),
            "case {case}: expected the decision the run took, got {output}"
        );
        // The connection the test SUBMITTED is the input, so no member of it is reported
        // back: the document states the decision and nothing else.
        let submitted: Json = json(run.connection_object, case);
        let submitted = submitted
            .as_object()
            .expect("every row of this table submits a JSON connection object");
        let decided = json(output, case);
        let decided = decided
            .as_object()
            .expect("the reported output is a JSON object");
        for member in submitted.keys() {
            assert!(
                !decided.contains_key(member),
                "case {case}: the connection's own member {member:?} must not be reported \
                 back, got {output}"
            );
        }

        let message = result_text(result, "ConnectionFunctionErrorMessage").unwrap_or_else(|| {
            panic!(
                "case {case}: the result carries no ConnectionFunctionErrorMessage: {}",
                answer.raw
            )
        });
        match run.error {
            Some(fragment) => assert!(
                !message.is_empty() && message.contains(fragment),
                "case {case}: expected an error message carrying {fragment:?}, got {message:?}"
            ),
            None => assert_eq!(
                message, "",
                "case {case}: a run that reported no error reports the empty string, got \
                 {message:?}"
            ),
        }

        let logs = result_logs(result);
        assert_eq!(
            logs, run.logs,
            "case {case}: expected the lines the function logged, got {logs:?}"
        );
    }
}

/// The stage decides which stored record runs, and each stage is tested at its OWN version:
/// the `LIVE` stage of a connection function nothing published is not found, after a publish
/// it runs the copied code under the version token the copy carries, and the token of the
/// other stage is a failed precondition against it.
#[tokio::test]
async fn the_stage_the_request_names_decides_which_record_runs() {
    let router = emulator();
    let code = "connection.allow('ran');\n";
    let created = create_one(&router, "staged_connection_run", code).await;

    // The LIVE stage of a connection function nothing has published does not exist, so there
    // is no code to run there and no version to check against.
    let unpublished = test_connection_function(
        &router,
        &created.id,
        Some(STAGE_LIVE),
        CONNECTION_OBJECT.as_bytes(),
        &created.etag,
    )
    .await;
    assert_eq!(
        unpublished.status, 404,
        "the LIVE stage of an unpublished connection function must be not found, got {} with {}",
        unpublished.status, unpublished.raw
    );
    assert_eq!(
        unpublished.error_code(),
        "EntityNotFound",
        "expected EntityNotFound for an unpublished stage, got {}",
        unpublished.raw
    );

    let publish = publish_connection_function(&router, &created.id, &created.etag).await;
    assert_eq!(
        publish.status, 200,
        "the publish must answer HTTP 200, got {} with {}",
        publish.status, publish.raw
    );
    // The version of the stage the publish wrote, read back from the describe of it rather
    // than assumed — and read once the status the clock owes that publish has settled, so the
    // token belongs to the stage as it now stands.
    let live_etag = awaited_publish(
        &router,
        "the published stage",
        &created.id,
        STATUS_UNASSOCIATED,
    )
    .await
    .header("etag")
    .to_string();

    for (case, stage, if_match, expected_stage) in [
        (
            "no stage named",
            None,
            created.etag.clone(),
            STAGE_DEVELOPMENT,
        ),
        (
            "DEVELOPMENT named",
            Some(STAGE_DEVELOPMENT),
            created.etag.clone(),
            STAGE_DEVELOPMENT,
        ),
        (
            "LIVE named",
            Some(STAGE_LIVE),
            live_etag.clone(),
            STAGE_LIVE,
        ),
    ] {
        let answer = test_connection_function(
            &router,
            &created.id,
            stage,
            CONNECTION_OBJECT.as_bytes(),
            &if_match,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected HTTP 200 from the test, got {} with {}",
            answer.status, answer.raw
        );
        let reported_stage = answer
            .root()
            .text_at("ConnectionFunctionSummary/Stage")
            .unwrap_or_default();
        assert_eq!(
            reported_stage, expected_stage,
            "case {case}: expected the summary of the stage that ran, got {}",
            answer.raw
        );
        let output = result_text(answer.root(), "ConnectionFunctionOutput").unwrap_or_else(|| {
            panic!(
                "case {case}: the result carries no ConnectionFunctionOutput: {}",
                answer.raw
            )
        });
        let allowed = json(output, case);
        assert_eq!(
            allowed.pointer("/customLogData").and_then(Json::as_str),
            Some("ran"),
            "case {case}: expected the code of that stage to run, got {output}"
        );
    }

    // Each stage is checked against its own version token, so the other stage's token is a
    // well-formed token that is not the current one: a failed precondition.
    for (case, stage, if_match) in [
        (
            "the LIVE token against DEVELOPMENT",
            Some(STAGE_DEVELOPMENT),
            live_etag.clone(),
        ),
        (
            "the DEVELOPMENT token against LIVE",
            Some(STAGE_LIVE),
            created.etag.clone(),
        ),
    ] {
        let answer = test_connection_function(
            &router,
            &created.id,
            stage,
            CONNECTION_OBJECT.as_bytes(),
            &if_match,
        )
        .await;
        assert_eq!(
            answer.status, 412,
            "case {case}: expected HTTP 412, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "PreconditionFailed",
            "case {case}: expected PreconditionFailed, got {}",
            answer.raw
        );
    }
}

/// The operation addresses the resource by "The connection function ID" the create minted, so
/// an id of the shape those ids take that the store holds nothing under names no connection
/// function to test: HTTP 404 `EntityNotFound`. (A value outside that shape is no identifier
/// at all and is refused as an unreadable argument instead; the suite that owns that rule is
/// `path_parameter_refusal_class`.)
#[tokio::test]
async fn an_id_no_connection_function_answers_to_is_not_found() {
    let router = emulator();
    let name = "present_connection_function";
    let created = create_one(
        &router,
        name,
        "connection.allow();\n",
    )
    .await;

    let unknown = [
        ("an id of the minted shape nothing holds", {
            let mut other = created.id.clone();
            // Flip the last character of a real id to one it is NOT, so the value has the
            // shape this service mints and still names nothing. The replacement is chosen
            // against the character it replaces, because a minted body is base62 and a real
            // id can itself end in the character a fixed flip would write — which would make
            // this case name the connection function that IS there.
            let last = other.pop().expect("a minted id carries a body");
            other.push(if last == '0' { '1' } else { '0' });
            other
        }),
        (
            "another id of the minted shape nothing holds",
            format!("cf_{}", "0".repeat(27)),
        ),
    ];

    for (case, id) in unknown {
        let answer = test_connection_function(
            &router,
            &id,
            None,
            CONNECTION_OBJECT.as_bytes(),
            &created.etag,
        )
        .await;
        assert_eq!(
            answer.status, 404,
            "case {case}: expected HTTP 404 testing {id:?}, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "EntityNotFound",
            "case {case}: expected EntityNotFound, got {}",
            answer.raw
        );
    }
}

/// The test only runs the version its caller read. A header carrying the current version
/// token of the stage addressed — bare, quoted as an HTTP entity tag, or quoted as a weak one
/// — runs; anything that is no version token at all is missing or not valid; a well-formed
/// token that belongs to another version is a failed precondition.
#[tokio::test]
async fn a_test_needs_the_current_version_of_the_stage_it_runs() {
    let router = emulator();
    let code = "connection.allow();\n";
    let created = create_one(&router, "precondition_connection_run", code).await;
    // A version token this service really minted that belongs to another connection function,
    // so one stale case is a token the store issued rather than a made-up string.
    let foreign = create_one(&router, "foreign_version_source", code).await;

    for (case, if_match, refusal) in [
        ("the current version, bare", created.etag.clone(), None),
        (
            "the current version, quoted as an entity tag",
            format!("\"{}\"", created.etag),
            None,
        ),
        (
            "the current version, quoted as a weak entity tag",
            format!("W/\"{}\"", created.etag),
            None,
        ),
        (
            "a header that is no version token at all",
            "not-a-version".to_string(),
            Some((400, "InvalidIfMatchVersion")),
        ),
        (
            "an empty header",
            String::new(),
            Some((400, "InvalidIfMatchVersion")),
        ),
        (
            "a token of the right shape in the wrong case",
            created.etag.to_lowercase(),
            Some((400, "InvalidIfMatchVersion")),
        ),
        (
            "a token whose body is too short",
            "E123".to_string(),
            Some((400, "InvalidIfMatchVersion")),
        ),
        (
            "a well-formed token no connection function holds",
            UNHELD_VERSION_TOKEN.to_string(),
            Some((412, "PreconditionFailed")),
        ),
        (
            "the version token of another connection function",
            foreign.etag.clone(),
            Some((412, "PreconditionFailed")),
        ),
    ] {
        let answer = test_connection_function(
            &router,
            &created.id,
            None,
            CONNECTION_OBJECT.as_bytes(),
            &if_match,
        )
        .await;
        match refusal {
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected the test to run, got {} with {}",
                    answer.status, answer.raw
                );
                assert!(
                    result_text(answer.root(), "ConnectionFunctionOutput").is_some(),
                    "case {case}: a test that ran reports the decision it took, got {}",
                    answer.raw
                );
            }
            Some((status, code)) => {
                assert_eq!(
                    answer.status, status,
                    "case {case}: expected HTTP {status}, got {} with {}",
                    answer.status, answer.raw
                );
                assert_eq!(
                    answer.error_code(),
                    code,
                    "case {case}: expected {code}, got {}",
                    answer.raw
                );
            }
        }
    }
}

/// "The connection object" is what the function is handed, so a payload that is no JSON
/// object describes no connection a function can be passed: the request carries an argument
/// that is not valid, which is refused as the modelled client error (`InvalidArgument`,
/// HTTP 400) with that refusal's fixed sentence, and nothing runs.
#[tokio::test]
async fn a_connection_object_that_is_no_json_object_is_refused() {
    let router = emulator();
    let created = create_one(
        &router,
        "connection_object_shape",
        "connection.allow();\n",
    )
    .await;

    for (case, object) in [
        ("no bytes at all", &b""[..]),
        ("text that is not JSON", &b"not a connection"[..]),
        ("a truncated document", &b"{\"connection\":"[..]),
        ("a JSON array", &b"[{\"connection\":{}}]"[..]),
        ("a JSON string", &b"\"connection\""[..]),
        ("a JSON number", &b"42"[..]),
        ("a JSON null", &b"null"[..]),
        ("bytes that are not UTF-8", &[0x00, 0xff, 0xfe][..]),
    ] {
        let answer =
            test_connection_function(&router, &created.id, None, object, &created.etag).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "InvalidArgument",
            "case {case}: expected InvalidArgument, got {}",
            answer.raw
        );
    }
}

/// A test REPORTS: it runs the code and persists nothing. The connection function's
/// configuration, its status and its version token stand exactly as they did before, so a
/// second test at the same version runs and answers the same way.
#[tokio::test]
async fn a_test_persists_nothing() {
    let router = emulator();
    let code = "connection.allow('stable');\n";
    let created = create_one(&router, "reported_only_connection", code).await;

    let before = describe_connection_function(&router, &created.id, None).await;

    let first = test_connection_function(
        &router,
        &created.id,
        None,
        CONNECTION_OBJECT.as_bytes(),
        &created.etag,
    )
    .await;
    assert_eq!(
        first.status, 200,
        "the first test must answer HTTP 200, got {} with {}",
        first.status, first.raw
    );
    let first_output = result_text(first.root(), "ConnectionFunctionOutput")
        .expect("the first test reports the decision the script took")
        .to_string();

    let after = describe_connection_function(&router, &created.id, None).await;
    assert_eq!(
        after.header("etag"),
        before.header("etag"),
        "a test must not mint a version: {}",
        after.raw
    );
    assert_eq!(
        after.raw, before.raw,
        "a test must leave the stored connection function exactly as it was"
    );
    // Nothing was published either: the LIVE stage is still not there.
    let live = describe_connection_function(&router, &created.id, Some(STAGE_LIVE)).await;
    assert_eq!(
        live.status, 404,
        "a test must publish nothing, got {} with {}",
        live.status, live.raw
    );

    // The version the first test used is therefore still the current one, and the second run
    // of the same code over the same connection object answers the same way.
    let second = test_connection_function(
        &router,
        &created.id,
        None,
        CONNECTION_OBJECT.as_bytes(),
        &created.etag,
    )
    .await;
    assert_eq!(
        second.status, 200,
        "the second test must answer HTTP 200, got {} with {}",
        second.status, second.raw
    );
    let second_output = result_text(second.root(), "ConnectionFunctionOutput")
        .expect("the second test reports the decision the script took")
        .to_string();
    assert_eq!(
        json(&second_output, "a repeated test"),
        json(&first_output, "a repeated test"),
        "the same code over the same connection object must answer the same value"
    );
}

/// One run cannot make an unbounded answer out of a small request: the custom log data a
/// decision carries is capped, so data far past that cap is TRUNCATED to it — the decision is
/// still taken and still reported, and the document served stays bounded however much the code
/// attached.
#[tokio::test]
async fn a_decision_past_the_custom_log_data_cap_is_truncated_to_it() {
    let router = emulator();
    let verbose = format!(
        "connection.allow('x'.repeat({}));\n",
        MAX_OUTPUT_BYTES + 1_000
    );
    let created = create_one(&router, "connection_output_ceiling", &verbose).await;

    let answer = test_connection_function(
        &router,
        &created.id,
        None,
        CONNECTION_OBJECT.as_bytes(),
        &created.etag,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "a run that attached too much is still a run, got {} with {}",
        answer.status, answer.raw
    );
    let message =
        result_text(answer.root(), "ConnectionFunctionErrorMessage").unwrap_or_default();
    assert_eq!(
        message, "",
        "attaching more than the cap is not a failure, got {message:?}"
    );
    let output = result_text(answer.root(), "ConnectionFunctionOutput").unwrap_or_default();
    let document = json(output, "a decision past the cap");
    assert_eq!(
        document.pointer("/connectionStatus").and_then(Json::as_str),
        Some(STATUS_ALLOWED),
        "the decision must stand, got {output}"
    );
    let logged = document
        .pointer("/customLogData")
        .and_then(Json::as_str)
        .unwrap_or_default();
    assert_eq!(
        logged.len(),
        MAX_CUSTOM_LOG_DATA_BYTES,
        "expected the attached data truncated to the {MAX_CUSTOM_LOG_DATA_BYTES} byte cap, got \
         {} bytes",
        logged.len()
    );
    assert!(
        output.len() < MAX_OUTPUT_BYTES,
        "expected a bounded document, got {} bytes",
        output.len()
    );
}
