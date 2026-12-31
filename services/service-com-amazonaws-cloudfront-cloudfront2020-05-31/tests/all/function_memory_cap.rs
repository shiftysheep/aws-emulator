// SPDX-License-Identifier: CC0-1.0

//! The MEMORY a function may hold, as a test reports it — end to end over HTTP, for both kinds
//! of function this service runs.
//!
//! **The rule.** A function runs under a published memory cap
//! (`state::function_runtime::FUNCTION_MEMORY_BYTES`), so a run that holds more than the cap is
//! TERMINATED rather than slowed: the result reports the runtime's memory stop — the fixed
//! sentence for the kind of function that could not be run, followed by the name of that stop —
//! and no output of its own, while a run that holds well under the cap runs normally and
//! reports what it produced. The cap is the runtime's, so it holds for a CloudFront function
//! and for a connection function alike, and the sentence names which of the two could not run.
//!
//! **Why it matters.** A function that is terminated in production must not pass here: a
//! developer tests a function to learn that it holds too much, and code that cannot run at the
//! edge has to fail its test.
//!
//! The rows differ along what the rule generalises over: HOW MUCH the run holds (well under the
//! cap, around half of it, past it, far past it), HOW it holds it (a string the code builds, a
//! buffer it allocates) and WHICH kind of function holds it.

use ::serde_json::Value as Json;

use crate::connection_function_test_run::{
    create_one as create_connection_function, result_text as connection_result_text,
    test_connection_function,
};
use crate::distribution_lifecycle::{emulator, Answer, Node};
use crate::function_lifecycle::{create_function, Create};
use crate::function_test_run::{test_function, VIEWER_REQUEST_EVENT};

/// The runtime the rows are stored against: the later of the two, which provides the buffer one
/// row allocates through.
const RUNTIME: &str = "cloudfront-js-2.0";

/// The FIXED sentence each kind of function states a failure of its run with, and the name of
/// the memory stop that follows it — all literals, so a wrong constant in the crate cannot make
/// these assertions pass.
const FUNCTION_FAILED_SENTENCE: &str =
    "The CloudFront function associated with the CloudFront distribution is invalid or could \
     not run. ";
const CONNECTION_FUNCTION_FAILED_SENTENCE: &str =
    "The Connection function associated with the CloudFront distribution is invalid or could \
     not run. ";
const MEMORY_ERROR: &str = "MemoryError";

/// The document each kind of result reports for a run that produced none: a FUNCTION's is the
/// event object with no members in it, a CONNECTION function's the custom log data it attached
/// — the empty string where it attached none — and no status, because no decision was taken.
const EMPTY_OUTPUT_DOCUMENT: &str = "{}";
const NO_DECISION_DOCUMENT: &str = r#"{"customLogData":""}"#;

/// How much a row holds, and whether the cap admits it.
struct Held {
    case: &'static str,
    /// The bytes the run holds, as the JavaScript expression that holds them: the code builds
    /// them itself, so what is bounded is the code's own allocation.
    bytes: usize,
    /// Whether the run holds the bytes as a BUFFER rather than as a string.
    buffered: bool,
    /// Whether the cap admits a run holding that much.
    admitted: bool,
}

/// Every amount the rule is asserted over: two well inside the cap, two past it, held as a
/// string and as a buffer.
fn held_table() -> Vec<Held> {
    vec![
        Held {
            case: "a quarter of a mebibyte, well inside the cap",
            bytes: 256 * 1024,
            buffered: false,
            admitted: true,
        },
        Held {
            case: "a mebibyte, inside the cap",
            bytes: 1024 * 1024,
            buffered: false,
            admitted: true,
        },
        Held {
            case: "a quarter of a mebibyte held as a buffer",
            bytes: 256 * 1024,
            buffered: true,
            admitted: true,
        },
        Held {
            case: "three mebibytes, past the cap",
            bytes: 3 * 1024 * 1024,
            buffered: false,
            admitted: false,
        },
        Held {
            case: "three mebibytes held as a buffer, past the cap",
            bytes: 3 * 1024 * 1024,
            buffered: true,
            admitted: false,
        },
    ]
}

/// The expression one row holds its bytes with.
fn holding(row: &Held) -> String {
    if row.buffered {
        format!("Buffer.alloc({})", row.bytes)
    } else {
        format!("'x'.repeat({})", row.bytes)
    }
}

/// RULE, on a CloudFront function: a run holding more than the cap reports the memory stop and
/// no event object; a run holding less reports what it held.
#[tokio::test]
async fn a_function_past_the_memory_cap_is_stopped() {
    let router = emulator();

    for (index, row) in held_table().into_iter().enumerate() {
        let case = row.case;
        let name = format!("memory_cap_{index}");
        // The run reports the SIZE it holds on the request it returns, so a run the cap
        // admitted is one that really held those bytes.
        let code = format!(
            "function handler(event) {{\n\
             \x20   var held = {};\n\
             \x20   var request = event.request;\n\
             \x20   request.headers['x-held-bytes'] = {{ value: String(held.length) }};\n\
             \x20   return request;\n\
             }}\n",
            holding(&row)
        );
        let create = Create {
            case: "a function whose memory is under test",
            name: name.clone(),
            comment: "runs under test".to_string(),
            runtime: RUNTIME,
            code: code.into_bytes(),
            associations: Vec::new(),
            tags: Vec::new(),
        };
        let created = create_function(&router, &create.xml()).await;
        assert_eq!(
            created.status, 201,
            "case {case}: the create must answer HTTP 201, got {} with {}",
            created.status, created.raw
        );
        let etag = created.header("etag").to_string();
        let answer = test_function(
            &router,
            &name,
            None,
            VIEWER_REQUEST_EVENT.as_bytes(),
            &etag,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: a run is answered HTTP 200, got {} with {}",
            answer.status, answer.raw
        );
        let error = member(answer.root(), "FunctionErrorMessage", case, &answer);
        let output = member(answer.root(), "FunctionOutput", case, &answer);

        if row.admitted {
            assert_eq!(
                error, "",
                "case {case}: a run inside the cap failed at nothing, got {error:?}"
            );
            let document: Json = ::serde_json::from_str(&output).unwrap_or_else(|failure| {
                panic!("case {case}: expected the returned event object, got {output:?} ({failure})")
            });
            assert_eq!(
                document
                    .pointer("/request/headers/x-held-bytes/value")
                    .and_then(Json::as_str),
                Some(row.bytes.to_string().as_str()),
                "case {case}: expected the run to report the {} bytes it held, got {output}",
                row.bytes
            );
        } else {
            assert_eq!(
                error,
                format!("{FUNCTION_FAILED_SENTENCE}{MEMORY_ERROR}"),
                "case {case}: expected the memory stop, got {error:?}"
            );
            assert_eq!(
                output, EMPTY_OUTPUT_DOCUMENT,
                "case {case}: a run the cap stopped produced no event object, got {output:?}"
            );
        }
    }
}

/// RULE, on a CONNECTION function: the same cap, reported under the sentence that names a
/// connection function — so a run holding more than the cap takes no decision at all, and one
/// holding less decides about its connection as it would have anyway.
#[tokio::test]
async fn a_connection_function_past_the_memory_cap_is_stopped() {
    let router = emulator();
    // The connection the rows decide about, carrying the address the connection came from.
    let connection_object = r#"{"clientIp":"192.0.2.30"}"#;

    for (index, row) in held_table().into_iter().enumerate() {
        let case = row.case;
        let code = format!(
            "function connectionHandler(connection) {{\n\
             \x20   var held = {};\n\
             \x20   connection.logCustomData(String(held.length));\n\
             \x20   connection.allow();\n\
             }}\n",
            holding(&row)
        );
        let created =
            create_connection_function(&router, &format!("connection_memory_{index}"), &code).await;
        let answer = test_connection_function(
            &router,
            &created.id,
            None,
            connection_object.as_bytes(),
            &created.etag,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: a run is answered HTTP 200, got {} with {}",
            answer.status, answer.raw
        );
        let error = connection_result_text(answer.root(), "ConnectionFunctionErrorMessage")
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the result carries no ConnectionFunctionErrorMessage: {}",
                    answer.raw
                )
            })
            .to_string();
        let output = connection_result_text(answer.root(), "ConnectionFunctionOutput")
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the result carries no ConnectionFunctionOutput: {}",
                    answer.raw
                )
            })
            .to_string();

        if row.admitted {
            assert_eq!(
                error, "",
                "case {case}: a run inside the cap failed at nothing, got {error:?}"
            );
            let document: Json = ::serde_json::from_str(&output).unwrap_or_else(|failure| {
                panic!("case {case}: expected the decision document, got {output:?} ({failure})")
            });
            assert_eq!(
                document.pointer("/customLogData").and_then(Json::as_str),
                Some(row.bytes.to_string().as_str()),
                "case {case}: expected the run to report the {} bytes it held, got {output}",
                row.bytes
            );
        } else {
            assert_eq!(
                error,
                format!("{CONNECTION_FUNCTION_FAILED_SENTENCE}{MEMORY_ERROR}"),
                "case {case}: expected the memory stop, got {error:?}"
            );
            assert_eq!(
                output, NO_DECISION_DOCUMENT,
                "case {case}: a run the cap stopped took no decision, got {output:?}"
            );
        }
    }
}

/// One member of a `TestResult` document, or a panic naming the case.
fn member(result: &Node, name: &str, case: &str, answer: &Answer) -> String {
    result
        .text_at(name)
        .unwrap_or_else(|| panic!("case {case}: the result carries no {name}: {}", answer.raw))
        .to_string()
}
