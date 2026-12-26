// SPDX-License-Identifier: CC0-1.0

//! The window rule EVERY projected-metrics reader of this service shares, driven over the wire.
//!
//! The three projected-metrics operations — the Amazon EC2 instance, Amazon ECS service and
//! Amazon Aurora or RDS database ones — turn the same three request members into a series:
//! `period`, "the granularity, in seconds, of the projected metrics data points", and
//! `startTime` and `endTime`, "the timestamp of the first"/"the last projected metrics data
//! point to return". `crate::state::projected_metric_series` states that one rule once, so what
//! is asserted here is that the three readers apply it identically:
//!
//! * a granularity that is not a positive number of seconds names no series, including the
//!   member's own modelled default `0`;
//! * a window that does not run forwards names no series either;
//! * a window that would carry more than `crate::state::MAX_PROJECTED_METRIC_DATA_POINTS` data
//!   points at the requested granularity is refused, so no number a request carries can size a
//!   response — and the ceiling ITSELF is served, because the bound is on the response rather
//!   than on the request's shape;
//! * every other window is a series of one data point per period from `startTime` up to and
//!   INCLUDING `endTime`, so a window of whole periods ends ON `endTime`;
//! * and each refusal is the SAME sentence at all three readers, so a client reading two of them
//!   with one bad window reads one wording rather than a sentence per operation.
//!
//! Each case is driven at all three readers, over a TABLE spanning what the rule generalises
//! over — the sign of the granularity, the direction and length of the window, whether the
//! window divides into whole periods, and the data-point ceiling with the point either side of
//! it. The reported window is CLOSED at both ends, so a window of N whole periods is N + 1 data
//! points. The per-operation suites
//! (`tests/all/ec2_recommendation_projected_metrics.rs`,
//! `tests/all/ecs_service_recommendation_projected_metrics.rs`,
//! `tests/all/rds_database_recommendation_projected_metrics.rs`) pin what each reader PROJECTS
//! onto that series; this one pins the series.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what is asserted is what a
//! client sees.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::MAX_PROJECTED_METRIC_DATA_POINTS;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    analysed_instance_inventory, call, emulator_with_analysed_databases,
    emulator_with_analysed_services_and_engine, error_code, instance_arn, make_analysis_due,
    opt_in, ACCOUNT, REGION,
};

/// The first data point every window below asks for, in epoch seconds.
const WINDOW_START: i64 = 1_761_000_000;

/// How a reader's request names its resource and the window it asks about.
type BuildRequest = fn(i64, i64, i64) -> Value;

/// The instance the Amazon EC2 rows ask about: the first of the analysed inventory the harness
/// puts in Amazon EC2's own store, so this reader has a recommendation to project onto and its
/// answer carries the series itself.
fn analysed_instance() -> String {
    analysed_instance_inventory()
        .first()
        .map(|instance| instance.instance_id.clone())
        .expect("the harness inventory holds an analysed instance")
}

/// `GetEC2RecommendationProjectedMetrics` over one window.
fn ec2_request(period: i64, start: i64, end: i64) -> Value {
    json!({
        "instanceArn": instance_arn(&analysed_instance()),
        "stat": "Maximum",
        "period": period,
        "startTime": start,
        "endTime": end,
    })
}

/// `GetECSServiceRecommendationProjectedMetrics` over one window. The ARN is well formed and
/// names a service of this account and region, so what each row turns on is the window.
fn ecs_request(period: i64, start: i64, end: i64) -> Value {
    json!({
        "serviceArn": format!("arn:aws:ecs:{REGION}:{ACCOUNT}:service/window-rule/orders"),
        "stat": "Maximum",
        "period": period,
        "startTime": start,
        "endTime": end,
    })
}

/// `GetRDSDatabaseRecommendationProjectedMetrics` over one window, for an equally well-formed
/// DB instance ARN of this account and region.
fn rds_request(period: i64, start: i64, end: i64) -> Value {
    json!({
        "resourceArn": format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:window-rule"),
        "stat": "Maximum",
        "period": period,
        "startTime": start,
        "endTime": end,
    })
}

/// The sentence a granularity that is not a positive span of seconds is refused with, which
/// names the parameter and the value it carried.
fn not_a_positive_granularity(period: i64) -> String {
    format!(
        "The value supplied for parameter period is not valid: the granularity of the projected \
         metrics data points must be a positive number of seconds, not {period}."
    )
}

/// The sentence a window that does not run forwards is refused with.
const WINDOW_DOES_NOT_RUN_FORWARDS: &str =
    "The value supplied for parameter startTime is not valid: it must be earlier than endTime.";

/// The sentence a window carrying more data points than one response does is refused with: it
/// names the window, the granularity and the ceiling, because a coarser period or a shorter
/// window asks for a response this service can build.
fn past_the_data_point_ceiling(window_seconds: i64, period: i64) -> String {
    format!(
        "The value supplied for parameter period is not valid: a window of {window_seconds} \
         seconds at a granularity of {period} seconds covers more than \
         {MAX_PROJECTED_METRIC_DATA_POINTS} projected metrics data points; ask for a coarser \
         period or a shorter window."
    )
}

/// What the shared rule answers for one granularity and window.
enum Expected {
    /// The window is a series of this many data points, the first at `startTime`.
    Series(usize),
    /// The window is no series at all, and this is the sentence every reader refuses it with.
    Refused(String),
}

/// The timestamps of the first projected series an answer reports, or `None` where it reports
/// none — a reader whose resource this emulator holds no analysis of answers the empty list of
/// projections, which is a successful answer rather than a failure.
fn first_reported_series(response: &Value) -> Option<Vec<f64>> {
    response["recommendedOptionProjectedMetrics"]
        .as_array()?
        .iter()
        .filter_map(|option| option["projectedMetrics"].as_array())
        .flatten()
        .find_map(|metric| metric["timestamps"].as_array())
        .map(|timestamps| {
            timestamps
                .iter()
                .map(|at| at.as_f64().unwrap_or(f64::NAN))
                .collect()
        })
}

/// All three readers answer one window rule: the same windows are series at every one of them,
/// the same windows are no series at any of them, and a refused window is refused with one
/// sentence — the same bytes from all three.
#[tokio::test]
async fn every_projected_metrics_reader_answers_one_window_rule() {
    // Compute Optimizer beside the services the ECS reader's recommendation is computed over,
    // and beside Amazon RDS for the database reader; both opted in with the analysis their
    // enrollment started already due, by moving the stored enrollment instant back a span
    // rather than waiting for the clock to reach it.
    let (services, services_engine) = emulator_with_analysed_services_and_engine();
    opt_in(&services).await;
    make_analysis_due(&services_engine);
    let (databases, databases_engine) = emulator_with_analysed_databases();
    opt_in(&databases).await;
    make_analysis_due(&databases_engine);

    let readers: [(&str, &MultiServiceRouter, BuildRequest); 3] = [
        (
            "GetEC2RecommendationProjectedMetrics",
            &services,
            ec2_request,
        ),
        (
            "GetECSServiceRecommendationProjectedMetrics",
            &services,
            ecs_request,
        ),
        (
            "GetRDSDatabaseRecommendationProjectedMetrics",
            &databases,
            rds_request,
        ),
    ];

    // (case, the granularity in seconds, the window's length in seconds, what the rule answers)
    let ceiling = MAX_PROJECTED_METRIC_DATA_POINTS as i64;
    let rows: Vec<(&str, i64, i64, Expected)> = vec![
        (
            "the member's own modelled default granularity",
            0,
            3_600,
            Expected::Refused(not_a_positive_granularity(0)),
        ),
        (
            "a granularity of minus one second",
            -1,
            3_600,
            Expected::Refused(not_a_positive_granularity(-1)),
        ),
        (
            "the most negative granularity the member can carry",
            i64::from(i32::MIN),
            3_600,
            Expected::Refused(not_a_positive_granularity(i64::from(i32::MIN))),
        ),
        (
            "a window that ends where it starts",
            3_600,
            0,
            Expected::Refused(WINDOW_DOES_NOT_RUN_FORWARDS.to_string()),
        ),
        (
            "a window that runs backwards by one second",
            3_600,
            -1,
            Expected::Refused(WINDOW_DOES_NOT_RUN_FORWARDS.to_string()),
        ),
        (
            "a window that runs backwards by a day",
            3_600,
            -86_400,
            Expected::Refused(WINDOW_DOES_NOT_RUN_FORWARDS.to_string()),
        ),
        (
            "one data point past the ceiling",
            60,
            60 * ceiling,
            Expected::Refused(past_the_data_point_ceiling(60 * ceiling, 60)),
        ),
        (
            "one second-by-second data point past the ceiling",
            1,
            ceiling,
            Expected::Refused(past_the_data_point_ceiling(ceiling, 1)),
        ),
        ("the smallest granularity there is", 1, 10, Expected::Series(11)),
        (
            "one hour at an hourly granularity",
            3_600,
            3_600,
            Expected::Series(2),
        ),
        (
            "a window shorter than one period",
            600,
            599,
            Expected::Series(1),
        ),
        (
            "a window that is not whole periods",
            60,
            90,
            Expected::Series(2),
        ),
        (
            "an hour of five-minute points",
            300,
            3_600,
            Expected::Series(13),
        ),
        (
            "the ceiling itself",
            60,
            60 * (ceiling - 1),
            Expected::Series(MAX_PROJECTED_METRIC_DATA_POINTS),
        ),
    ];

    for (row, period, length, expected) in rows {
        // What each reader answered the row, so the three can be compared with each other as
        // well as with the rule.
        let mut answers: Vec<String> = Vec::new();
        for (operation, router, build) in readers {
            let case = format!("{operation} with {row}");
            let body = build(period, WINDOW_START, WINDOW_START + length);
            let (status, response) = call(router, operation, body.clone()).await;
            match &expected {
                Expected::Refused(sentence) => {
                    assert_eq!(
                        status, 400,
                        "case {case:?}: {body} names no series, so it must be refused with 400, \
                         got {status}: {response}"
                    );
                    assert_eq!(
                        error_code(&response),
                        "InvalidParameterValueException",
                        "case {case:?}: expected InvalidParameterValueException, got {response}"
                    );
                    let message = response["message"].as_str().unwrap_or_default();
                    assert_eq!(
                        message, sentence,
                        "case {case:?}: expected the sentence {sentence:?}, got {message:?}"
                    );
                    answers.push(message.to_string());
                }
                Expected::Series(points) => {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: {body} is a series, so it must be answered with 200, got \
                         {status}: {response}"
                    );
                    answers.push(status.to_string());
                    // The Amazon EC2 reader's instance is one the harness analysed, so its
                    // answer carries the series the rule built: one data point per period from
                    // `startTime` up to and including `endTime`.
                    if operation == "GetEC2RecommendationProjectedMetrics" {
                        let reported = first_reported_series(&response).unwrap_or_else(|| {
                            panic!("case {case:?}: expected a projected series, got {response}")
                        });
                        let wanted: Vec<f64> = (0..*points)
                            .map(|index| (WINDOW_START + period * index as i64) as f64)
                            .collect();
                        assert_eq!(
                            reported.len(),
                            *points,
                            "case {case:?}: expected {points} data points, got {reported:?}"
                        );
                        assert!(
                            reported
                                .iter()
                                .zip(&wanted)
                                .all(|(actual, at)| (actual - at).abs() < 1e-6),
                            "case {case:?}: expected a data point every {period}s from \
                             {WINDOW_START}, got {reported:?}"
                        );
                        assert!(
                            reported.last() <= Some(&((WINDOW_START + length) as f64)),
                            "case {case:?}: no data point falls past endTime, got {reported:?}"
                        );
                        assert!(
                            reported
                                .last()
                                .is_some_and(|last| last + period as f64
                                    > (WINDOW_START + length) as f64),
                            "case {case:?}: the series runs up to endTime, got {reported:?}"
                        );
                    }
                }
            }
        }
        assert!(
            answers.windows(2).all(|pair| pair[0] == pair[1]),
            "case {row:?}: every projected-metrics reader answers ONE window rule, got {answers:?}"
        );
    }
}
