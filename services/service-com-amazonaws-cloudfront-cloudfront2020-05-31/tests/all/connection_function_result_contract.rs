// SPDX-License-Identifier: CC0-1.0

//! What a connection function's SIZE refusal states, and what a test of one REPORTS, end to
//! end over HTTP.
//!
//! Two rules, each asserted over a table that spans its class rather than the one request
//! that first showed the divergence:
//!
//! * a size-quota refusal of connection function code states the sentence of the error class
//!   it belongs to and nothing else: the whole text is FIXED, so neither the size submitted
//!   nor the size allowed appears in it — a client matching or displaying that sentence reads
//!   the same words whatever it submitted, and no internal bound leaks into a message that
//!   would contradict the modelled one (`ConnectionFunctionCode` -> `FunctionBlob`,
//!   `length 1..40960`). Asserted on BOTH operations that store code
//!   (`CreateConnectionFunction` and `UpdateConnectionFunction`), over sizes past the quota up
//!   to the largest the model admits;
//! * `TestConnectionFunction` reports the connection function's RESULT document: the DECISION
//!   the code took about the connection — the connection status it set and the custom log data
//!   it was taken with, those two members and nothing else — never the connection object the
//!   request submitted, which is the test's INPUT. A run that took no decision reports no
//!   result document at all.
//!
//! Why the second rule matters: a client reads the status to learn whether its function allows
//! the connection, so a document in any other vocabulary leaves every function test
//! uninterpretable.
//!
//! The decision rows differ along what that rule generalises over: WHICH decision is taken
//! (allow, deny, none), WHAT is attached to it (nothing, text the code wrote, text it computed
//! from the connection), HOW it is stated (in the code's own body, from the handler it
//! declared, from inside a promise, as the result that handler returned) and WHICH connection
//! object the function was handed.

use ::serde_json::Value as Json;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::MAX_CONNECTION_FUNCTION_CODE_BYTES;
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_lifecycle::{create_connection_function, member, Create};
use crate::connection_function_test_run::{create_one, result_text, test_connection_function};
use crate::connection_function_update::update_connection_function;
use crate::distribution_lifecycle::{emulator, Answer};

/// The modelled maximum of `ConnectionFunctionCode` (`FunctionBlob`, `length 1..40960`, from
/// `smithy_query(query="operation",operation="CreateConnectionFunction")`): the largest code a
/// request can carry at all, and still past the size this service accepts.
const MODELLED_CODE_MAXIMUM: usize = 40_960;

/// The sentence a size-quota refusal of connection function code states, spelled out here as a
/// literal so a wrong constant in the crate cannot make these assertions pass. Entirely fixed
/// text: no size, no name and no identifier is any part of it.
const CODE_TOO_LARGE_SENTENCE: &str =
    "Processing your request will cause you to exceed the maximum size allowed for connection \
     function code.";

/// The wire code, fault and status of the modelled refusal that carries it
/// (`smithy_query(query="shape",shape="EntitySizeLimitExceeded")`: `errorKind` client,
/// `httpError` 413).
const CODE_TOO_LARGE_CODE: &str = "EntitySizeLimitExceeded";
const CLIENT_FAULT: &str = "Sender";
const CODE_TOO_LARGE_STATUS: u16 = 413;

/// The two connection statuses a decision sets, as literals for the same reason.
const STATUS_ALLOWED: &str = "ALLOWED";
const STATUS_DENIED: &str = "DENIED";

/// The members a result document carries, and nothing besides.
const STATUS_MEMBER: &str = "connectionStatus";
const CUSTOM_LOG_DATA_MEMBER: &str = "customLogData";

/// The document a result reports for a run that took no decision: the custom log data it
/// attached — the empty string where it attached none — and no status at all.
const NO_DECISION_DOCUMENT: &str = r#"{"customLogData":""}"#;

/// A connection object a client submits, carrying the viewer of the connection a function
/// decides about.
const CONNECTION: &str = r#"{"clientIp":"192.0.2.44",
     "viewer":{"tls":{"version":"TLSv1.3","sni":"example.com"}}}"#;

/// A second one, differing in every value a row reads off one.
const OTHER_CONNECTION: &str = r#"{"clientIp":"203.0.113.9",
     "viewer":{"tls":{"version":"TLSv1.2","sni":"shop.example.com"}}}"#;

// ---------------------------------------------------------------------------
// The size refusal
// ---------------------------------------------------------------------------

/// WHICH operation stores the code a row submits: both of them do, so both refuse the same
/// way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    Create,
    Update,
}

/// A create of `name` carrying `code`, with no association and no tag.
fn creation(name: &str, code: Vec<u8>) -> Create {
    Create {
        case: "a connection function sized under test",
        name: name.to_string(),
        comment: "sized under test".to_string(),
        runtime: "cloudfront-js-2.0",
        code,
        associations: Vec::new(),
        tags: Vec::new(),
    }
}

/// Submit `size` bytes of code to `surface` and answer what it refused with.
async fn submit(router: &MultiServiceRouter, surface: Surface, size: usize) -> Answer {
    let name = format!("sized_{surface:?}_{size}");
    let code = vec![b'y'; size];
    match surface {
        Surface::Create => create_connection_function(router, &creation(&name, code).xml()).await,
        Surface::Update => {
            // An update needs a stored connection function to address, created with code
            // within the quota, and its current version token.
            let created = create_connection_function(router, &creation(&name, b"f".to_vec()).xml())
                .await;
            assert_eq!(
                created.status, 201,
                "the create of {name} must answer HTTP 201, got {} with {}",
                created.status, created.raw
            );
            let id = member(created.root(), "Id", "a connection function to update", &created.raw);
            let etag = created.header("etag").to_string();
            update_connection_function(router, &id, &creation(&name, code), &etag).await
        }
    }
}

/// Code past the size this service accepts is refused with the modelled
/// `EntitySizeLimitExceeded`, carrying that error class's FIXED sentence — on either operation
/// that stores code, and whatever size was submitted.
#[tokio::test]
async fn the_size_refusal_states_one_fixed_sentence() {
    let router = emulator();

    // The rows: the first size past the quota, and the largest size the model admits at all —
    // the widest a request can be while still reaching this refusal.
    for surface in [Surface::Create, Surface::Update] {
        for size in [
            MAX_CONNECTION_FUNCTION_CODE_BYTES + 1,
            MAX_CONNECTION_FUNCTION_CODE_BYTES * 2,
            MODELLED_CODE_MAXIMUM,
        ] {
            let case = format!("{surface:?} of {size} bytes");
            let answer = submit(&router, surface, size).await;
            assert_eq!(
                answer.status, CODE_TOO_LARGE_STATUS,
                "case {case}: expected HTTP {CODE_TOO_LARGE_STATUS}, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                CODE_TOO_LARGE_CODE,
                "case {case}: expected {CODE_TOO_LARGE_CODE}, got {}",
                answer.raw
            );
            let fault = answer.root().find_text("Type").unwrap_or_default();
            assert_eq!(
                fault, CLIENT_FAULT,
                "case {case}: expected the {CLIENT_FAULT} fault, got {fault:?} in {}",
                answer.raw
            );
            let message = answer.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message, CODE_TOO_LARGE_SENTENCE,
                "case {case}: expected the sentence {CODE_TOO_LARGE_SENTENCE:?}, got {message:?}"
            );
            // The whole sentence is fixed, so nothing of the request or of this emulator's own
            // bounds is interpolated into it: a digit in the message would be one of them.
            assert!(
                !message.chars().any(char::is_numeric),
                "case {case}: the sentence carries no size, got {message:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The result document
// ---------------------------------------------------------------------------

/// One run: the code the connection function was stored with, the connection it was handed,
/// and the decision the result must report.
struct Decided {
    case: &'static str,
    code: &'static str,
    connection: &'static str,
    /// The connection status and the custom log data the result document must carry, or `None`
    /// for a run that took no decision at all.
    decision: Option<(&'static str, &'static str)>,
}

/// Every row the result rule is asserted over.
fn decided_table() -> Vec<Decided> {
    vec![
        Decided {
            case: "code that allows the connection in its own body",
            code: "connection.allow();\n",
            connection: CONNECTION,
            decision: Some((STATUS_ALLOWED, "")),
        },
        Decided {
            case: "code that denies the connection in its own body",
            code: "connection.deny();\n",
            connection: CONNECTION,
            decision: Some((STATUS_DENIED, "")),
        },
        Decided {
            case: "code that allows the other connection object",
            code: "connection.allow();\n",
            connection: OTHER_CONNECTION,
            decision: Some((STATUS_ALLOWED, "")),
        },
        Decided {
            case: "code that attaches custom log data of its own to the decision",
            code: "connection.allow('seen by the probe');\n",
            connection: CONNECTION,
            decision: Some((STATUS_ALLOWED, "seen by the probe")),
        },
        Decided {
            case: "a handler that denies with custom log data computed from the connection",
            code: "function handler(connection) {\n\
                   \x20   connection.deny('tls=' + connection.viewer.tls.version);\n\
                   }\n",
            connection: OTHER_CONNECTION,
            decision: Some((STATUS_DENIED, "tls=TLSv1.2")),
        },
        Decided {
            case: "a handler that decides from inside a promise",
            code: "function handler(connection) {\n\
                   \x20   return Promise.resolve(connection.clientIp).then(function (ip) {\n\
                   \x20       connection.allow('ip=' + ip);\n\
                   \x20   });\n\
                   }\n",
            connection: CONNECTION,
            decision: Some((STATUS_ALLOWED, "ip=192.0.2.44")),
        },
        Decided {
            case: "a handler that states its decision as the result it returns",
            code: "function handler(connection) {\n\
                   \x20   return { connectionStatus: 'ALLOWED', customLogData: '' };\n\
                   }\n",
            connection: CONNECTION,
            decision: Some((STATUS_ALLOWED, "")),
        },
        Decided {
            case: "code that takes no decision about the connection at all",
            code: "var seen = connection.clientIp;\n",
            connection: CONNECTION,
            decision: None,
        },
    ]
}

/// What one row's run reported, kept so the rows can be compared against each other.
struct Reported {
    case: &'static str,
    connection: &'static str,
    /// The decision the row expected, as [`Decided::decision`] states it.
    decision: Option<(&'static str, &'static str)>,
    /// The output document the test answered with.
    output: String,
}

/// The output a test reports is the connection function's result document: the status of the
/// decision taken and the custom log data it was taken with, those two members and nothing
/// else — never a member of the connection the request submitted.
#[tokio::test]
async fn a_test_reports_the_connection_decision_document() {
    let router = emulator();
    let mut reported: Vec<Reported> = Vec::new();

    for (index, run) in decided_table().into_iter().enumerate() {
        let case = run.case;
        let created = create_one(&router, &format!("decided_{index}"), run.code).await;
        let answer = test_connection_function(
            &router,
            &created.id,
            None,
            run.connection.as_bytes(),
            &created.etag,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected HTTP 200 from the test, got {} with {}",
            answer.status, answer.raw
        );
        let output = result_text(answer.root(), "ConnectionFunctionOutput")
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the result carries no ConnectionFunctionOutput: {}",
                    answer.raw
                )
            })
            .to_string();

        let Some((status, custom_log_data)) = run.decision else {
            assert_eq!(
                output, NO_DECISION_DOCUMENT,
                "case {case}: a run that took no decision reports no result document, got \
                 {output}"
            );
            reported.push(Reported {
                case,
                connection: run.connection,
                decision: run.decision,
                output,
            });
            continue;
        };

        let document: Json = ::serde_json::from_str(&output).unwrap_or_else(|error| {
            panic!("case {case}: expected a JSON document, got {output:?} ({error})")
        });
        let document = document
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: expected a JSON object, got {output}"));
        assert_eq!(
            document.get(STATUS_MEMBER).and_then(Json::as_str),
            Some(status),
            "case {case}: expected the status {status:?}, got {output}"
        );
        assert_eq!(
            document.get(CUSTOM_LOG_DATA_MEMBER).and_then(Json::as_str),
            Some(custom_log_data),
            "case {case}: expected the custom log data {custom_log_data:?}, got {output}"
        );
        let members: Vec<&str> = document.keys().map(String::as_str).collect();
        assert_eq!(
            members,
            vec![STATUS_MEMBER, CUSTOM_LOG_DATA_MEMBER],
            "case {case}: the result document carries those two members alone, got {output}"
        );

        // The connection the request submitted is the INPUT, so none of its members comes
        // back in the result.
        let submitted: Json = ::serde_json::from_str(run.connection)
            .expect("every row of this table submits a JSON connection object");
        for name in submitted
            .as_object()
            .expect("every row submits a JSON object")
            .keys()
        {
            assert!(
                !document.contains_key(name),
                "case {case}: the connection's own member {name:?} must not be reported back, \
                 got {output}"
            );
        }

        // A run that reported a decision failed at nothing.
        let message = result_text(answer.root(), "ConnectionFunctionErrorMessage")
            .unwrap_or_default();
        assert_eq!(
            message, "",
            "case {case}: a run that decided reports no error message, got {message:?}"
        );
        reported.push(Reported {
            case,
            connection: run.connection,
            decision: run.decision,
            output,
        });
    }

    // The point of reporting the status: a run that ALLOWED and a run that DENIED the same
    // connection are told apart by it.
    for row in &reported {
        let Some((status, _)) = row.decision else {
            continue;
        };
        for other in &reported {
            let Some((other_status, _)) = other.decision else {
                continue;
            };
            if other_status == status || other.connection != row.connection {
                continue;
            }
            assert_ne!(
                row.output, other.output,
                "case {} against case {}: a run that decided {status:?} and one that decided \
                 {other_status:?} about the same connection must report different documents, \
                 both reported {}",
                row.case, other.case, row.output
            );
        }
    }
}
