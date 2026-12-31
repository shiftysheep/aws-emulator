// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service states an enum's value set in.
//!
//! The rule under test: a string member targeting an enum is refused, for a value outside that
//! enum, with `1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy
//! constraint: Member must satisfy enum value set: [<values>]` — and `<values>` is the service's
//! own fixed ordering for that ENUM, which is neither the model's declaration order nor a sort
//! of the values. The order is a property of the enum SHAPE rather than of the member a clause
//! names, so every member targeting one enum states it alike, whichever operation refused.
//!
//! The rows span what the rule generalises over: the enums this service states a recorded order
//! for (a logging configuration's two level filters and the storage mode a code location names),
//! the two members that target ONE of those enums — so the order is visibly the shape's and not
//! the member's — and an enum this service states no order for, which keeps the model's
//! declaration order because that is the only order there is evidence for.
//!
//! One MEMBER is the exception the rule is stated against: a refusal of a function's tracing
//! mode names a value set that is not the values that member admits at all, which is recorded
//! per member rather than per enum.

use serde_json::{json, Value};

use crate::function_url_data_plane::{control, given_function, router_on, Answer};

/// The error code the model declares for a request outside a modelled constraint, at HTTP 400.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A handler the created function would run; nothing here invokes one.
const HANDLER: &str = "def lambda_handler(event, context):\n    return {}\n";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The wire error code of an answer, with any `namespace#` prefix dropped.
fn error_code(answer: &Answer) -> String {
    let raw = answer
        .json()
        .get("__type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| answer.header("x-amzn-errortype"))
        .unwrap_or_else(|| answer.text());
    raw.rsplit('#').next().unwrap_or(&raw).to_string()
}

/// The `message` of an answer, under either casing the JSON envelopes use.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(|| answer.text(), str::to_string)
}

/// One request that names a value outside an enum: how the case reads, the call it makes, the
/// member path the clause names, the value it sends, and the value set the clause must state.
struct Row {
    /// How the case reads.
    case: &'static str,
    /// The method the call is made with.
    method: &'static str,
    /// The URI, below the service host.
    uri: &'static str,
    /// The body the call carries.
    body: fn() -> Value,
    /// The member path the clause is stated at.
    path: &'static str,
    /// The value the request sent, which the clause quotes.
    value: &'static str,
    /// The value set the clause states, in the order this service reports that enum in.
    value_set: &'static str,
}

/// RULE: the value set a clause states is the enum SHAPE's own reported order, whichever member
/// of whichever operation the clause names.
#[tokio::test]
async fn a_value_set_is_stated_in_the_order_this_service_reports_that_enum_in() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "enum-orders", HANDLER).await;

    let rows: &[Row] = &[
        Row {
            case: "a logging configuration's application log level",
            method: "POST",
            uri: "/2015-03-31/functions",
            body: || {
                json!({
                    "FunctionName": "application-log-level",
                    "Role": ROLE,
                    "Runtime": "python3.12",
                    "Handler": "lambda_function.lambda_handler",
                    "Code": { "ZipFile": "" },
                    "LoggingConfig": { "LogFormat": "JSON", "ApplicationLogLevel": "VERBOSE" },
                })
            },
            path: "loggingConfig.applicationLogLevel",
            value: "VERBOSE",
            value_set: "FATAL, TRACE, WARN, ERROR, INFO, DEBUG",
        },
        Row {
            case: "a logging configuration's system log level",
            method: "POST",
            uri: "/2015-03-31/functions",
            body: || {
                json!({
                    "FunctionName": "system-log-level",
                    "Role": ROLE,
                    "Runtime": "python3.12",
                    "Handler": "lambda_function.lambda_handler",
                    "Code": { "ZipFile": "" },
                    "LoggingConfig": { "LogFormat": "JSON", "SystemLogLevel": "TRACE" },
                })
            },
            path: "loggingConfig.systemLogLevel",
            value: "TRACE",
            value_set: "WARN, INFO, DEBUG",
        },
        Row {
            case: "the same application log level on the UPDATE of a configuration",
            method: "PUT",
            uri: "/2015-03-31/functions/enum-orders/configuration",
            body: || {
                json!({ "LoggingConfig": { "LogFormat": "JSON", "ApplicationLogLevel": "VERBOSE" } })
            },
            path: "loggingConfig.applicationLogLevel",
            value: "VERBOSE",
            value_set: "FATAL, TRACE, WARN, ERROR, INFO, DEBUG",
        },
        Row {
            case: "the storage mode a layer archive names",
            method: "POST",
            uri: "/2018-10-31/layers/enum-orders/versions",
            body: || {
                json!({
                    "Content": {
                        "S3Bucket": "archives",
                        "S3Key": "layer.zip",
                        "S3ObjectStorageMode": "MOVE",
                    },
                })
            },
            path: "content.s3ObjectStorageMode",
            value: "MOVE",
            value_set: "REFERENCE, COPY",
        },
        Row {
            case: "the storage mode a function's code names on the UPDATE of its code",
            method: "PUT",
            uri: "/2015-03-31/functions/enum-orders/code",
            body: || {
                json!({
                    "S3Bucket": "archives",
                    "S3Key": "package.zip",
                    "S3ObjectStorageMode": "MOVE",
                })
            },
            path: "s3ObjectStorageMode",
            value: "MOVE",
            value_set: "REFERENCE, COPY",
        },
        Row {
            case: "the tracing mode a function is configured with, the one member whose \
                   refusal names a set its own values do not make up",
            method: "POST",
            uri: "/2015-03-31/functions",
            body: || {
                json!({
                    "FunctionName": "tracing-mode",
                    "Role": ROLE,
                    "Runtime": "python3.12",
                    "Handler": "lambda_function.lambda_handler",
                    "Code": { "ZipFile": "" },
                    "TracingConfig": { "Mode": "Passthrough" },
                })
            },
            path: "tracingConfig.mode",
            value: "Passthrough",
            // The set this service was RECORDED naming at that member — neither mode of the
            // model's `TracingMode` enum, and nothing derivable from it.
            value_set: "event",
        },
    ];

    for row in rows {
        let answer = control(&router, row.method, row.uri, &(row.body)()).await;
        assert_eq!(
            (answer.status, error_code(&answer)),
            (400, VALIDATION_EXCEPTION.to_string()),
            "case {:?}: expected 400 {VALIDATION_EXCEPTION}, got {}",
            row.case,
            answer.summary()
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: \
             Member must satisfy enum value set: [{}]",
            row.value, row.path, row.value_set
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            message(&answer)
        );
    }
}
