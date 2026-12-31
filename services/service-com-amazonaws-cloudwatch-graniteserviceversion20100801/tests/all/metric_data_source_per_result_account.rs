// SPDX-License-Identifier: CC0-1.0

//! What ONE `GetMetricData` result says about ITS OWN series when a Lambda DATA SOURCE answered
//! with several of them.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what a client sees: the status and the messages
//! each result of a multi-series data-source answer carries.
//!
//! The RULE asserted: "A `GetMetricData` call returns an array of `MetricDataResult` structures.
//! Each of these structures includes the data points for that metric, along with the timestamps
//! of those data points and other identifying information"
//! (`smithy_query(query="shape",shape="MetricDataResult")`) — `StatusCode` ("the status of the
//! returned data") and `Messages` ("a list of messages with additional information about the data
//! returned") are members of the RESULT, so the account a source gives of one of its results is
//! reported on the series that result carried and on no other. A connector that marks one of its
//! results partial marks only that one: that result carries the status, CloudWatch's own note
//! naming it and whatever the connector said beside it, while the series next to it stays
//! `Complete` and carries none of them.
//!
//! The rows differ along what the rule generalises over: how many of the connector's results
//! carry a status of their own (none, one of two, each of two with a different one), WHICH
//! position in the answer the marked result holds, and whether a result carries a message beside
//! its status — so the expected result of each row follows from the connector's own answer rather
//! than from one recorded run.

use std::io::Write as _;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::harness::Emulator;
use crate::lambda_alarm_actions::{emulator_with_lambda, lambda, until_active};
use crate::metric_data_source_queries::{base_time, grant_data_source, read};

/// The module and attribute the deployment package carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The role the created connector names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// The connector this suite deploys: it answers TWO results per call, laid out according to the
/// first argument the call passed it — each result's own `StatusCode` and `Messages` are what the
/// row is about, and every result's points sit on the slots of the window it was handed so none
/// of them is dropped.
const CONNECTOR_SOURCE: &str = r#"
def lambda_handler(event, context):
    request = event.get("GetMetricDataRequest") or {}
    arguments = request.get("Arguments") or []
    mode = arguments[0] if arguments else "all-complete"
    start = int(request.get("StartTime") or 0)
    period = int(request.get("Period") or 60) or 60
    stamps = [start + index * period for index in range(2)]
    first = {
        "Label": "shard-a",
        "Timestamps": stamps,
        "Values": [1.0, 2.0],
    }
    second = {
        "Label": "whole",
        "Timestamps": stamps,
        "Values": [10.0, 20.0],
    }
    if mode == "all-complete":
        first["StatusCode"] = "Complete"
        second["StatusCode"] = "Complete"
    elif mode == "first-partial":
        first["StatusCode"] = "PartialData"
        first["Messages"] = [{"Code": "Sharded", "Value": "backend shard offline"}]
        second["StatusCode"] = "Complete"
    elif mode == "second-partial":
        first["StatusCode"] = "Complete"
        second["StatusCode"] = "PartialData"
        second["Messages"] = [{"Code": "Sharded", "Value": "backend shard offline"}]
    elif mode == "each-its-own":
        first["StatusCode"] = "PartialData"
        first["Messages"] = [{"Code": "Sharded", "Value": "backend shard offline"}]
        second["StatusCode"] = "InternalError"
        second["Messages"] = [{"Code": "Store", "Value": "the store did not answer"}]
    elif mode == "marked-without-a-message":
        first["StatusCode"] = "PartialData"
        second["StatusCode"] = "Complete"
    elif mode == "one-series-off-grid":
        first["StatusCode"] = "Complete"
        first["Timestamps"] = stamps + [start + 1]
        first["Values"] = [1.0, 2.0, 9.9]
        second["StatusCode"] = "Complete"
    return {"MetricDataResults": [first, second]}
"#;

/// A .zip deployment package holding the connector as `lambda_function.py`, base64-encoded the
/// way `FunctionCode$ZipFile` carries one.
fn package() -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(CONNECTOR_SOURCE.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    base64::engine::general_purpose::STANDARD.encode(buffer.into_inner())
}

/// Create the connector every row reads through.
async fn create_connector(emulator: &Emulator, case: &str, name: &str) {
    let (status, created) = lambda(
        emulator,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 20,
            "Code": {"ZipFile": package()},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from Lambda CreateFunction, got {status} ({created})"
    );
}

/// Every result the answer carries for the query `id`, in the order the response listed them, as
/// `(label, status, values, messages)` — the whole of what one result says about its own series.
type Reported = (String, String, Vec<f64>, Vec<(String, String)>);

/// Read those results out of an answer.
fn results_for(body: &Value, id: &str) -> Vec<Reported> {
    body.get("MetricDataResults")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|result| result.get("Id").and_then(Value::as_str) == Some(id))
        .map(|result| {
            (
                result
                    .get("Label")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                result
                    .get("StatusCode")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                result
                    .get("Values")
                    .and_then(Value::as_array)
                    .map(|values| values.iter().filter_map(Value::as_f64).collect())
                    .unwrap_or_default(),
                result
                    .get("Messages")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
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
                    .collect(),
            )
        })
        .collect()
}

/// What one row expects of one result: its label, its status, and the messages it carries.
struct Expected {
    label: &'static str,
    status: &'static str,
    values: &'static [f64],
    messages: &'static [(&'static str, &'static str)],
}

/// One row: how the connector marks its two results, and what each result must then say.
struct Row {
    case: &'static str,
    mode: &'static str,
    expected: &'static [Expected],
}

/// The values the connector answers for each of its two results, in order.
const FIRST_VALUES: &[f64] = &[1.0, 2.0];
const SECOND_VALUES: &[f64] = &[10.0, 20.0];

/// What the connector says about a shard of its own that is offline.
const SHARD_MESSAGE: (&str, &str) = ("Sharded", "backend shard offline");

/// The note CloudWatch itself adds on a result the connector MARKED, naming the status it was
/// reported under — written as AWS words it rather than as the crate's own constant.
const PARTIAL_NOTE: (&str, &str) = ("Lambda", "The Lambda function returned StatusCode 'PartialData'");

/// The same note for a result the connector marked as a failure of its own.
const INTERNAL_NOTE: (&str, &str) = (
    "Lambda",
    "The Lambda function returned StatusCode 'InternalError'",
);

/// What a result says when the connector returned a point that is no datapoint of the series the
/// query asked for, written as AWS words it rather than as the crate's own constant.
const DROPPED_MESSAGE: (&str, &str) = (
    "Lambda",
    "One or more data points were dropped from the time series returned by the Lambda function \
     as outside valid request range",
);

/// The rows.
const ROWS: &[Row] = &[
    Row {
        case: "both results complete",
        mode: "all-complete",
        expected: &[
            Expected {
                label: "shard-a",
                status: "Complete",
                values: FIRST_VALUES,
                messages: &[],
            },
            Expected {
                label: "whole",
                status: "Complete",
                values: SECOND_VALUES,
                messages: &[],
            },
        ],
    },
    Row {
        // The answer a client notices: the FIRST result is partial and says why, and the series
        // beside it is whole — so neither the status nor the message of the one reaches the other.
        case: "the first of two results partial",
        mode: "first-partial",
        expected: &[
            Expected {
                label: "shard-a",
                status: "PartialData",
                values: FIRST_VALUES,
                messages: &[PARTIAL_NOTE, SHARD_MESSAGE],
            },
            Expected {
                label: "whole",
                status: "Complete",
                values: SECOND_VALUES,
                messages: &[],
            },
        ],
    },
    Row {
        // The same answer with the marked result in the OTHER position, so the rule is about the
        // result and not about where in the answer it sits.
        case: "the second of two results partial",
        mode: "second-partial",
        expected: &[
            Expected {
                label: "shard-a",
                status: "Complete",
                values: FIRST_VALUES,
                messages: &[],
            },
            Expected {
                label: "whole",
                status: "PartialData",
                values: SECOND_VALUES,
                messages: &[PARTIAL_NOTE, SHARD_MESSAGE],
            },
        ],
    },
    Row {
        // Each result carrying a status and a message of its OWN: every one of the modelled
        // statuses a connector may mark a result with is that result's
        // (`smithy_query(query="shape",shape="StatusCode")`).
        case: "each result marked with its own status and message",
        mode: "each-its-own",
        expected: &[
            Expected {
                label: "shard-a",
                status: "PartialData",
                values: FIRST_VALUES,
                messages: &[PARTIAL_NOTE, SHARD_MESSAGE],
            },
            Expected {
                label: "whole",
                status: "InternalError",
                values: SECOND_VALUES,
                messages: &[INTERNAL_NOTE, ("Store", "the store did not answer")],
            },
        ],
    },
    Row {
        // A status with no message beside it: the result still carries only its own status, and
        // neither result carries a message nothing reported.
        case: "a marked result with no message of its own",
        mode: "marked-without-a-message",
        expected: &[
            Expected {
                label: "shard-a",
                status: "PartialData",
                values: FIRST_VALUES,
                messages: &[PARTIAL_NOTE],
            },
            Expected {
                label: "whole",
                status: "Complete",
                values: SECOND_VALUES,
                messages: &[],
            },
        ],
    },
    Row {
        // The note CloudWatch itself adds is a result's own too: only the series that lost a
        // point says points were dropped, and the series beside it says nothing.
        case: "one of two series carrying a point off the grid",
        mode: "one-series-off-grid",
        expected: &[
            Expected {
                label: "shard-a",
                status: "Complete",
                values: FIRST_VALUES,
                messages: &[DROPPED_MESSAGE],
            },
            Expected {
                label: "whole",
                status: "Complete",
                values: SECOND_VALUES,
                messages: &[],
            },
        ],
    },
];

/// RULE: every `MetricDataResult` of a data source's answer keeps its own `StatusCode` and
/// `Messages` — the account of one result is never reported on another.
#[tokio::test]
async fn each_result_of_a_data_sources_answer_keeps_its_own_status_and_messages() {
    let emulator = emulator_with_lambda();
    let base = base_time();
    let function = "per-result-connector";
    create_connector(&emulator, "the connector every row reads", function).await;
    grant_data_source(&emulator, "the connector every row reads", function, None).await;
    until_active(&emulator, "the connector every row reads", function).await;

    for row in ROWS {
        let case = row.case;
        let (status, body) = read(
            &emulator,
            base,
            json!([{
                "Id": "feed",
                "Expression": format!("LAMBDA('{function}', '{}')", row.mode),
                "Period": 60,
                "ReturnData": true,
            }]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body}"
        );

        let found = results_for(&body, "feed");
        let expected: Vec<Reported> = row
            .expected
            .iter()
            .map(|one| {
                (
                    one.label.to_string(),
                    one.status.to_string(),
                    one.values.to_vec(),
                    one.messages
                        .iter()
                        .map(|(code, value)| ((*code).to_string(), (*value).to_string()))
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            found, expected,
            "case {case:?}: expected the results {expected:?}, got {found:?} in {body}"
        );
    }
}
