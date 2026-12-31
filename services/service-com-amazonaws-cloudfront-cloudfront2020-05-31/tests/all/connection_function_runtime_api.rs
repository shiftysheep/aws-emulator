// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION a connection function decides about, as its runtime hands it over — end to
//! end over HTTP.
//!
//! **The rules under test.**
//!
//! 1. A connection function's entry point is the connection handler its code declares, which the
//!    runtime CALLS with the connection it is deciding about: the code reads the connection's
//!    own members off that argument — the address the connection came from, as the request
//!    submitted it — so a function that judges connections reports a decision computed from
//!    what it was handed, and one that judges them differently reports a different decision for
//!    the same connection.
//! 2. The connection carries the two decisions a connection function may take, `allow()` and
//!    `deny()`, and `logCustomData()`, which attaches CUSTOM LOG DATA to the connection: the
//!    result document reports the status the decision set and the data attached by then, so a
//!    function that logs and then decides reports both.
//! 3. The custom log data a run may attach is capped
//!    (`state::function_runtime::MAX_CUSTOM_LOG_DATA_BYTES`): data past the cap is TRUNCATED
//!    rather than the run refused, so such a run still decides and still reports its decision.
//!
//! The rows differ along what the rules generalise over: WHICH connection is judged and which
//! way the function decides about it, WHERE the handler is declared (under the entry point's
//! name, beside helpers it calls), HOW MUCH data is attached (none, inside the cap, exactly the
//! cap, past it, far past it) and in how many calls it was attached.

use ::serde_json::Value as Json;
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_test_run::{create_one, result_text, test_connection_function};
use crate::distribution_lifecycle::emulator;

/// The two statuses a decision sets, as literals so a wrong constant in the crate cannot make
/// these assertions pass.
const STATUS_ALLOWED: &str = "ALLOWED";
const STATUS_DENIED: &str = "DENIED";

/// The cap on the custom log data one run may attach, as a literal for the same reason.
const CUSTOM_LOG_DATA_CAP: usize = 800;

/// The members of the result document, as JSON pointers.
const STATUS_AT: &str = "/connectionStatus";
const LOG_DATA_AT: &str = "/customLogData";

/// A connection function that judges the address a connection came from: it reads that address
/// off the connection it is handed, attaches it as custom log data, and denies the one network
/// it is written to refuse.
const JUDGING_CODE: &str = "function connectionHandler(connection) {\n\
     \x20   connection.logCustomData('ip=' + connection.clientIp);\n\
     \x20   if (connection.clientIp.indexOf('203.0.113.') === 0) {\n\
     \x20       connection.deny();\n\
     \x20       return;\n\
     \x20   }\n\
     \x20   connection.allow();\n\
     }\n";

/// The same judgement, declared beside the helper it calls — so the runtime calls the handler
/// the code NAMES rather than the only function it declared.
const JUDGING_WITH_HELPER_CODE: &str = "function refused(address) {\n\
     \x20   return address.indexOf('203.0.113.') === 0;\n\
     }\n\
     function connectionHandler(connection) {\n\
     \x20   connection.logCustomData('ip=' + connection.clientIp);\n\
     \x20   if (refused(connection.clientIp)) {\n\
     \x20       connection.deny();\n\
     \x20       return;\n\
     \x20   }\n\
     \x20   connection.allow();\n\
     }\n";

/// Run `code` over the connection object `connection_object` and answer the decision document
/// and the error message the result reported.
async fn decided(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    code: &str,
    connection_object: &str,
) -> (String, String) {
    let created = create_one(router, name, code).await;
    let answer = test_connection_function(
        router,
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
    let output = result_text(answer.root(), "ConnectionFunctionOutput")
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the result carries no ConnectionFunctionOutput: {}",
                answer.raw
            )
        })
        .to_string();
    let error = result_text(answer.root(), "ConnectionFunctionErrorMessage")
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the result carries no ConnectionFunctionErrorMessage: {}",
                answer.raw
            )
        })
        .to_string();
    (output, error)
}

/// `text` as JSON, or a panic naming the case.
fn json(text: &str, case: &str) -> Json {
    ::serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case}: expected JSON, got {text:?} ({error})"))
}

/// RULES 1 and 2: the connection handler the code declares is called with the connection, reads
/// the address it came from and decides about it — reporting that decision and the custom log
/// data it attached.
#[tokio::test]
async fn the_connection_handler_decides_from_the_connection_it_is_handed() {
    let router = emulator();

    // (the case, the code, the address the connection came from, the status it must be judged
    // with). The addresses are documentation ranges, one inside the network the code refuses
    // and two outside it.
    let rows: [(&str, &str, &str, &str); 5] = [
        (
            "an address the function allows",
            JUDGING_CODE,
            "192.0.2.30",
            STATUS_ALLOWED,
        ),
        (
            "another address the function allows",
            JUDGING_CODE,
            "198.51.100.11",
            STATUS_ALLOWED,
        ),
        (
            "an address the function denies",
            JUDGING_CODE,
            "203.0.113.7",
            STATUS_DENIED,
        ),
        (
            "an allowed address judged by a handler declared beside a helper",
            JUDGING_WITH_HELPER_CODE,
            "192.0.2.30",
            STATUS_ALLOWED,
        ),
        (
            "a denied address judged by a handler declared beside a helper",
            JUDGING_WITH_HELPER_CODE,
            "203.0.113.7",
            STATUS_DENIED,
        ),
    ];

    for (index, (case, code, address, status)) in rows.into_iter().enumerate() {
        let connection_object = format!("{{\"clientIp\":\"{address}\"}}");
        let (output, error) = decided(
            &router,
            case,
            &format!("judged_{index}"),
            code,
            &connection_object,
        )
        .await;
        assert_eq!(
            error, "",
            "case {case}: a run that decided failed at nothing, got {error:?}"
        );
        let document = json(&output, case);
        assert_eq!(
            document.pointer(STATUS_AT).and_then(Json::as_str),
            Some(status),
            "case {case}: expected the decision {status:?}, got {output}"
        );
        // The custom log data the code attached is the address it READ off the connection, so
        // the handler really was handed the connection the request carried.
        assert_eq!(
            document.pointer(LOG_DATA_AT).and_then(Json::as_str),
            Some(format!("ip={address}").as_str()),
            "case {case}: expected the address the code read, got {output}"
        );
    }
}

/// RULES 2 and 3: the custom log data reported is what `logCustomData()` attached, in the order
/// it was attached and up to the cap — data past the cap truncated, and the decision still
/// taken.
#[tokio::test]
async fn the_custom_log_data_is_attached_up_to_the_cap() {
    let router = emulator();

    // (the case, how many bytes the code attaches, how many the result must report). The sizes
    // sit either side of the cap, on it, and far past it.
    let rows: [(&str, usize, usize); 5] = [
        ("well inside the cap", 10, 10),
        ("one byte inside the cap", CUSTOM_LOG_DATA_CAP - 1, CUSTOM_LOG_DATA_CAP - 1),
        ("exactly the cap", CUSTOM_LOG_DATA_CAP, CUSTOM_LOG_DATA_CAP),
        ("one byte past the cap", CUSTOM_LOG_DATA_CAP + 1, CUSTOM_LOG_DATA_CAP),
        ("far past the cap", CUSTOM_LOG_DATA_CAP * 4, CUSTOM_LOG_DATA_CAP),
    ];

    for (index, (case, attached, reported)) in rows.into_iter().enumerate() {
        let code = format!(
            "function connectionHandler(connection) {{\n\
             \x20   connection.logCustomData('d'.repeat({attached}));\n\
             \x20   connection.allow();\n\
             }}\n"
        );
        let (output, error) = decided(
            &router,
            case,
            &format!("logged_{index}"),
            &code,
            r#"{"clientIp":"192.0.2.30"}"#,
        )
        .await;
        assert_eq!(
            error, "",
            "case {case}: attaching {attached} bytes raised nothing, got {error:?}"
        );
        let document = json(&output, case);
        assert_eq!(
            document.pointer(STATUS_AT).and_then(Json::as_str),
            Some(STATUS_ALLOWED),
            "case {case}: expected the decision to stand, got {output}"
        );
        let logged = document
            .pointer(LOG_DATA_AT)
            .and_then(Json::as_str)
            .unwrap_or_else(|| panic!("case {case}: the decision carries no log data: {output}"));
        assert_eq!(
            logged.len(),
            reported,
            "case {case}: expected {reported} of the {attached} bytes attached, got {}",
            logged.len()
        );
        assert_eq!(
            logged,
            "d".repeat(reported),
            "case {case}: expected the data the code attached, got {logged:?}"
        );
    }
}

/// RULE 2: each call attaches to the data already attached, so what is reported is everything
/// the run attached in the order it attached it — and a run that attached none reports the
/// empty string beside its decision.
#[tokio::test]
async fn every_attached_line_of_custom_log_data_is_reported() {
    let router = emulator();

    // (the case, the body of the handler, the data the result must report, the status).
    let rows: [(&str, &str, &str, &str); 3] = [
        (
            "three calls before the decision",
            "\x20   connection.logCustomData('one;');\n\
             \x20   connection.logCustomData('two;');\n\
             \x20   connection.logCustomData('three');\n\
             \x20   connection.allow();\n",
            "one;two;three",
            STATUS_ALLOWED,
        ),
        (
            "a call before a deny",
            "\x20   connection.logCustomData('refused');\n\
             \x20   connection.deny();\n",
            "refused",
            STATUS_DENIED,
        ),
        (
            "no call at all",
            "\x20   connection.allow();\n",
            "",
            STATUS_ALLOWED,
        ),
    ];

    for (index, (case, body, expected, status)) in rows.into_iter().enumerate() {
        let code = format!("function connectionHandler(connection) {{\n{body}}}\n");
        let (output, error) = decided(
            &router,
            case,
            &format!("attached_{index}"),
            &code,
            r#"{"clientIp":"192.0.2.30"}"#,
        )
        .await;
        assert_eq!(
            error, "",
            "case {case}: a run that decided failed at nothing, got {error:?}"
        );
        let document = json(&output, case);
        assert_eq!(
            document.pointer(STATUS_AT).and_then(Json::as_str),
            Some(status),
            "case {case}: expected the decision {status:?}, got {output}"
        );
        assert_eq!(
            document.pointer(LOG_DATA_AT).and_then(Json::as_str),
            Some(expected),
            "case {case}: expected the attached data {expected:?}, got {output}"
        );
    }
}
