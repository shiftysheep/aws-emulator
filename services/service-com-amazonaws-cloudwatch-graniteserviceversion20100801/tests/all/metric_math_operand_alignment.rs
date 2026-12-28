// SPDX-License-Identifier: CC0-1.0

//! How a metric-math expression over TWO series lines the two up, end to end over the wire.
//!
//! The rule under test: **a binary operator over two time series answers exactly the periods
//! BOTH operands cover — the closed span between an operand's first and last reported datapoint,
//! a series that reports nothing at all covering the whole window because it bounds nothing —
//! reading an operand that covers a period but reports no datapoint in it as 0 there, whichever
//! operator combines them. So two series that both report in the window answer their SHARED
//! periods, a hole between two reported periods is still answered with the absent side read as 0,
//! and a period whose two values leave the operator no finite number (a quotient or a remainder
//! whose divisor is that 0) carries no value either.**
//!
//! "A math expression can use the `Id` of the other metrics or queries to refer to those
//! metrics" (`smithy_query(query="doc",shape="MetricDataQuery",member="Expression")`) is how
//! each row's expression names the two series it combines, and every value below is read back
//! through `GetMetricData` over the datapoints `PutMetricData` wrote.
//!
//! The rows differ along what the rule generalises over: which operator combines the two series,
//! which operand starts reporting later or stops reporting earlier, where the gap sits (before a
//! series' first datapoint, inside it, after its last), how the two series overlap (fully,
//! partially, in one period only, in none at all, and against a series nothing was ever published
//! into), how many datapoints each carries, the `Period` the two are folded into, and whether the
//! expression scales the quotient or closes the hole with a `FILL`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, ok};

/// The namespace every series of this suite is published under.
const NAMESPACE: &str = "MyApp/OperandAlignment";

/// One minute, in the epoch seconds a published time stamp carries.
const MINUTE: f64 = 60.0;

/// The widest `Period` a row folds its datapoints into, and so the alignment the window every
/// row is read over is laid on.
const WIDEST_PERIOD: f64 = 300.0;

/// How close two computed values have to be to count as the same number.
const TOLERANCE: f64 = 1e-9;

/// The ids the three queries of every row carry.
const LEFT_ID: &str = "m1";
const RIGHT_ID: &str = "m2";
const EXPRESSION_ID: &str = "e1";

/// An instant half an hour in the past, aligned to the widest period a row reads at: recent
/// enough to sit inside every retention tier, and aligned so a row reading at 60 and one reading
/// at 300 lay their windows on the same instants.
fn base_time() -> f64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    (now / WIDEST_PERIOD).floor() * WIDEST_PERIOD - 30.0 * MINUTE
}

/// One row of the table: the two series it publishes, the expression over them, and the
/// `(offset from the base in seconds, value)` pairs the expression's result must carry.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The `(minute offset from the base, value)` datapoints of the left operand's series.
    left: &'static [(f64, f64)],
    /// The same for the right operand's series.
    right: &'static [(f64, f64)],
    /// The expression the returning query carries.
    expression: &'static str,
    /// The `Period` the two series are folded into and the expression is answered at.
    period: i64,
    /// The `(offset from the base in seconds, value)` pairs the expression must answer with.
    expected: &'static [(f64, f64)],
    /// What the expression's own instants are checked against, beside the row's expectation.
    instants: Instants,
}

/// What a row's expression answers, in terms of the two READ operands the same response reports.
enum Instants {
    /// Exactly the periods both read operands cover.
    SharedPeriods,
    /// Some of those periods: a covered bucket left the operator no finite number, which is a
    /// value no result can carry.
    WithinSharedPeriods,
    /// Nothing stated in terms of the read operands' spans: the expression's own operand is not a
    /// series the response reports, because a `FILL` widened its span to the whole window.
    PastThoseOfItsReadOperands,
}

/// The table: one row per way the rule's inputs differ.
const ROWS: &[Row] = &[
    Row {
        // The shape a 5xx error rate is derived in: the numerator starts reporting a minute after
        // the denominator does, so the earlier minute is outside the numerator's span and the
        // rate is answered only in the minute both report.
        case: "a scaled rate whose numerator starts reporting later",
        left: &[(1.0, 6.0)],
        right: &[(0.0, 1.0), (1.0, 8.0)],
        expression: "100 * m1 / m2",
        period: 60,
        expected: &[(MINUTE, 75.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // The other side of the same quotient: the denominator is the operand that starts later,
        // and the rate is the same single shared minute.
        case: "a scaled rate whose denominator starts reporting later",
        left: &[(0.0, 10.0), (1.0, 4.0)],
        right: &[(1.0, 8.0)],
        expression: "100 * m1 / m2",
        period: 60,
        expected: &[(MINUTE, 50.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // Where the two spans OVERLAP, the hole inside the overlap is read as 0: the numerator
        // covers the middle minute without reporting it, so the quotient of that minute is 0 and
        // the minute past the denominator's last report is answered by neither.
        case: "a bare quotient over partially overlapping series",
        left: &[(0.0, 10.0), (2.0, 4.0)],
        right: &[(0.0, 5.0), (1.0, 2.0)],
        expression: "m1 / m2",
        period: 60,
        expected: &[(0.0, 2.0), (MINUTE, 0.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // A product is bounded the same way a quotient is: the period past the right operand's
        // last report is outside the data the product is derived from.
        case: "a product over partially overlapping series",
        left: &[(0.0, 10.0), (2.0, 4.0)],
        right: &[(0.0, 3.0)],
        expression: "m1 * m2",
        period: 60,
        expected: &[(0.0, 30.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        case: "a remainder whose divisor starts reporting later",
        left: &[(0.0, 10.0), (1.0, 7.0)],
        right: &[(1.0, 4.0)],
        expression: "m1 % m2",
        period: 60,
        expected: &[(MINUTE, 3.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        case: "a power whose exponent starts reporting later",
        left: &[(0.0, 2.0), (1.0, 3.0)],
        right: &[(1.0, 4.0)],
        expression: "m1 ^ m2",
        period: 60,
        expected: &[(MINUTE, 81.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // Series whose spans do not meet share no period at all, so the expression answers
        // nothing: a client cannot tell a period with no traffic from one with no errors, so
        // neither period is reported as a number.
        case: "operands that overlap in no period",
        left: &[(0.0, 10.0)],
        right: &[(1.0, 5.0)],
        expression: "m1 / m2",
        period: 60,
        expected: &[],
        instants: Instants::SharedPeriods,
    },
    Row {
        // A series nothing was ever published into spans nothing and so bounds nothing: every
        // bucket the other operand reports divides by that series' 0, which is no finite value.
        case: "a quotient against a series nothing was published into",
        left: &[(0.0, 10.0), (1.0, 4.0)],
        right: &[],
        expression: "m1 / m2",
        period: 60,
        expected: &[],
        instants: Instants::WithinSharedPeriods,
    },
    Row {
        // The same unbounded operand under a PRODUCT, which leaves a finite number: every period
        // the other operand reports is answered, valued by the absent side's 0.
        case: "a product against a series nothing was published into",
        left: &[(0.0, 10.0), (1.0, 4.0)],
        right: &[],
        expression: "m1 * m2",
        period: 60,
        expected: &[(0.0, 0.0), (MINUTE, 0.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // And under a SUM, where it leaves the other operand's own series.
        case: "a sum against a series nothing was published into",
        left: &[(0.0, 10.0), (1.0, 4.0)],
        right: &[],
        expression: "m1 + m2",
        period: 60,
        expected: &[(0.0, 10.0), (MINUTE, 4.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // Fully overlapping series: nothing is read as 0 at all, so every period is answered from
        // the two values it holds.
        case: "a quotient over series that overlap in every period",
        left: &[(0.0, 10.0), (1.0, 20.0), (2.0, 9.0)],
        right: &[(0.0, 5.0), (1.0, 4.0), (2.0, 3.0)],
        expression: "m1 / m2",
        period: 60,
        expected: &[(0.0, 2.0), (MINUTE, 5.0), (2.0 * MINUTE, 3.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // A wider period folds several minutes into one window, and the rule holds over those
        // windows: the second window is the denominator's alone and past the numerator's last
        // report, so it is answered by neither.
        case: "a quotient read at a five-minute period",
        left: &[(0.0, 6.0), (1.0, 4.0)],
        right: &[(0.0, 4.0), (6.0, 2.0)],
        expression: "100 * m1 / m2",
        period: 300,
        expected: &[(0.0, 250.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // The recorded shape of a hole INSIDE one series, which the product values 0 and keeps,
        // so the result carries a bucket per shared period rather than a shortened series.
        case: "a product over a series with a hole between two reported periods",
        left: &[(0.0, 10.0), (1.0, 20.0), (2.0, 40.0)],
        right: &[(0.0, 1.0), (2.0, 3.0)],
        expression: "m1 * m2",
        period: 60,
        expected: &[(0.0, 10.0), (MINUTE, 0.0), (2.0 * MINUTE, 120.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // A hole several periods wide inside the overlap: every one of them is read as 0, so the
        // gap is closed rather than shortening the series.
        case: "a sum over a series with a two-period hole inside it",
        left: &[(0.0, 10.0), (1.0, 20.0), (2.0, 30.0), (3.0, 40.0)],
        right: &[(0.0, 1.0), (3.0, 4.0)],
        expression: "m1 + m2",
        period: 60,
        expected: &[
            (0.0, 11.0),
            (MINUTE, 20.0),
            (2.0 * MINUTE, 30.0),
            (3.0 * MINUTE, 44.0),
        ],
        instants: Instants::SharedPeriods,
    },
    Row {
        // A period NEITHER operand reported is answered by neither: over two series nothing was
        // ever published into there is no time stamp to answer at all.
        case: "two series nothing was published into",
        left: &[],
        right: &[],
        expression: "m1 + m2",
        period: 60,
        expected: &[],
        instants: Instants::SharedPeriods,
    },
    Row {
        // A sum is bounded the same way every other operator is, which is what makes the bound
        // the OPERANDS' rather than the operator's.
        case: "a sum over the same partially overlapping series",
        left: &[(0.0, 10.0), (2.0, 4.0)],
        right: &[(0.0, 3.0)],
        expression: "m1 + m2",
        period: 60,
        expected: &[(0.0, 13.0)],
        instants: Instants::SharedPeriods,
    },
    Row {
        // What a client writes to get the unshared period back: filling the sparse operand gives
        // it a datapoint in every period of the window, so its span is the whole window and the
        // rate is answered wherever the other operand reports.
        case: "a scaled rate whose late numerator is filled with a zero",
        left: &[(1.0, 6.0)],
        right: &[(0.0, 1.0), (1.0, 8.0)],
        expression: "100 * FILL(m1, 0) / m2",
        period: 60,
        expected: &[(0.0, 0.0), (MINUTE, 75.0)],
        instants: Instants::PastThoseOfItsReadOperands,
    },
];

/// Publish one row's series: one datum per `(minute offset, value)` pair, under the dimension
/// that keys this row's own series.
async fn publish(router: &MultiServiceRouter, metric: &str, base: f64, points: &[(f64, f64)]) {
    if points.is_empty() {
        return;
    }
    let data: Vec<Value> = points
        .iter()
        .map(|(minute, value)| {
            json!({
                "MetricName": metric,
                "Value": value,
                "Unit": "Count",
                "Timestamp": base + minute * MINUTE,
            })
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": data}),
    )
    .await;
}

/// The three queries one row reads: the two series it combines, each returning its own data, and
/// the expression over them.
fn queries(index: usize, row: &Row) -> Value {
    let read = |id: &str, metric: String| {
        json!({
            "Id": id,
            "ReturnData": true,
            "MetricStat": {
                "Metric": {"Namespace": NAMESPACE, "MetricName": metric},
                "Period": row.period,
                "Stat": "Sum",
            },
        })
    };
    json!([
        read(LEFT_ID, format!("Left{index}")),
        read(RIGHT_ID, format!("Right{index}")),
        {
            "Id": EXPRESSION_ID,
            "Expression": row.expression,
            "ReturnData": true,
            "Period": row.period,
        },
    ])
}

/// What one `GetMetricData` call answers for a row: each result's `(timestamps, values)` by `Id`,
/// oldest first.
async fn read_results(
    router: &MultiServiceRouter,
    index: usize,
    row: &Row,
    base: f64,
) -> BTreeMap<String, (Vec<f64>, Vec<f64>)> {
    let body = ok(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": queries(index, row),
            "StartTime": base,
            "EndTime": base + 15.0 * MINUTE,
            "ScanBy": "TimestampAscending",
        }),
    )
    .await;
    body.get("MetricDataResults")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|result| {
            let id = result.get("Id").and_then(Value::as_str)?.to_string();
            let numbers = |member: &str| -> Vec<f64> {
                result
                    .get(member)
                    .and_then(Value::as_array)
                    .map(|many| many.iter().filter_map(Value::as_f64).collect())
                    .unwrap_or_default()
            };
            Some((id, (numbers("Timestamps"), numbers("Values"))))
        })
        .collect()
}

/// The instants of one result, as offsets from `base`, in time order.
fn offsets(results: &BTreeMap<String, (Vec<f64>, Vec<f64>)>, id: &str, base: f64) -> Vec<f64> {
    let mut found: Vec<f64> = results
        .get(id)
        .map(|(timestamps, _)| timestamps.iter().map(|at| at - base).collect())
        .unwrap_or_default();
    found.sort_by(f64::total_cmp);
    found
}

/// Whether an operand whose reported instants are `reported` covers the period `at`: inside its
/// first-to-last span, where a series that reports nothing covers every period because it bounds
/// none.
fn covers(reported: &[f64], at: f64) -> bool {
    match (reported.first(), reported.last()) {
        (Some(first), Some(last)) => *first - TOLERANCE <= at && at <= *last + TOLERANCE,
        _ => true,
    }
}

#[tokio::test]
async fn a_two_series_expression_answers_the_periods_both_operands_cover() {
    let router = build_router();
    let base = base_time();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        publish(&router, &format!("Left{index}"), base, row.left).await;
        publish(&router, &format!("Right{index}"), base, row.right).await;

        let results = read_results(&router, index, row, base).await;
        let (timestamps, values) = results
            .get(EXPRESSION_ID)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no result for {EXPRESSION_ID}"));
        let answered: Vec<(f64, f64)> = timestamps
            .iter()
            .map(|at| at - base)
            .zip(values.iter().copied())
            .collect();

        assert_eq!(
            answered.len(),
            row.expected.len(),
            "case {case:?} ({}): expected {:?}, got {answered:?}",
            row.expression,
            row.expected
        );
        for ((offset, value), (wanted_offset, wanted)) in answered.iter().zip(row.expected) {
            assert!(
                (offset - wanted_offset).abs() < TOLERANCE && (value - wanted).abs() < TOLERANCE,
                "case {case:?} ({}): expected {:?}, got {answered:?}",
                row.expression,
                row.expected
            );
        }

        // The invariant a client that zips the result with its operands relies on, read off the
        // very same response: the expression answers only periods the two operands the response
        // reports both COVER — inside each one's own first-to-last reported span, a series that
        // reports nothing spanning (and so bounding) nothing.
        let left = offsets(&results, LEFT_ID, base);
        let right = offsets(&results, RIGHT_ID, base);
        let shared: Vec<f64> = {
            let mut all = left.clone();
            all.extend(right.iter().copied());
            all.sort_by(f64::total_cmp);
            all.dedup_by(|one, other| (*one - *other).abs() < TOLERANCE);
            all.retain(|at| covers(&left, *at) && covers(&right, *at));
            all
        };
        let reached = offsets(&results, EXPRESSION_ID, base);
        match row.instants {
            Instants::SharedPeriods => {
                assert_eq!(
                    reached.len(),
                    shared.len(),
                    "case {case:?} ({}): expected exactly the periods both operands cover \
                     ({shared:?}, from {left:?} and {right:?}), got {reached:?}",
                    row.expression
                );
                for (at, wanted) in reached.iter().zip(&shared) {
                    assert!(
                        (at - wanted).abs() < TOLERANCE,
                        "case {case:?} ({}): expected exactly the periods both operands cover \
                         ({shared:?}, from {left:?} and {right:?}), got {reached:?}",
                        row.expression
                    );
                }
            }
            Instants::WithinSharedPeriods => {
                // A covered bucket whose two values leave the operator no finite number carries
                // no datapoint, so the instants are some of the shared periods rather than all.
                for at in &reached {
                    assert!(
                        shared.iter().any(|other| (other - at).abs() < TOLERANCE),
                        "case {case:?} ({}): {at} is a period the operands do not share \
                         ({left:?} and {right:?}), got {reached:?}",
                        row.expression
                    );
                }
            }
            // The FILL row's own operand spans the window rather than the series the response
            // reports, so its instants are stated by the row's expectation alone (asserted
            // above) — which is exactly the period the unfilled operand does NOT share.
            Instants::PastThoseOfItsReadOperands => {
                assert!(
                    reached.len() > shared.len(),
                    "case {case:?} ({}): a filled operand spans the window, so the rate must \
                     reach past the periods the read operands share ({shared:?}), got {reached:?}",
                    row.expression
                );
            }
        }
    }
}
