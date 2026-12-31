// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule about how this service states a constraint violation of a
//! COLLECTION member: the clause quotes the collection the request carried, not a count of
//! its elements.
//!
//! The rule under test: a value outside a constraint the model declares is refused with one
//! clause per violation naming the rejected VALUE, the member path it sat at and the
//! requirement it failed, and where the member is a collection the rejected value is that
//! collection — its elements in request order, comma-separated, in brackets, each structure
//! element as `<ShapeName>(<member>=<value>, …)` with its members named in lowerCamel and in
//! the order the model declares them. The value is the only place a refusal reports the
//! request's own input back, so a caller comparing it with what it sent has to see its own
//! schedule rather than a number.
//!
//! The clause, the envelope (`1 validation error detected: `), the member path and the
//! requirement are the ones every other constraint refusal of this service states
//! (`refusal_names_the_member_one_way`, `element_position_counts_from_one`); only the value
//! half is what this suite is about.
//!
//! The rows span the class the rule generalises over: both collection members this service's
//! model BOUNDS — `BandwidthRateLimitIntervals` (`@length(min: 0, max: 20)`) and an
//! interval's `DaysOfWeek` (`@length(min: 1, max: 7)`,
//! `smithy_query(query="shape",shape="PutBandwidthRateLimitScheduleInput,BandwidthRateLimitInterval")`)
//! — each broken at the bound it has, so one row is a list one element past its published
//! maximum, one is far past it, one is a day list one past its own maximum and one a day list
//! below its published minimum (the empty collection, which renders as `[]`); they differ in
//! element count, in whether the optional upload rate an element carries is set, and in which
//! member the clause is stated at. A schedule AT the published maximum is served, so the rows
//! bracket the bound rather than only breaking it.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle`, and the request renderer of the sibling
//! `put_bandwidth_rate_limit_schedule` suite — so what is asserted is the wire behaviour.

use serde_json::Value;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::ops::types::BandwidthRateLimitInterval;

use crate::bandwidth_rate_limit_schedule::{expected_intervals, get_schedule, interval};
use crate::gateway_lifecycle::{build_engine, build_router, create};
use crate::gateway_server_association::message_of;
use crate::put_bandwidth_rate_limit_schedule::put_schedule;

/// The published maximum of `BandwidthRateLimitIntervals`, written out here rather than read
/// off the crate so what is asserted does not depend on the code under test
/// (`smithy_query(query="shape",shape="BandwidthRateLimitIntervals")`: `@length(min: 0, max:
/// 20)`).
const MAX_INTERVALS: usize = 20;

/// The published bounds of an interval's `DaysOfWeek`
/// (`smithy_query(query="shape",shape="DaysOfWeek")`: `@length(min: 1, max: 7)`).
const MIN_DAYS: usize = 1;
const MAX_DAYS: usize = 7;

/// An upload rate inside the modelled `AverageUploadRateLimitInBitsPerSec` range
/// (`@range(min: 51200, max: 8000000000000)`), so no row breaks that bound as well.
const RATE: i64 = 102_400;

/// One interval of the request, rendered as AWS quotes a structure inside the value a clause
/// states: the shape's name over the members that were SET, each `<member>=<value>`, in the
/// order the model declares them — `AverageUploadRateLimitInBitsPerSec`, `StartHourOfDay`,
/// `EndHourOfDay`, `StartMinuteOfHour`, `EndMinuteOfHour`, `DaysOfWeek`
/// (`smithy_query(query="shape",shape="BandwidthRateLimitInterval")`) — in lowerCamel, as a
/// validation message spells a member.
fn quoted_interval(interval: &BandwidthRateLimitInterval) -> String {
    let mut members: Vec<String> = Vec::new();
    if let Some(rate) = interval.average_upload_rate_limit_in_bits_per_sec {
        members.push(format!("averageUploadRateLimitInBitsPerSec={rate}"));
    }
    members.push(format!("startHourOfDay={}", interval.start_hour_of_day));
    members.push(format!("endHourOfDay={}", interval.end_hour_of_day));
    members.push(format!("startMinuteOfHour={}", interval.start_minute_of_hour));
    members.push(format!("endMinuteOfHour={}", interval.end_minute_of_hour));
    members.push(format!("daysOfWeek={}", quoted_days(&interval.days_of_week)));
    format!("BandwidthRateLimitInterval({})", members.join(", "))
}

/// A list of days as a clause quotes one: the elements in order, comma-separated, in
/// brackets — `[]` for the empty list a request carried nothing in.
fn quoted_days(days: &[i32]) -> String {
    let rendered: Vec<String> = days.iter().map(i32::to_string).collect();
    format!("[{}]", rendered.join(", "))
}

/// The whole schedule as a clause stated at `bandwidthRateLimitIntervals` quotes it.
fn quoted_schedule(intervals: &[BandwidthRateLimitInterval]) -> String {
    let rendered: Vec<String> = intervals.iter().map(quoted_interval).collect();
    format!("[{}]", rendered.join(", "))
}

/// Which collection member one row breaks the bound of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Broken {
    /// The schedule itself: the clause is stated at the list member and quotes every
    /// interval the request carried.
    Schedule,
    /// The `DaysOfWeek` of the interval at this 1-based position: the clause is stated at
    /// that element's own member path and quotes the days it carried.
    DaysOfWeek(usize),
}

/// One schedule outside a bound, and what the refusal has to state about it.
struct Row {
    case: &'static str,
    intervals: Vec<BandwidthRateLimitInterval>,
    broken: Broken,
    /// The requirement the clause names, as every other clause of this service names one.
    requirement: String,
}

/// `count` intervals, one per hour from midnight, each covering its whole hour on Monday —
/// every member inside its own modelled bounds, so the only thing a refusal can be about is
/// how many intervals there are.
fn hourly(count: usize, rate: Option<i64>) -> Vec<BandwidthRateLimitInterval> {
    (0..count)
        .map(|hour| {
            let hour = i32::try_from(hour % 24).expect("an hour of the day fits an i32");
            interval(hour, 0, hour, 59, &[1], rate)
        })
        .collect()
}

/// The schedules this suite drives, each past one published bound of one collection member.
fn rows() -> Vec<Row> {
    let max_intervals = i64::try_from(MAX_INTERVALS).expect("the bound fits an i64");
    let max_days = i64::try_from(MAX_DAYS).expect("the bound fits an i64");
    let min_days = i64::try_from(MIN_DAYS).expect("the bound fits an i64");
    vec![
        Row {
            case: "one interval past the published maximum of the schedule",
            intervals: hourly(MAX_INTERVALS + 1, Some(RATE)),
            broken: Broken::Schedule,
            requirement: format!("Member must have length less than or equal to {max_intervals}"),
        },
        Row {
            case: "one interval per hour of the day",
            intervals: hourly(24, Some(RATE)),
            broken: Broken::Schedule,
            requirement: format!("Member must have length less than or equal to {max_intervals}"),
        },
        Row {
            case: "a schedule past the maximum whose optional upload rate is unset",
            intervals: hourly(MAX_INTERVALS + 1, None),
            broken: Broken::Schedule,
            requirement: format!("Member must have length less than or equal to {max_intervals}"),
        },
        Row {
            case: "one day past the published maximum of an interval's days",
            intervals: vec![interval(9, 0, 17, 59, &[0, 1, 2, 3, 4, 5, 6, 0], Some(RATE))],
            broken: Broken::DaysOfWeek(1),
            requirement: format!("Member must have length less than or equal to {max_days}"),
        },
        Row {
            case: "an interval naming no day at all, below the published minimum",
            intervals: vec![
                interval(1, 0, 1, 59, &[2], Some(RATE)),
                interval(9, 0, 17, 59, &[], Some(RATE)),
            ],
            broken: Broken::DaysOfWeek(2),
            requirement: format!("Member must have length greater than or equal to {min_days}"),
        },
    ]
}

/// The whole message one row's refusal must state: the envelope AWS opens a constraint
/// refusal with, over the one clause — the value the request carried, the member path it sat
/// at and the requirement it failed.
fn expected_message(row: &Row) -> String {
    let (value, path) = match row.broken {
        Broken::Schedule => (
            quoted_schedule(&row.intervals),
            "bandwidthRateLimitIntervals".to_string(),
        ),
        Broken::DaysOfWeek(position) => (
            quoted_days(&row.intervals[position - 1].days_of_week),
            format!("bandwidthRateLimitIntervals.{position}.member.daysOfWeek"),
        ),
    };
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: {}",
        row.requirement
    )
}

/// RULE: a clause about a collection member quotes the collection the request carried.
///
/// Every row is driven against the same stored gateway, whose schedule a refused put must
/// leave exactly as it was — the rule is about what the refusal STATES, so nothing it states
/// may come from a write it made.
#[tokio::test]
async fn a_clause_about_a_collection_quotes_the_collection_the_request_carried() {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway = create(&router, "gw-quoted-schedule").await;

    // A schedule AT the published maximum is served, so the rows below are refused for being
    // past a bound and not for naming a schedule this service will not persist at all.
    let held = hourly(MAX_INTERVALS, Some(RATE));
    let accepted = put_schedule(&router, &gateway, &held).await;
    assert_eq!(
        accepted.status, 200,
        "case at the published maximum: a schedule of {MAX_INTERVALS} intervals must be \
         served, got {} {:?}",
        accepted.status, accepted.body
    );
    let stored = expected_intervals(&held);

    for row in rows() {
        let refused = put_schedule(&router, &gateway, &row.intervals).await;
        let stated = message_of(&refused);
        assert_eq!(
            (refused.status, refused.code.as_deref()),
            (400, Some("ValidationException")),
            "case {:?}: a schedule outside a published bound must be refused with the common \
             ValidationException at 400, got {} {:?}",
            row.case,
            refused.status,
            refused.body
        );
        assert_eq!(
            stated,
            expected_message(&row),
            "case {:?}: the clause must quote the collection the request carried, got \
             {stated:?}",
            row.case
        );
        // The failure this rule exists for: a SUMMARY of the collection's size in place of
        // the value, which is not a value any caller sent.
        assert!(
            !stated.contains(" items"),
            "case {:?}: the clause must state the collection and not a count of its \
             elements, got {stated:?}",
            row.case
        );

        // Nothing the refusal states came from a write: the schedule the store holds is the
        // one the accepted put left.
        let read = get_schedule(&router, &gateway).await;
        assert_eq!(
            (read.status, read.body.get("BandwidthRateLimitIntervals")),
            (200, Some(&stored)),
            "case {:?}: a refused put must leave the stored schedule as it was, got {} {:?}",
            row.case,
            read.status,
            read.body
        );
    }
}

/// RULE (the other side of the bound): a schedule the model admits is served and reads back,
/// so the quoting above is the answer to a refusal and not to every request carrying a
/// collection.
#[tokio::test]
async fn a_schedule_inside_the_published_bounds_is_served() {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway = create(&router, "gw-quoted-schedule-served").await;

    // The two collection members at the bounds the rows above break: the most intervals a
    // schedule may carry, each naming the most days an interval may.
    let every_day: Vec<i32> = (0..MAX_DAYS)
        .map(|day| i32::try_from(day).expect("a day of the week fits an i32"))
        .collect();
    let admitted: Vec<BandwidthRateLimitInterval> = hourly(MAX_INTERVALS, Some(RATE))
        .into_iter()
        .map(|carried| {
            interval(
                carried.start_hour_of_day,
                carried.start_minute_of_hour,
                carried.end_hour_of_day,
                carried.end_minute_of_hour,
                &every_day,
                carried.average_upload_rate_limit_in_bits_per_sec,
            )
        })
        .collect();

    let served = put_schedule(&router, &gateway, &admitted).await;
    assert_eq!(
        served.status, 200,
        "a schedule at both published maxima must be served, got {} {:?}",
        served.status, served.body
    );
    let read = get_schedule(&router, &gateway).await;
    assert_eq!(
        (read.status, read.body.get("BandwidthRateLimitIntervals")),
        (200, Some(&expected_intervals(&admitted))),
        "the served schedule must read back exactly as it was sent, got {} {:?}",
        read.status,
        read.body
    );
    assert!(
        matches!(read.body.get("BandwidthRateLimitIntervals"), Some(Value::Array(intervals)) if intervals.len() == MAX_INTERVALS),
        "the read must report every interval the put carried, got {:?}",
        read.body
    );
}
