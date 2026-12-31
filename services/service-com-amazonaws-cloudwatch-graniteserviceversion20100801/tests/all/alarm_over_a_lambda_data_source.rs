// SPDX-License-Identifier: CC0-1.0

//! An alarm whose `Metrics` array reads a Lambda DATA SOURCE is graded on what that connector
//! answered.
//!
//! Driven end to end over the wire through the real `MultiServiceRouter` with CloudWatch and AWS
//! Lambda on one engine, so what is asserted is what a client sees: the state
//! `DescribeAlarms` reports for an alarm whose series came from a RUNNING connector.
//!
//! The RULE asserted: "Use the `Metrics` parameter to create an alarm based on a metric math
//! expression" (`smithy_query(query="shape",shape="MetricDataQuery")`) — such an alarm is graded
//! on the value of the query that array returns, computed exactly as a `GetMetricData` request
//! over the same array is answered. An expression of that array may read a data source, so an
//! alarm over one is decided by the series its connector returns: it reaches `ALARM` while those
//! values stand against its threshold the way its comparison says, and stays `OK` while they do
//! not.
//!
//! The rows differ along what the rule generalises over: the values the connector answers
//! (above the threshold, below it) and the FOLD the array's expression reads the call through,
//! since "Any expression used in a `PutMetricAlarm` operation must return a single time series"
//! (`smithy_query(query="shape",shape="MetricDataQuery")`) and a data-source call answers an
//! array of them — so the state of each row follows from the connector's series and the alarm's
//! own comparison rather than from one recorded run. Both alarms are watched in the same
//! emulator, so a state is the alarm's own answer and not the store's.

use std::io::Write as _;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::harness::{until_state, Emulator};
use crate::lambda_alarm_actions::{emulator_with_lambda, lambda, monitoring, until_active};
use crate::metric_data_source_queries::grant_data_source;

/// The module and attribute the deployment package carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The role the created connector names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// The threshold every alarm of this suite is graded against.
const THRESHOLD: f64 = 50.0;

/// The granularity those alarms grade at, in seconds — the shortest regular period
/// (`PutMetricAlarmInput$Period`).
const PERIOD: f64 = 60.0;

/// The connector this suite deploys: it answers a series of ONE value, repeated on every slot of
/// the window the event handed it, so the whole of an alarm's evaluation range is covered
/// whatever instant the suite runs at. Which value it answers is the first argument the call
/// passed it.
const CONNECTOR_SOURCE: &str = r#"
def lambda_handler(event, context):
    request = event.get("GetMetricDataRequest") or {}
    arguments = request.get("Arguments") or []
    level = float(arguments[0]) if arguments else 0.0
    start = int(request.get("StartTime") or 0)
    end = int(request.get("EndTime") or 0)
    period = int(request.get("Period") or 60) or 60
    stamps = list(range(start, end, period))
    return {"MetricDataResults": [{
        "StatusCode": "Complete",
        "Label": "connector level",
        "Timestamps": stamps,
        "Values": [level for _ in stamps],
    }]}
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

/// Create the connector every alarm of this suite reads through.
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

/// One alarm over the data-source expression `expression`, graded above [`THRESHOLD`].
async fn put_alarm(emulator: &Emulator, name: &str, expression: &str) {
    monitoring(
        emulator,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Metrics": [{
                "Id": "source",
                "Expression": expression,
                "Period": PERIOD,
                "ReturnData": true,
            }],
            "EvaluationPeriods": 1,
            "Threshold": THRESHOLD,
            "ComparisonOperator": "GreaterThanThreshold",
        }),
    )
    .await;
}

/// One row: what the connector answers for this alarm, which fold its array reads the call
/// through, and the state the alarm's own comparison then puts it in.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The value the connector answers on every slot of the window.
    level: f64,
    /// The function the array's expression folds the call's array of series with.
    fold: &'static str,
    /// The state the alarm must reach and report.
    state: &'static str,
}

/// The rows: a breaching source, its healthy twin, and a breaching source read through another
/// fold — so the rule holds over the values the connector answers and over the form the
/// expression reads them through.
const ROWS: &[Row] = &[
    Row {
        case: "a source answering above the threshold",
        name: "lambda-source-breaching",
        level: 90.0,
        fold: "SUM",
        state: "ALARM",
    },
    Row {
        case: "a source answering below the threshold",
        name: "lambda-source-healthy",
        level: 1.0,
        fold: "SUM",
        state: "OK",
    },
    Row {
        case: "a breaching source read through another fold",
        name: "lambda-source-folded",
        level: 70.0,
        fold: "AVG",
        state: "ALARM",
    },
];

/// RULE: an alarm over a `Metrics` array that reads a Lambda data source is graded on the series
/// that connector answered — it reaches `ALARM` while those values breach its threshold and
/// reports `OK` while they do not.
#[tokio::test]
async fn an_alarm_over_a_data_source_is_graded_on_what_its_connector_answered() {
    let emulator = emulator_with_lambda();
    let function = "alarm-source-connector";
    create_connector(&emulator, "the connector every alarm reads", function).await;
    grant_data_source(
        &emulator,
        "the connector every alarm reads",
        function,
        None,
    )
    .await;
    until_active(&emulator, "the connector every alarm reads", function).await;

    for row in ROWS {
        let expression = format!("{}(LAMBDA('{function}', '{}'))", row.fold, row.level);
        put_alarm(&emulator, row.name, &expression).await;
    }

    // Every alarm is watched for the state its own connector's series puts it in: a wait for the
    // CONDITION, so what is asserted is a state and never a span.
    for row in ROWS {
        let reached = until_state(&emulator, row.name, row.state).await;
        assert_eq!(
            reached, row.state,
            "case {:?}: expected the alarm {:?} to report {:?}, it reported {reached:?}",
            row.case, row.name, row.state
        );
    }

    // And the explanation names the evaluation that decided it, so the state rests on a grading
    // of the connector's series rather than on a write.
    for row in ROWS {
        let described = monitoring(
            &emulator,
            "DescribeAlarms",
            &json!({"AlarmNames": [row.name]}),
        )
        .await;
        let reason = described["MetricAlarms"][0]["StateReason"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            reason.contains("datapoint"),
            "case {:?}: expected the alarm {:?} to explain its state by the datapoints it \
             graded, got {reason:?} in {described}",
            row.case,
            row.name
        );
        let values = described["MetricAlarms"][0]["StateReasonData"]
            .as_str()
            .and_then(|data| ::serde_json::from_str::<Value>(data).ok())
            .unwrap_or(Value::Null);
        assert_eq!(
            values["recentDatapoints"],
            json!([row.level]),
            "case {:?}: expected the graded datapoint {:?}, got {values}",
            row.case,
            row.level
        );
    }
}
