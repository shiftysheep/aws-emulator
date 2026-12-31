// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the LEXICAL FORM a floating-point member of this service's
//! responses carries.
//!
//! The rule under test: a member the model declares as a `double` is written on this
//! service's XML wire as a decimal that always carries a fractional part — a whole value
//! reads `1.0`, never `1`. This model declares one floating-point shape, `Threshold`
//! (`smithy_query(query="shape",shape="Threshold,CloudWatchAlarmConfiguration")`), reached
//! through its single member `CloudWatchAlarmConfiguration$Threshold`, so the rule is
//! observable on every operation whose output carries a `HealthCheck`: the create, the
//! update, the single read and the listing.
//!
//! The rows span what the rule generalises over: whether the value is whole, its sign, its
//! magnitude and how many fractional digits it already has. Each row's threshold is the one
//! the CloudWatch alarm the health check monitors was created with, so what is asserted is
//! the TEXT of the element rather than a number parsed back out of it — a client whose
//! XML/double binding is strict, or one byte-comparing the echoed configuration, reads that
//! text.
//!
//! The alarm belongs to CloudWatch, so this suite mounts both services on ONE engine and
//! writes each alarm through CloudWatch's own `PutMetricAlarm`, exactly as the sibling suite
//! for the copied settings does.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::health_check_monitored_alarm::{alarm_reader, emulator, put_metric_alarm};
use crate::health_check_updates::update_health_check;
use crate::health_checks::{create_health_check, get_health_check, health_check_id};
use crate::hosted_zone_records::{call, Reply};

/// The path the alarm configuration's threshold is reported at.
const THRESHOLD: &str = "CloudWatchAlarmConfiguration/Threshold";

/// One alarm threshold and the text every reader must report it as.
struct Row {
    case: &'static str,
    /// The `Threshold` the alarm is created with.
    threshold: f64,
    /// The text the element must carry — pinned here, because the lexical form is the thing
    /// under test.
    expected: &'static str,
}

/// The thresholds under test: whole and fractional, positive, zero and negative, small and
/// large.
const ROWS: &[Row] = &[
    Row {
        case: "a whole threshold of one",
        threshold: 1.0,
        expected: "1.0",
    },
    Row {
        case: "a threshold of zero",
        threshold: 0.0,
        expected: "0.0",
    },
    Row {
        case: "a threshold with one fractional digit",
        threshold: 0.5,
        expected: "0.5",
    },
    Row {
        case: "a negative fractional threshold",
        threshold: -2.5,
        expected: "-2.5",
    },
    Row {
        case: "a negative whole threshold",
        threshold: -1.0,
        expected: "-1.0",
    },
    Row {
        case: "a large whole threshold",
        threshold: 1000.0,
        expected: "1000.0",
    },
    Row {
        case: "a threshold with two fractional digits",
        threshold: 2048.25,
        expected: "2048.25",
    },
];

/// Read every health check the account holds, through `ListHealthChecks`.
async fn list_health_checks(router: &MultiServiceRouter) -> Reply {
    call(router, "GET", "/2013-04-01/healthcheck", "").await
}

/// Assert that `reply` reports `expected` as the threshold text, once.
fn assert_threshold(reply: &Reply, case: &str, reader: &str, expected: &str) {
    let reported = reply.all(THRESHOLD);
    assert_eq!(
        reported,
        vec![expected],
        "case {case:?}: expected {reader} to report {THRESHOLD} as {expected:?}, got \
         {reported:?}; body {}",
        reply.body
    );
}

#[tokio::test]
async fn an_alarm_threshold_is_reported_as_a_decimal_with_a_fractional_part() {
    for (index, row) in ROWS.iter().enumerate() {
        // One emulator per row, so the listing below reports exactly the health check this
        // row created.
        let router = emulator();
        let alarm = format!("threshold-alarm-{index}");
        put_metric_alarm(
            &router,
            row.case,
            &alarm,
            &json!({
                "Namespace": "MyApp",
                "MetricName": "Latency",
                "Statistic": "Average",
                "Period": 60,
                "EvaluationPeriods": 1,
                "Threshold": row.threshold,
                "ComparisonOperator": "GreaterThanThreshold",
            }),
        )
        .await;

        // The create, which is the first reader to report the copied alarm settings.
        let created =
            create_health_check(&router, &format!("threshold-{index}"), &alarm_reader(&alarm))
                .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the alarm-reading create must be served, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_threshold(&created, row.case, "CreateHealthCheck", row.expected);

        // The single read, so what the create reported is what the stored health check
        // reports afterwards.
        let id = health_check_id(&created, row.case);
        let read = get_health_check(&router, &id).await;
        assert_threshold(&read, row.case, "GetHealthCheck", row.expected);

        // The listing, whose entries are whole health checks.
        let listed = list_health_checks(&router).await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: the listing must be served, got {} with body {}",
            row.case, listed.status, listed.body
        );
        assert_threshold(&listed, row.case, "ListHealthChecks", row.expected);

        // And the update, whose response reports the copy of the alarm settings the check
        // carries. It names no alarm, so the copy is the one the create took.
        let updated = update_health_check(&router, &id, "<Inverted>true</Inverted>").await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: the update must be served, got {} with body {}",
            row.case, updated.status, updated.body
        );
        assert_threshold(&updated, row.case, "UpdateHealthCheck", row.expected);
    }
}

#[tokio::test]
async fn an_integer_member_beside_the_threshold_keeps_the_digits_it_has() {
    // The rule is about the FLOATING-POINT members alone: the integers reported beside the
    // threshold — the alarm's evaluation periods and its period, and the health check's own
    // port — carry no fractional part, which is what AWS answers for an integer.
    let router = emulator();
    let alarm = "integer-neighbours";
    put_metric_alarm(
        &router,
        "the integers beside the threshold",
        alarm,
        &json!({
            "Namespace": "MyApp",
            "MetricName": "Latency",
            "Statistic": "Average",
            "Period": 300,
            "EvaluationPeriods": 3,
            "Threshold": 4.0,
            "ComparisonOperator": "GreaterThanThreshold",
        }),
    )
    .await;
    let created =
        create_health_check(&router, "integer-neighbours", &alarm_reader(alarm)).await;
    assert_eq!(
        created.status, 201,
        "the alarm-reading create must be served, got {} with body {}",
        created.status, created.body
    );
    for (member, expected) in [
        ("CloudWatchAlarmConfiguration/Period", "300"),
        ("CloudWatchAlarmConfiguration/EvaluationPeriods", "3"),
        (THRESHOLD, "4.0"),
    ] {
        let reported = created.all(member);
        assert_eq!(
            reported,
            vec![expected],
            "case {member:?}: expected {expected:?}, got {reported:?}; body {}",
            created.body
        );
    }
}
