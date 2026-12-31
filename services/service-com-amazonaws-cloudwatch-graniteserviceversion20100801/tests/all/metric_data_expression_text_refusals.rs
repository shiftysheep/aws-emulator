// SPDX-License-Identifier: CC0-1.0

//! What `GetMetricData` REFUSES about the text of a metric math expression: a line break in it,
//! and a data-source call naming something that is no Lambda function.
//!
//! Driven over this service's own wire through the real `MultiServiceRouter`, so what is asserted
//! is what a client sees — the refusal, or the answered request — and no connector is needed: the
//! expression is read before anything is invoked for it.
//!
//! Two rules, both about the EXPRESSION as written:
//!
//! * a STRING LITERAL of a metric math expression is written on ONE LINE: a character that
//!   breaks the line is no character such a literal may carry, so an expression carrying one
//!   inside a quoted argument is refused as invalid syntax, under the envelope a refusal of one
//!   expression is stated in ("Error in expression '<Id>': <detail>"). Between two TOKENS such a
//!   character is whitespace like any other — which is how an expression is written across
//!   several lines — and horizontal whitespace separates tokens wherever it stands;
//! * `LAMBDA()` names the Lambda FUNCTION CloudWatch invokes for the query, so its first argument
//!   has to be a name that service takes for one — "arn:(aws[a-zA-Z-]*)?:lambda: …" with an
//!   optional version or alias qualifier, at most 256 characters
//!   (`Invoke`'s `FunctionName`, which targets `NamespacedFunctionName`). A value that is no such
//!   name, one carrying a wildcard where a qualifier goes among them, is one AWS Lambda refuses
//!   the invocation as malformed, and that refusal refuses the whole `GetMetricData` request in
//!   the words that service used, under the query that called it — exactly as a connector's own
//!   `Validation` error does.
//!
//! The rows differ along what each rule generalises over: WHICH break character and WHERE in the
//! expression it stands (inside a quoted data-source argument, inside another function's quoted
//! argument, between two tokens, where it is whitespace), and which FORM of function name the
//! call carries (a bare name, a qualified name, a partial and a full ARN, a wildcard qualifier, a
//! name with a character no function name admits, and the published length bound with one
//! character past it).

use serde_json::{json, Value};

use crate::harness::{build_router, call};
use crate::lambda_alarm_actions::emulator_with_lambda;
use crate::metric_data_source_queries::{base_time, read as source_read};

/// The `Id` the refused query carries, so the envelope a refusal names is read off the request.
const QUERY_ID: &str = "src";

/// The detail a refusal of an expression this service cannot read states.
const INVALID_SYNTAX: &str = "Invalid syntax";

/// The text a client reads off a refusal body.
fn message_of(body: &Value) -> String {
    ["message", "Message"]
        .iter()
        .find_map(|member| body.get(*member).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

/// One `GetMetricData` over the single expression `expression`, answering its status and body.
async fn read(router: &smithy_server_runtime::MultiServiceRouter, expression: &str) -> (u16, Value) {
    call(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [{
                "Id": QUERY_ID,
                "Expression": expression,
                "Period": 60,
                "ReturnData": true,
            }],
            "StartTime": 1_700_000_000.0,
            "EndTime": 1_700_000_120.0,
        }),
    )
    .await
}

/// RULE: a quoted string of a metric math expression is written on one LINE — a line-break
/// character inside one is invalid syntax, while between two tokens it is whitespace.
#[tokio::test]
async fn a_line_break_in_a_quoted_argument_is_invalid_syntax() {
    let router = build_router();
    // (case, the expression as written, whether the service refuses it)
    let rows: &[(&str, String, bool)] = &[
        (
            "a line feed inside a quoted data-source argument",
            "LAMBDA('echo', 'north\nsouth')".to_string(),
            true,
        ),
        (
            "a carriage return inside a quoted data-source argument",
            "LAMBDA('echo', 'north\rsouth')".to_string(),
            true,
        ),
        (
            "a carriage return and line feed inside a quoted argument",
            "LAMBDA('echo', 'north\r\nsouth')".to_string(),
            true,
        ),
        (
            "a line feed between two tokens of the call",
            "LAMBDA('echo',\n'south')".to_string(),
            false,
        ),
        (
            "a line feed inside another function's quoted argument",
            "SEARCH('{Custom/Orders,Shard} MetricName=\"Placed\n\"', 'Average', 60)".to_string(),
            true,
        ),
        (
            "a line separator inside a quoted argument",
            "LAMBDA('echo', 'north\u{2028}south')".to_string(),
            true,
        ),
        (
            "a paragraph separator inside a quoted argument",
            "LAMBDA('echo', 'north\u{2029}south')".to_string(),
            true,
        ),
        (
            "a form feed inside a quoted argument",
            "LAMBDA('echo', 'north\u{000C}south')".to_string(),
            true,
        ),
        (
            // Horizontal whitespace separates tokens of the same line, so neither a space nor a
            // tab breaks it.
            "a tab inside a quoted argument",
            "LAMBDA('echo', 'north\tsouth')".to_string(),
            false,
        ),
        (
            "a space between two tokens of the call",
            "LAMBDA('echo', 'south')".to_string(),
            false,
        ),
    ];

    for (case, expression, refused) in rows {
        let (status, body) = read(&router, expression).await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body}"
            );
            let expected = format!("Error in expression '{QUERY_ID}': {INVALID_SYNTAX}");
            let found = message_of(&body);
            assert_eq!(
                found, expected,
                "case {case:?}: expected the message {expected:?}, got {found:?} in {body}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the request to be answered, got {status} with {body}"
            );
        }
    }
}

/// A function name of the longest size the member admits — "length: min 1, max 256"
/// (`Invoke`'s `FunctionName`) — and one character past it.
fn name_of_length(length: usize) -> String {
    "a".repeat(length)
}

/// RULE: `LAMBDA()` names the Lambda function CloudWatch invokes for the query, so a first
/// argument AWS Lambda refuses as a function name refuses the whole request — in the words that
/// service refused the invocation with, under the query that called it.
#[tokio::test]
async fn a_data_source_call_names_a_lambda_function() {
    // AWS Lambda is mounted beside CloudWatch here, because the service that would run the
    // function is the one that says what is wrong with the name it was given.
    let emulator = emulator_with_lambda();
    let base = base_time();
    // (case, the name the call carries, whether the service refuses the call)
    let rows: &[(&str, String, bool)] = &[
        (
            "a wildcard qualifier",
            "tally:*".to_string(),
            true,
        ),
        (
            "a wildcard qualifier on a full ARN",
            "arn:aws:lambda:us-east-1:000000000000:function:tally:*".to_string(),
            true,
        ),
        ("a bare wildcard", "*".to_string(), true),
        (
            "a name carrying a space",
            "orders per minute".to_string(),
            true,
        ),
        ("a name carrying a path", "orders/minute".to_string(), true),
        (
            "a name one character past the published length",
            name_of_length(257),
            true,
        ),
        // The forms AWS Lambda's own member admits, each answered rather than refused.
        ("a bare name", "tally".to_string(), false),
        (
            "a name carrying a dot",
            "tally.orders".to_string(),
            false,
        ),
        ("an alias qualifier", "tally:PROD".to_string(), false),
        (
            "the published version qualifier",
            "tally:$LATEST".to_string(),
            false,
        ),
        (
            "a partial ARN",
            "000000000000:function:tally".to_string(),
            false,
        ),
        (
            "a full ARN",
            "arn:aws:lambda:us-east-1:000000000000:function:tally".to_string(),
            false,
        ),
        (
            "a name of the published length",
            name_of_length(256),
            false,
        ),
    ];

    for (case, name, refused) in rows {
        let (status, body) = source_read(
            &emulator,
            base,
            json!([{
                "Id": QUERY_ID,
                "Expression": format!("LAMBDA('{name}', 'series')"),
                "Period": 60,
                "ReturnData": true,
            }]),
        )
        .await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body}"
            );
            // The envelope is CloudWatch's — which query's expression was at fault — and the
            // detail inside it is AWS Lambda's own sentence about the value it was handed, so
            // the assertion is on the envelope and on the value being named, not on another
            // service's wording.
            let found = message_of(&body);
            let envelope = format!("Error in expression '{QUERY_ID}': ");
            assert!(
                found.starts_with(&envelope),
                "case {case:?}: expected a refusal of the query {QUERY_ID:?}, got {found:?} in \
                 {body}"
            );
            assert!(
                found.contains(name.as_str()),
                "case {case:?}: expected the refusal to name the value {name:?}, got {found:?}"
            );
        } else {
            // A call that IS a function name is answered: no function was created here, so what
            // the result then says about the connector is the refusal-result suite's own rule
            // (`crate::metric_data_source_refusal_result`).
            assert_eq!(
                status, 200,
                "case {case:?}: expected the request to be answered, got {status} with {body}"
            );
        }
    }
}
