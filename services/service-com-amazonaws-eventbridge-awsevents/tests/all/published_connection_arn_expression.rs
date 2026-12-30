// SPDX-License-Identifier: CC0-1.0

//! The expression a `@pattern` refusal of a CONNECTION's ARN quotes, end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real
//! `MultiServiceRouter`.
//!
//! The RULE asserted here: a constraint clause quotes the expression this service publishes
//! for the member's SHAPE, and for a resource ARN of this API that is the model's own text —
//! the whole-value `^`/`$` pair included. `ConnectionArn` is `@length 1..1600` with
//! `@pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:connection\/[\.\-_A-Za-z0-9]+\/[\-A-Za-z0-9]+$`
//! (`smithy_query(query="shape", shape="ConnectionArn")`), so a value that fails it is refused
//! `ValidationException` (HTTP 400) stating
//! `Member must satisfy regular expression pattern: ` followed by that text, anchors and all —
//! the same reading this API's event-bus-and-archive ARN is already published with. The pair is
//! part of the grammar a caller lifts out of the message: without it the quoted expression
//! accepts values this service refuses, which the leading- and trailing-garbage rows below are.
//!
//! What is published belongs to the SHAPE, so the rule holds for every member targeting it: the
//! rows are driven over all three inputs of this model that carry a `ConnectionArn` — the
//! api-destination listing's filter, the create's required member and the update's optional one
//! — and over a class of values rather than one recorded case (an ARN missing the connection's
//! id segment, one carrying an extra path segment, one of another service, a bare connection
//! name, and a well-formed ARN with one character of garbage at each end). A well-formed ARN is
//! asserted beside them, so the rule cannot pass by refusing everything.

use serde_json::{json, Value};

use crate::api_destination_update::{emulator, error_code, events, message};

/// The region the shared call helper signs for, so the ARNs below are composed here rather
/// than read from the implementation.
const REGION: &str = "us-west-2";

/// `ConnectionArn`'s own expression, as the model declares it
/// (`smithy_query(query="shape", shape="ConnectionArn")`) — written out here so a wrong
/// constant in the implementation cannot make a row pass.
const CONNECTION_ARN_PATTERN: &str =
    r"^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:connection\/[\.\-_A-Za-z0-9]+\/[\-A-Za-z0-9]+$";

/// The error code this service refuses a broken input constraint with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A well-formed connection ARN of this account and Region: the resource carries the
/// connection's name and then its unique id segment.
fn well_formed_connection_arn(name: &str, id: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:connection/{name}/{id}",
        engine::emulator_account_id()
    )
}

/// The whole message a request whose only fault is `connectionArn`'s expression must read:
/// the count, the value the request carried, the member path and the requirement — composed
/// here clause by clause.
fn expected_message(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'connectionArn' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {CONNECTION_ARN_PATTERN}"
    )
}

/// The three requests of this model that carry a `ConnectionArn`, each with every OTHER member
/// well formed, so the ARN is the request's only fault.
fn requests_carrying(connection_arn: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "ListApiDestinations",
            json!({ "ConnectionArn": connection_arn }),
        ),
        (
            "CreateApiDestination",
            json!({
                "Name": "published-expression",
                "ConnectionArn": connection_arn,
                "InvocationEndpoint": "https://api.example.com/events",
                "HttpMethod": "POST",
            }),
        ),
        (
            "UpdateApiDestination",
            json!({ "Name": "published-expression", "ConnectionArn": connection_arn }),
        ),
    ]
}

/// RULE: the clause quotes the model's expression verbatim, anchors included, for every member
/// targeting the shape and every way a value can fail it.
#[tokio::test]
async fn a_connection_arn_refusal_quotes_the_model_expression_with_its_anchors() {
    let router = emulator();
    let well_formed = well_formed_connection_arn("probe-connection", "0a99a773");
    // (case, the value the request carries) — every row is inside `@length 1..1600`, so the
    // expression is the only requirement it breaks.
    let rows: Vec<(&str, String)> = vec![
        (
            "an ARN missing the connection's id segment",
            format!(
                "arn:aws:events:{REGION}:{}:connection/probe-connection",
                engine::emulator_account_id()
            ),
        ),
        (
            "an ARN carrying an extra path segment",
            format!("{well_formed}/extra"),
        ),
        (
            "the ARN of another service's resource",
            format!(
                "arn:aws:sqs:{REGION}:{}:connection/probe-connection/0a99a773",
                engine::emulator_account_id()
            ),
        ),
        ("a bare connection name", "probe-connection".to_string()),
        (
            "a well-formed ARN with one character before it",
            format!("x{well_formed}"),
        ),
        (
            "a well-formed ARN with one character after it",
            format!("{well_formed}!"),
        ),
    ];

    for (case, value) in &rows {
        for (operation, body) in requests_carrying(value) {
            let (status, answered) = events(&router, operation, &body).await;
            let stated = message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, VALIDATION_EXCEPTION),
                "case {case:?} on {operation}: expected the constraint refusal, got \
                 {status} {answered}"
            );
            assert_eq!(
                stated,
                expected_message(value),
                "case {case:?} on {operation}: expected {:?}, got {stated:?}",
                expected_message(value)
            );
            // The two ends of the quoted expression are what the garbage rows turn on: a
            // caller that compiles it has to get the expression that REFUSES them.
            let quoted = stated
                .split("regular expression pattern: ")
                .nth(1)
                .unwrap_or_default();
            assert!(
                quoted.starts_with('^') && quoted.ends_with('$'),
                "case {case:?} on {operation}: expected the quoted expression to pin both ends \
                 of the value, got {quoted:?}"
            );
        }
    }
}

/// RULE, the accepted side: a well-formed connection ARN breaks no expression, so the listing
/// that filters on one answers it rather than refusing it.
#[tokio::test]
async fn a_well_formed_connection_arn_is_not_refused() {
    let router = emulator();
    // The id segment spans what the expression admits for it: digits, letters and a hyphen.
    for (case, name, id) in [
        ("a hex id", "probe-connection", "0a99a773"),
        ("an id carrying hyphens", "probe.connection_1", "a-b-c"),
        ("a one-character id", "p", "1"),
    ] {
        let arn = well_formed_connection_arn(name, id);
        let (status, answered) = events(
            &router,
            "ListApiDestinations",
            &json!({ "ConnectionArn": arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a well-formed connection ARN must be served, got {status} {answered}"
        );
        assert_eq!(
            answered["ApiDestinations"],
            json!([]),
            "case {case:?}: the account holds no destination on that connection, got {answered}"
        );
    }
}
