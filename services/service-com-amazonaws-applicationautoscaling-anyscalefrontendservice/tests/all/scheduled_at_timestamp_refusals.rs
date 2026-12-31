// SPDX-License-Identifier: CC0-1.0

//! A `Schedule` is refused in the words of the PARSE that stopped on it.
//!
//! RULE: an expression that is not one of the three documented forms is refused with the grammar
//! those forms are stated as, while one that IS the one-shot `at(...)` form got its form right
//! and its TIMESTAMP wrong — so it is refused with the date-time parse: the text that could not
//! be read, and the position in that text the parse stopped at. Both are `ValidationException`
//! (HTTP 400), and neither stores an action.
//!
//! The forms are the model's own: "At expressions - `at(yyyy-mm-ddThh:mm:ss)`, Rate expressions -
//! `rate(value unit)`, Cron expressions - `cron(fields)`"
//! (`smithy_query(query="doc",shape="com.amazonaws.applicationautoscaling#PutScheduledActionRequest",member="Schedule")`).
//! The format names no zone, because the zone an `at` expression is read in is the action's own
//! `Timezone` — which is why a timestamp carrying a designator or an offset is text the format
//! does not declare.
//!
//! The rows span where in the timestamp the parse can stop: past the seconds (a Zulu designator,
//! a numeric offset), inside the text (a separator of the wrong character), at the point it runs
//! out (a timestamp without its seconds), and at the start (a body that is no timestamp at all) —
//! beside the forms the grammar refuses and the three the service serves.

use serde_json::json;

use super::emulator::{error_code, error_message, Emulator};

/// A scheduled action is served for every namespace; an ECS service carries every row.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The reading a one-shot schedule's timestamp is parsed by, as a refusal names it.
const AT_DATE_TIME_PARSE: &str = "Invalid schedule at DateTime expression";

/// The grammar an expression that is not one of the three forms is refused with, as the service
/// states it back.
const SYNTAX_DETAIL: &str = "Schedule expressions must have the following syntax: \
                             rate(<number>\\s?(minutes?|hours?|days?)), cron(<cron_expression>) \
                             or at(yyyy-MM-dd'T'HH:mm:ss).";

/// One schedule expression, and the detail its refusal carries.
///
/// `detail` is `None` for an expression the service serves.
type Row<'a> = (&'a str, &'a str, Option<&'a str>);

/// The catalog.
const ROWS: &[Row<'_>] = &[
    (
        "the one-shot form the model documents",
        "at(2035-06-15T04:30:00)",
        None,
    ),
    ("a rate expression", "rate(5 minutes)", None),
    ("a cron expression", "cron(30 9 ? * MON-FRI *)", None),
    (
        "a timestamp carrying a Zulu designator",
        "at(2035-06-15T04:30:00Z)",
        Some(
            "Invalid schedule at DateTime expression: Invalid format: \"2035-06-15T04:30:00Z\" is \
             malformed at \"Z\"",
        ),
    ),
    (
        "a timestamp carrying a numeric offset",
        "at(2035-06-15T04:30:00+02:00)",
        Some(
            "Invalid schedule at DateTime expression: Invalid format: \
             \"2035-06-15T04:30:00+02:00\" is malformed at \"+02:00\"",
        ),
    ),
    (
        "a space where the designator between the date and the time belongs",
        "at(2035-06-15 04:30:00)",
        Some(
            "Invalid schedule at DateTime expression: Invalid format: \"2035-06-15 04:30:00\" is \
             malformed at \" 04:30:00\"",
        ),
    ),
    (
        "a timestamp that stops before its seconds",
        "at(2035-06-15T04:30)",
        Some(
            "Invalid schedule at DateTime expression: Invalid format: \"2035-06-15T04:30\" is too \
             short",
        ),
    ),
    (
        "a body that is no timestamp at all",
        "at(tomorrow)",
        Some("Invalid schedule at DateTime expression: Invalid format: \"tomorrow\""),
    ),
    ("an expression of no documented form", "nightly", Some(SYNTAX_DETAIL)),
    ("a rate naming no unit", "rate(5)", Some(SYNTAX_DETAIL)),
];

#[tokio::test]
async fn a_schedule_is_refused_in_the_words_of_the_parse_that_stopped_on_it() {
    for (case, schedule, detail) in ROWS {
        let emulator = Emulator::empty();
        let target = emulator.given_target(DIMENSION, 1, 20).await;

        let mut request = target.clone();
        request["ScheduledActionName"] = json!("nightly");
        request["Schedule"] = json!(schedule);
        let (status, body) = emulator.call("PutScheduledAction", request).await;

        let Some(detail) = detail else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {body:?}"
            );
            let (status, listed) = emulator
                .call("DescribeScheduledActions", target.clone())
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DescribeScheduledActions to answer 200, got {listed:?}"
            );
            assert_eq!(
                listed["ScheduledActions"][0]["Schedule"],
                json!(schedule),
                "case {case:?}: expected the served schedule to read back, got {listed:?}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the request to be refused as invalid input, got {body:?}"
        );
        let expected = format!("Invalid schedule expression. Details: {detail}");
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // A refused schedule names the parse that stopped on it and no other.
        assert_eq!(
            message.contains(AT_DATE_TIME_PARSE),
            detail.starts_with(AT_DATE_TIME_PARSE),
            "case {case:?}: expected exactly one of the two readings to be named, got {message:?}"
        );

        let (status, listed) = emulator
            .call("DescribeScheduledActions", target.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScheduledActions to answer 200, got {listed:?}"
        );
        assert_eq!(
            listed["ScheduledActions"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected a refused action to be stored nowhere, got {listed:?}"
        );
    }
}
