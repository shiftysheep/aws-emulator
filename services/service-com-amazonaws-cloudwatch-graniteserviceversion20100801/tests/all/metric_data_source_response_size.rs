// SPDX-License-Identifier: CC0-1.0

//! What a `GetMetricData` result says when the Lambda DATA SOURCE a `LAMBDA()` call names answers
//! with MORE than one invocation may answer with.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what a client sees on the result of the query that
//! called the RUNNING connector.
//!
//! The RULE asserted: **a connector whose answer was past the response size one invocation carries
//! is reported as that, and every other failure of a connector keeps the generic account of a
//! function that returned no data** — the result carries the modelled `InternalError` status
//! ("`InternalError` indicates that an error occurred",
//! `smithy_query(query="shape",shape="MetricDataResult")`) with no time stamps and no values either
//! way, and exactly one message under the `Lambda` code, so a client can tell an oversized answer
//! (return less data) from an arbitrary connector failure (debug the function). "The maximum
//! payload size is 6 MB for synchronous invocations" is the invocation's own bound, and AWS Lambda
//! reports a run it stopped at that bound under its own error class, which is what this read
//! classifies on.
//!
//! The rows differ along the SIZE of the answer the connector returns — comfortably inside the
//! limit, and past it — and along whether the connector failed for another reason at all, which is
//! the account that must not change.

use serde_json::{json, Value};

use crate::lambda_alarm_actions::{emulator_with_lambda, until_active};
use crate::metric_data_source_queries::{
    base_time, create_connector, grant_data_source, messages_of, read, result_of, timestamps_of,
};

/// The `Code` every account CloudWatch itself adds about a connector's answer carries.
const NOTE_CODE: &str = "Lambda";

/// What a result says when the connector's answer was past the response size one invocation
/// carries.
const TOO_LARGE: &str = "The Lambda function returned a response that is too large";

/// What it says when the connector produced no answer this service could read at all.
const RETURNED_AN_ERROR: &str = "The Lambda function returned an error";

/// How many bytes of padding put a connector's answer past that bound: the invocation answers at
/// most six megabytes, so an answer this much larger than that is outside it whatever else the
/// connector returned beside the padding.
const PAST_THE_LIMIT: usize = 7_000_000;

/// How many leave it comfortably inside.
const INSIDE_THE_LIMIT: usize = 1_024;

/// The `(Code, Value)` pairs one result's `Messages` carry, in the order the response listed them.
fn pairs(messages: &[Value]) -> Vec<(String, String)> {
    messages
        .iter()
        .map(|message| {
            (
                message
                    .get("Code")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                message
                    .get("Value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: an answer past the response limit is reported as the oversized answer it is, and a
/// connector that failed for any other reason keeps the generic account.
#[tokio::test]
async fn an_answer_past_the_response_limit_is_reported_as_too_large() {
    let case = "a connector padding its answer";
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "response-size-connector";
    create_connector(&emulator, case, function).await;
    grant_data_source(&emulator, case, function, None).await;
    until_active(&emulator, case, function).await;

    // (case, the call the query carries, the status its result reports, the account it carries)
    let rows: [(&str, String, &str, Option<&str>); 3] = [
        (
            "an answer inside the response limit",
            format!("LAMBDA('{function}', 'pad', {INSIDE_THE_LIMIT})"),
            "Complete",
            None,
        ),
        (
            "an answer past the response limit",
            format!("LAMBDA('{function}', 'pad', {PAST_THE_LIMIT})"),
            "InternalError",
            Some(TOO_LARGE),
        ),
        (
            "a connector that failed for another reason",
            format!("LAMBDA('{function}', 'raise')"),
            "InternalError",
            Some(RETURNED_AN_ERROR),
        ),
    ];

    for (case, expression, expected_status, account) in rows {
        let (status, body) = read(
            &emulator,
            base,
            json!([{"Id": "src", "Expression": expression, "Period": 60}]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body}"
        );
        let (_label, found_status, values) = result_of(&body, "src");
        assert_eq!(
            found_status, expected_status,
            "case {case:?}: expected the status {expected_status:?}, got {found_status:?} in \
             {body}"
        );
        let found = pairs(&messages_of(&body, "src"));
        let Some(account) = account else {
            assert_eq!(
                values,
                vec![1.0, 2.0],
                "case {case:?}: expected the connector's own series, got {values:?} in {body}"
            );
            assert!(
                found.is_empty(),
                "case {case:?}: expected a served answer to carry no account, got {found:?}"
            );
            continue;
        };
        // A failed answer carries neither values nor time stamps: no data came back for the query.
        assert!(
            values.is_empty(),
            "case {case:?}: expected no values, got {values:?} in {body}"
        );
        let timestamps = timestamps_of(&body, "src");
        assert!(
            timestamps.is_empty(),
            "case {case:?}: expected no time stamps, got {timestamps:?} in {body}"
        );
        assert_eq!(
            found,
            vec![(NOTE_CODE.to_string(), account.to_string())],
            "case {case:?}: expected exactly the account {account:?}, got {found:?} in {body}"
        );
    }
}
