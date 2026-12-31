// SPDX-License-Identifier: CC0-1.0

//! WHICH form of a member's `@pattern` a constraint refusal quotes — end to end over the
//! wire the service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! RULE: the `Member must satisfy regular expression pattern:` clause quotes the expression
//! the service PUBLISHES for the violated member's shape. One API publishes both forms —
//! the expression the model's whole-value `^`…`$` pair encloses for most shapes, and the
//! model's own text, anchors included, for `ClientRequestToken` — and which form a shape
//! takes cannot be read off the text, since the model spells both the same way. So it is
//! reference data about the shape (`crate::service`'s published-as-declared table), keyed by
//! the expression, and it therefore holds for every member targeting that shape, in whatever
//! operation carries it.
//!
//! The rows differ along what the rule generalises over: WHICH shape the member targets,
//! which operation carries it, and what the value gets wrong about the expression (a
//! character outside the class, one in the middle, one at either end).

use serde_json::{json, Value};

use crate::pipeline_lifecycle::Emulator;

/// `ClientRequestToken`'s modelled `@pattern`, quoted as the service publishes it: as the
/// model declares it, anchors included
/// (`smithy_query(query="shape", shape="ClientRequestToken")`: `length 1..128`, pattern
/// `^[a-zA-Z0-9-]+$`).
const CLIENT_REQUEST_TOKEN_PATTERN: &str = r"^[a-zA-Z0-9-]+$";

/// `PipelineName`'s modelled `@pattern`, quoted the other way — the expression the model's
/// pair encloses (`smithy_query(query="shape", shape="PipelineName")`: `length 1..100`,
/// pattern `^[A-Za-z0-9.@\-_]+$`).
const PIPELINE_NAME_PATTERN: &str = r"[A-Za-z0-9.@\-_]+";

/// `JobId`'s modelled `@pattern`, quoted the same way as the name's
/// (`smithy_query(query="shape", shape="JobId")`).
const JOB_ID_PATTERN: &str = r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";

/// A pipeline name every row that is not about the NAME carries, so the only clause such a
/// row earns is the one it is about.
const WELL_FORMED_NAME: &str = "demo";

/// The refusal one off-pattern value earns.
fn expected(member: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {pattern}"
    )
}

/// RULE (above): every member's clause quotes its own shape's published expression, and the
/// refusal states nothing of the value that was rejected.
#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_the_shape_is_published_with() {
    let emulator = Emulator::new();

    // (case, operation, request, member, the expression the clause quotes)
    let rows: [(&str, &str, Value, &str, &str); 8] = [
        (
            "a token holding an underscore",
            "StartPipelineExecution",
            json!({"name": WELL_FORMED_NAME, "clientRequestToken": "has_underscore"}),
            "clientRequestToken",
            CLIENT_REQUEST_TOKEN_PATTERN,
        ),
        (
            "a token holding a space",
            "StartPipelineExecution",
            json!({"name": WELL_FORMED_NAME, "clientRequestToken": "has space"}),
            "clientRequestToken",
            CLIENT_REQUEST_TOKEN_PATTERN,
        ),
        (
            "a token ending in a character outside the class",
            "StartPipelineExecution",
            json!({"name": WELL_FORMED_NAME, "clientRequestToken": "token/"}),
            "clientRequestToken",
            CLIENT_REQUEST_TOKEN_PATTERN,
        ),
        (
            "a pipeline name holding a space",
            "StartPipelineExecution",
            json!({"name": "not a name"}),
            "name",
            PIPELINE_NAME_PATTERN,
        ),
        (
            "a pipeline name holding a slash, on the read",
            "GetPipeline",
            json!({"name": "pipelines/demo"}),
            "name",
            PIPELINE_NAME_PATTERN,
        ),
        (
            "a pipeline name holding a colon, on the state read",
            "GetPipelineState",
            json!({"name": "demo:1"}),
            "name",
            PIPELINE_NAME_PATTERN,
        ),
        (
            "a job id that is not a UUID at all",
            "GetJobDetails",
            json!({"jobId": "not-a-job"}),
            "jobId",
            JOB_ID_PATTERN,
        ),
        (
            "a job id in upper case",
            "GetJobDetails",
            json!({"jobId": "11111111-2222-3333-4444-5555AAAABBBB"}),
            "jobId",
            JOB_ID_PATTERN,
        ),
    ];

    for (case, operation, request, member, pattern) in rows {
        let (status, code, message) = emulator.refusal(operation, &request).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", expected(member, pattern).as_str()),
            "case {case:?} on {operation}: unexpected refusal, got {status} {code} {message:?}"
        );
    }
}

/// RULE (above): the published form belongs to the SHAPE, so a value the expression admits
/// is not refused for it — whichever form that shape's clause would have quoted.
#[tokio::test]
async fn a_value_the_expression_admits_earns_no_pattern_clause() {
    let emulator = Emulator::new();

    // Each row is a value its member's expression admits, on a resource the account does
    // not hold: the call gets past the boundary, so what it is answered with is the state
    // of the account rather than a constraint clause.
    let rows: [(&str, &str, Value); 4] = [
        (
            "a token of letters, digits and hyphens",
            "StartPipelineExecution",
            json!({"name": WELL_FORMED_NAME, "clientRequestToken": "token-9-A"}),
        ),
        (
            "a name holding every admitted punctuation",
            "GetPipeline",
            json!({"name": "a.b@c-d_9"}),
        ),
        (
            "a lower-case job id",
            "GetJobDetails",
            json!({"jobId": "11111111-2222-3333-4444-5555aaaabbbb"}),
        ),
        (
            "a job id of digits only",
            "GetJobDetails",
            json!({"jobId": "11111111-2222-3333-4444-555566667777"}),
        ),
    ];

    for (case, operation, request) in rows {
        let (status, code, message) = emulator.refusal(operation, &request).await;
        assert!(
            code != "ValidationException",
            "case {case:?} on {operation}: an admitted value earns no constraint clause, got \
             {status} {code} {message:?}"
        );
    }
}
