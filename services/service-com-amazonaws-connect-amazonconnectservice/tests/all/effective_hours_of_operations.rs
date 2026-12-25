// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of `GetEffectiveHoursOfOperations` — the hours an hours of operation is
//! open on each calendar day a request's two dates span — driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE: a stored `HoursOfOperationConfig` entry says which hours a WEEKDAY is open, so the
//! report is that schedule read through the calendar — every day from `FromDate` to `ToDate`,
//! both ends included, carries the spells its weekday is open for, in the zone the stored
//! resource holds, and a day the schedule does not cover carries no operational hours at all.
//!
//! Every suite asserts that rule over a TABLE: spans of one day, of a week, across a leap day,
//! across a common year's end of February, across a year boundary and backwards; schedules
//! covering every day, some days and none; and the date parameters this plane cannot read.

use serde_json::{json, Value};

use super::harness::{connect_managed, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// Every `HoursOfOperationDays` member, from `com.amazonaws.connect#HoursOfOperationDays`
/// (`smithy_query(query="shape",shape="HoursOfOperationDays")`), in calendar order.
const DAYS: [&str; 7] = [
    "MONDAY",
    "TUESDAY",
    "WEDNESDAY",
    "THURSDAY",
    "FRIDAY",
    "SATURDAY",
    "SUNDAY",
];

/// The sentence this plane states for a date parameter it cannot read, written out here rather
/// than read off the implementation so the suite pins the text itself.
const INVALID_DATE: &str = "Invalid date";

/// The hour the staged schedules open at, and the hour and minute they close at: a spell whose
/// minutes differ at its two ends, so a projection that dropped or swapped one would show.
const OPEN_HOUR: i32 = 9;
const CLOSE_HOUR: i32 = 17;
const CLOSE_MINUTE: i32 = 30;

/// One row of [`a_span_reports_each_days_hours_from_the_stored_schedule`]: the case, the two
/// dates the span is bounded by, and the days it should report with whether each is open.
type SpanRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, bool)],
);

/// One row of [`an_unreadable_date_and_a_missing_resource_are_refused`]: the case, the instance
/// and hours of operation addressed, the two dates, and the refusal expected — status, error
/// shape and sentence.
type RefusalRow<'a> = (
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    &'a str,
    u16,
    &'a str,
    &'a str,
);

impl Connect {
    /// `GetEffectiveHoursOfOperations`:
    /// `GET /effective-hours-of-operations/{InstanceId}/{HoursOfOperationId}`.
    async fn effective_hours_report(
        &self,
        instance_id: &str,
        hours_id: &str,
        from: &str,
        to: &str,
    ) -> super::harness::Answer {
        self.send_answer(
            "GET",
            &format!(
                "/effective-hours-of-operations/{instance_id}/{hours_id}\
                 ?fromDate={from}&toDate={to}"
            ),
            None,
        )
        .await
    }
}

/// A `CreateHoursOfOperation` body whose schedule opens `days` for one spell each.
fn hours_over(name: &str, days: &[&str], time_zone: &str) -> Value {
    json!({
        "Name": name,
        "TimeZone": time_zone,
        "Config": Value::Array(
            days.iter()
                .map(|day| json!({
                    "Day": day,
                    "StartTime": { "Hours": OPEN_HOUR, "Minutes": 0 },
                    "EndTime": { "Hours": CLOSE_HOUR, "Minutes": CLOSE_MINUTE },
                }))
                .collect(),
        ),
    })
}

/// The spell [`hours_over`] stages, as the `OperationalHour` a read reports for a day the
/// schedule covers.
fn spell() -> Value {
    json!({
        "Start": { "Hours": OPEN_HOUR, "Minutes": 0 },
        "End": { "Hours": CLOSE_HOUR, "Minutes": CLOSE_MINUTE },
    })
}

/// The `EffectiveHoursOfOperationList` a span of `(date, open)` days should be reported as.
fn effective(days: &[(&str, bool)]) -> Value {
    Value::Array(
        days.iter()
            .map(|(date, open)| {
                json!({
                    "Date": date,
                    "OperationalHours": if *open { vec![spell()] } else { Vec::new() },
                })
            })
            .collect(),
    )
}

/// An instance holding one hours of operation whose schedule opens `days`, as
/// `(instance id, hours of operation id)`.
async fn staged(connect: &Connect, alias: &str, days: &[&str], time_zone: &str) -> (String, String) {
    let (instance_id, _) = connect.create_instance(connect_managed(alias)).await;
    let created = connect
        .send_answer(
            "PUT",
            &format!("/hours-of-operations/{instance_id}"),
            Some(hours_over("staged", days, time_zone)),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateHoursOfOperation: got {} {}",
        created.status, created.body
    );
    let hours_id = created.body["HoursOfOperationId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateHoursOfOperation answers an id, got {}", created.body))
        .to_string();
    (instance_id, hours_id)
}

/// RULE: every calendar day the two dates span, both ends included, is reported once in date
/// order, carrying the spells its weekday is open for under the stored schedule.
///
/// The weekday each date falls on is the Gregorian calendar's, written out in the rows rather
/// than computed, and the rows span a single day, a whole week, a leap day, a common year's end
/// of February, a year boundary and a span that runs backwards.
#[tokio::test]
async fn a_span_reports_each_days_hours_from_the_stored_schedule() {
    let connect = Connect::new();
    // The schedule opens Mondays and Saturdays, so each row's days split both ways.
    let (instance_id, hours_id) = staged(
        &connect,
        "span-instance",
        &["MONDAY", "SATURDAY"],
        "America/New_York",
    )
    .await;

    // (case, fromDate, toDate, the days reported and whether each is open)
    let rows: [SpanRow; 7] = [
        (
            "one day the schedule covers (a Monday)",
            "2027-03-01",
            "2027-03-01",
            &[("2027-03-01", true)],
        ),
        (
            "one day it does not (a Tuesday)",
            "2027-03-02",
            "2027-03-02",
            &[("2027-03-02", false)],
        ),
        (
            "a whole week, Monday to Sunday",
            "2027-03-01",
            "2027-03-07",
            &[
                ("2027-03-01", true),
                ("2027-03-02", false),
                ("2027-03-03", false),
                ("2027-03-04", false),
                ("2027-03-05", false),
                ("2027-03-06", true),
                ("2027-03-07", false),
            ],
        ),
        (
            "across the leap day of a leap year",
            "2028-02-28",
            "2028-03-01",
            &[
                ("2028-02-28", true),
                ("2028-02-29", false),
                ("2028-03-01", false),
            ],
        ),
        (
            "across a common year's end of February",
            "2027-02-28",
            "2027-03-01",
            &[("2027-02-28", false), ("2027-03-01", true)],
        ),
        (
            "across a year boundary",
            "2027-12-31",
            "2028-01-01",
            &[("2027-12-31", false), ("2028-01-01", true)],
        ),
        (
            "a span that runs backwards",
            "2027-03-07",
            "2027-03-01",
            &[],
        ),
    ];

    for (case, from, to, days) in rows {
        let answer = connect
            .effective_hours_report(&instance_id, &hours_id, from, to)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} ({from}..{to}): expected 200, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["EffectiveHoursOfOperationList"],
            effective(days),
            "case {case:?} ({from}..{to}): expected {}, got {}",
            effective(days),
            answer.body["EffectiveHoursOfOperationList"]
        );
        assert_eq!(
            answer.body["TimeZone"],
            json!("America/New_York"),
            "case {case:?}: expected the stored zone, got {}",
            answer.body["TimeZone"]
        );
        // Nothing in this store overrides the schedule, so the overrides that contributed to
        // those hours are none.
        assert_eq!(
            answer.body["EffectiveOverrideHoursList"],
            json!([]),
            "case {case:?}: expected no contributing override, got {}",
            answer.body["EffectiveOverrideHoursList"]
        );
    }

    // The widest span one report covers is served whole, day by day: 2028 is a leap year, so it
    // is 366 days long.
    let whole_year = connect
        .effective_hours_report(&instance_id, &hours_id, "2028-01-01", "2028-12-31")
        .await;
    assert_eq!(
        whole_year.status, 200,
        "a whole leap year: expected 200, got {} {}",
        whole_year.status, whole_year.body
    );
    let covered = whole_year.body["EffectiveHoursOfOperationList"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        covered, 366,
        "a whole leap year: expected one entry per day, got {covered}"
    );
}

/// RULE: which days carry hours follows the stored schedule alone — the days it covers carry
/// their spells, every other day of the span carries none.
///
/// The table spans a schedule covering every `HoursOfOperationDays` member, each single member
/// on its own (including the ones no row above cited), and the empty schedule — read over one
/// fixed week whose weekdays are written out in [`WEEK`].
#[tokio::test]
async fn the_days_that_carry_hours_are_the_ones_the_schedule_covers() {
    /// One week of the Gregorian calendar: `(date, the weekday it falls on)`, written out here
    /// rather than computed.
    const WEEK: [(&str, &str); 7] = [
        ("2027-03-01", "MONDAY"),
        ("2027-03-02", "TUESDAY"),
        ("2027-03-03", "WEDNESDAY"),
        ("2027-03-04", "THURSDAY"),
        ("2027-03-05", "FRIDAY"),
        ("2027-03-06", "SATURDAY"),
        ("2027-03-07", "SUNDAY"),
    ];

    let connect = Connect::new();
    let mut schedules: Vec<(String, Vec<&str>)> = vec![
        ("every day".to_string(), DAYS.to_vec()),
        ("no day at all".to_string(), Vec::new()),
    ];
    for day in DAYS {
        schedules.push((format!("only {day}"), vec![day]));
    }

    for (case, days) in schedules {
        let (instance_id, hours_id) = staged(
            &connect,
            &format!("instance-for-{}", case.replace(' ', "-")),
            &days,
            "UTC",
        )
        .await;
        let answer = connect
            .effective_hours_report(&instance_id, &hours_id, WEEK[0].0, WEEK[6].0)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} {}",
            answer.status, answer.body
        );
        let expected: Vec<(&str, bool)> = WEEK
            .iter()
            .map(|(date, weekday)| (*date, days.contains(weekday)))
            .collect();
        assert_eq!(
            answer.body["EffectiveHoursOfOperationList"],
            effective(&expected),
            "case {case:?}: expected {}, got {}",
            effective(&expected),
            answer.body["EffectiveHoursOfOperationList"]
        );
    }
}

/// RULE: the hours of operation an instance is BORN with is read like any other — its stored
/// schedule, projected over the span, with its own zone.
#[tokio::test]
async fn the_default_hours_of_operation_is_read_like_any_other() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("default-hours"))
        .await;
    let listed = connect
        .send_answer(
            "GET",
            &format!("/hours-of-operations-summary/{instance_id}"),
            None,
        )
        .await;
    let hours_id = listed.body["HoursOfOperationSummaryList"][0]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a new instance holds hours of operation, got {}", listed.body))
        .to_string();
    let described = connect
        .send_answer(
            "GET",
            &format!("/hours-of-operations/{instance_id}/{hours_id}"),
            None,
        )
        .await;
    let described = &described.body["HoursOfOperation"];

    let answer = connect
        .effective_hours_report(&instance_id, &hours_id, "2027-03-01", "2027-03-07")
        .await;
    assert_eq!(
        answer.status, 200,
        "expected 200, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["TimeZone"], described["TimeZone"],
        "expected the described zone {}, got {}",
        described["TimeZone"], answer.body["TimeZone"]
    );
    // Each day of the week carries exactly the spells the described schedule names for the
    // weekday it falls on, so the report cannot drift from what a describe reports.
    let reported = answer.body["EffectiveHoursOfOperationList"]
        .as_array()
        .unwrap_or_else(|| panic!("a list of days, got {}", answer.body))
        .clone();
    assert_eq!(
        reported.len(),
        7,
        "expected the seven days of the span, got {reported:?}"
    );
    let config = described["Config"]
        .as_array()
        .unwrap_or_else(|| panic!("a described schedule, got {described}"))
        .clone();
    for (day, entry) in DAYS.iter().zip(&reported) {
        let want: Vec<Value> = config
            .iter()
            .filter(|covered| covered["Day"] == json!(day))
            .map(|covered| json!({ "Start": covered["StartTime"], "End": covered["EndTime"] }))
            .collect();
        assert_eq!(
            entry["OperationalHours"],
            Value::Array(want.clone()),
            "case {day:?}: expected {want:?}, got {}",
            entry["OperationalHours"]
        );
    }
}

/// RULE: a date parameter this plane cannot read — one not of the published form, and one of
/// that form naming no day of the calendar — is refused 400 under `InvalidRequestException`
/// with the plane's one fixed sentence, before any resource is resolved; a span of more days
/// than one report covers is refused against the member that closes it; and a resource the
/// account does not hold is refused 404 with its one fixed not-found sentence.
#[tokio::test]
async fn an_unreadable_date_and_a_missing_resource_are_refused() {
    let connect = Connect::new();
    let (instance_id, hours_id) = staged(&connect, "refusals", &["MONDAY"], "UTC").await;
    let (held_instance, held_hours) = (instance_id.as_str(), hours_id.as_str());

    // (case, instance id, hours of operation id, fromDate, toDate, status, error, sentence)
    let rows: [RefusalRow<'_>; 11] = [
        (
            "slashes for separators in fromDate",
            held_instance,
            held_hours,
            "2027/03/01",
            "2027-03-02",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "no separators at all in toDate",
            held_instance,
            held_hours,
            "2027-03-01",
            "20270302",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "a two-digit year",
            held_instance,
            held_hours,
            "27-03-01",
            "2027-03-02",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "a timestamp rather than a date",
            held_instance,
            held_hours,
            "2027-03-01T00:00:00Z",
            "2027-03-02",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "the published form with a zero month",
            held_instance,
            held_hours,
            "2027-00-01",
            "2027-03-02",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "the published form with a thirty-second day",
            held_instance,
            held_hours,
            "2027-03-01",
            "2027-03-32",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "the leap day of a common year",
            held_instance,
            held_hours,
            "2027-02-29",
            "2027-03-02",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "an unreadable date on an instance that does not exist, judged first",
            ABSENT_ID,
            ABSENT_ID,
            "2027/03/01",
            "2027-03-02",
            400,
            "InvalidRequestException",
            INVALID_DATE,
        ),
        (
            "an instance this account does not hold",
            ABSENT_ID,
            held_hours,
            "2027-03-01",
            "2027-03-02",
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "an hours of operation the instance does not hold",
            held_instance,
            ABSENT_ID,
            "2027-03-01",
            "2027-03-02",
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND,
        ),
        (
            "a span of more days than one report covers",
            held_instance,
            held_hours,
            "2028-01-01",
            "2029-01-01",
            400,
            "InvalidRequestException",
            "Invalid parameter value for ToDate",
        ),
    ];

    for (case, instance, hours, from, to, status, error, sentence) in rows {
        let answer = connect
            .effective_hours_report(instance, hours, from, to)
            .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected {status}, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, error,
            "case {case:?}: expected {error}, got {:?}",
            answer.error_code
        );
        assert_eq!(
            answer.body["Message"],
            json!(sentence),
            "case {case:?}: expected {sentence:?}, got {}",
            answer.body
        );
    }
}
