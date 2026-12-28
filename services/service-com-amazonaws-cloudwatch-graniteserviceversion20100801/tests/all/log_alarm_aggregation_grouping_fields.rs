// SPDX-License-Identifier: CC0-1.0

//! How many GROUPING FIELDS a log alarm's aggregation may be folded per.
//!
//! The rule asserted here: **the `BY` clause of a log alarm's `AggregationExpression` names at
//! most five grouping fields** — "The expression that defines how to aggregate query results into
//! one or more scalar values for alarm evaluation. For example, `count(*)` or `avg(latency) by
//! host | sort desc`." (`ScheduledQueryConfiguration$AggregationExpression`) — so an expression
//! grouping by more is refused with HTTP 400 under the request-validation class, naming the cap,
//! how many fields were found and the expression the request carried, and nothing is written:
//! neither a new alarm, nor the alarm an overwrite would have replaced.
//!
//! The rows differ along how many fields the clause names (from none to one past the cap), along
//! the aggregate the clause follows, along the case of the keyword and along whether the
//! expression carries a pipeline stage of its own — not along the name of an alarm or a field.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, described_alarm, error_code, error_message,
    log_alarm_request, ok, AlarmKind};

/// The error class a refused log-alarm write carries in the body of its answer.
const VALIDATION: &str = "ValidationException";

/// The most grouping fields the clause may name.
const MAX_GROUPING_FIELDS: usize = 5;

/// The fields the rows below group by, in the order a row takes them.
const FIELDS: [&str; 6] = ["region", "tier", "shard", "verb", "status", "zone"];

/// The refusal for an expression whose clause names `found` fields.
fn refusal(found: usize, expression: &str) -> String {
    format!(
        "Invalid aggregation expression: BY clause supports a maximum of {MAX_GROUPING_FIELDS} \
         grouping fields, found {found}. Expression: {expression}"
    )
}

/// `PutLogAlarm` for `name` with `expression` as its aggregation.
async fn put_log_alarm(
    router: &MultiServiceRouter,
    name: &str,
    expression: &str,
) -> (u16, Value) {
    let mut request = log_alarm_request(name);
    request["ScheduledQueryConfiguration"]["AggregationExpression"] = json!(expression);
    call(router, "PutLogAlarm", &request).await
}

#[tokio::test]
async fn an_aggregation_groups_by_no_more_fields_than_the_service_folds() {
    let router = build_router();

    // Every count from none up to one past the cap, in two forms of the expression: the keyword
    // in each case, and with and without a pipeline stage after the clause.
    let mut rows: Vec<(String, String, usize)> = Vec::new();
    for fields in 0..=FIELDS.len() {
        let clause = FIELDS[..fields].join(", ");
        for (form, expression) in [
            (
                "a lower-case keyword",
                if fields == 0 {
                    "count(*)".to_string()
                } else {
                    format!("count(*) by {clause}")
                },
            ),
            (
                "an upper-case keyword",
                if fields == 0 {
                    "avg(latency)".to_string()
                } else {
                    format!("avg(latency) BY {clause}")
                },
            ),
            (
                "a clause followed by another stage",
                if fields == 0 {
                    "count(*) | sort desc".to_string()
                } else {
                    format!("count(*) by {clause} | sort desc")
                },
            ),
        ] {
            rows.push((format!("{fields} fields, {form}"), expression, fields));
        }
    }

    for (index, (case, expression, fields)) in rows.iter().enumerate() {
        let name = format!("aggregation-{index}");
        let (status, body) = put_log_alarm(&router, &name, expression).await;
        let stored = described_alarm(&router, AlarmKind::Log, &name).await;
        if *fields <= MAX_GROUPING_FIELDS {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {expression:?} to be accepted, got {status} with {body}"
            );
            assert!(
                stored.is_some(),
                "case {case:?}: an accepted write must leave the alarm readable, got {stored:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION} for {expression:?}, got {status} with \
             {body}"
        );
        let expected = refusal(*fields, expression);
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            stored, None,
            "case {case:?}: a refused write must store no alarm, got {stored:?}"
        );
    }
}

#[tokio::test]
async fn an_overwrite_past_the_cap_leaves_the_alarm_it_would_have_replaced_alone() {
    let router = build_router();
    let name = "aggregation-overwrite";
    let kept = format!("count(*) by {}", FIELDS[..MAX_GROUPING_FIELDS].join(", "));

    let mut request = log_alarm_request(name);
    request["ScheduledQueryConfiguration"]["AggregationExpression"] = json!(kept);
    ok(&router, "PutLogAlarm", &request).await;

    let over = format!("count(*) by {}", FIELDS.join(", "));
    let (status, body) = put_log_alarm(&router, name, &over).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, VALIDATION),
        "an overwrite past the cap is refused, got {status} with {body}"
    );
    let message = error_message(&body);
    let expected = refusal(FIELDS.len(), &over);
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?}"
    );

    let stored = described_alarm(&router, AlarmKind::Log, name)
        .await
        .unwrap_or_default();
    let reported = stored
        .pointer("/ScheduledQueryConfiguration/AggregationExpression")
        .and_then(Value::as_str);
    assert_eq!(
        reported,
        Some(kept.as_str()),
        "a refused overwrite leaves the stored aggregation alone, got {stored}"
    );
}
