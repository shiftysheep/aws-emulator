// SPDX-License-Identifier: CC0-1.0

//! The FIRST window of an alarm mute rule: the one its schedule opens at the very instant the rule
//! takes effect.
//!
//! THE RULE: the window a mute rule books runs from the instant it takes effect to the instant it
//! is no longer evaluated, and neither end of it is cut short. `StartDate` is "The date and time
//! after which the mute rule takes effect" and `ExpireDate` the date "when the mute rule expires
//! and is no longer evaluated" (`PutAlarmMuteRuleInput$StartDate`,
//! `GetAlarmMuteRuleOutput$ExpireDate`), so the span is closed at the instant it takes effect and
//! open at the instant it is no longer evaluated: a window the schedule opens at exactly
//! `StartDate` is the rule's FIRST window and makes it "ACTIVE: The mute rule is currently muting
//! alarm actions" from that instant on, while only an instant at or after `ExpireDate` answers
//! "EXPIRED: The mute rule has passed its expiration date" (`GetAlarmMuteRule`). Both comparisons
//! are made on the full-precision clock, with no second or minute bucketing of it: a read a
//! microsecond before a boundary answers the status of the side it is on.
//!
//! That the first window opens at `StartDate` rather than a cadence later is the ordinary case and
//! not an edge of one: a write only accepts minute-aligned window boundaries, and a schedule
//! states the instants its windows open at to the minute as well, so a `cron(* * * * *)` rule's
//! first window opens at its `StartDate` always.
//!
//! Two tests pin it. The first drives the one status reading every mute-rule reader and the mute
//! question share, with the CLOCK as its parameter, so both boundaries of the booked window are
//! asserted — down to the microsecond on either side — without any test waiting for an instant to
//! arrive. The second drives the readers over the wire with a rule whose only window of the day
//! opens at the minute it took effect, beside one whose first window opens an hour later, so what
//! the status reports is the window's own instant and not merely that `StartDate` has passed.
//!
//! Rows span what the rule generalises over: the cadence the schedule opens its windows on (every
//! minute, hourly, daily, weekly), how long a window stays open, which time zone the expression is
//! read in — including zones whose offset from UTC is not a whole hour-aligned minute of the
//! schedule's own — and whether a window opens at the instant the rule takes effect or a minute
//! after it.

use ::chrono::{DateTime, TimeDelta, Timelike, Utc};
use ::chrono_tz::Tz;
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

use crate::alarm_mute_rules::{
    listed_arns, minute_aligned, put_alarm, put_request, rule_arn, text, with_members,
};
use crate::harness::{build_router, build_router_with_engine, ok, DEFAULT_REGION};

/// A mute rule that will become active in the future (`GetAlarmMuteRule`).
const SCHEDULED: &str = "SCHEDULED";

/// A mute rule that is muting alarm actions now (`GetAlarmMuteRule`).
const ACTIVE: &str = "ACTIVE";

/// A mute rule that has passed its expiration date (`GetAlarmMuteRule`).
const EXPIRED: &str = "EXPIRED";

/// The finest span either side of a boundary this suite probes: far below the second the window
/// boundaries themselves are stated at, so a projection that bucketed the clock to the second — or
/// to the minute the boundaries are aligned to — would answer the other side's status here.
const A_MICROSECOND: f64 = 0.000_001;

/// How a row's schedule states the instants its windows open at.
///
/// Each form is built from the instant the rule takes effect, so a row controls whether a window
/// opens AT that instant or a cadence later. The field layout is the model's own: "Format:
/// `cron(Minutes Hours Day-of-month Month Day-of-week)`" (`Schedule$Expression`).
#[derive(Debug, Clone, Copy)]
enum Cadence {
    /// A window every minute, so one opens at every minute-aligned `StartDate` there is.
    EveryMinute,
    /// Hourly, on the local minute the rule takes effect on: a window opens exactly then.
    HourlyOnTheStartMinute,
    /// Hourly, one minute past it: the rule's first window opens a minute AFTER it takes effect.
    HourlyAMinuteLater,
    /// Daily, at the local time the rule takes effect at.
    DailyAtTheStartTime,
    /// Weekly, on the local day and at the local time it takes effect at.
    WeeklyAtTheStartTime,
}

impl Cadence {
    /// The expression this cadence states, for a rule taking effect at `start` whose schedule is
    /// read in `timezone`.
    fn expression(self, start: DateTime<Utc>, timezone: Tz) -> String {
        let local = start.with_timezone(&timezone);
        let minute = local.minute();
        let hour = local.hour();
        // The three-letter day name the cron grammar takes, as the schedule's own zone sees the
        // day the rule takes effect on.
        let weekday = local.format("%a").to_string().to_uppercase();
        match self {
            Self::EveryMinute => "cron(* * * * *)".to_string(),
            Self::HourlyOnTheStartMinute => format!("cron({minute} * * * *)"),
            Self::HourlyAMinuteLater => format!("cron({} * * * *)", (minute + 1) % 60),
            Self::DailyAtTheStartTime => format!("cron({minute} {hour} * * *)"),
            Self::WeeklyAtTheStartTime => format!("cron({minute} {hour} * * {weekday})"),
        }
    }
}

/// One mute rule a row writes, stated relative to the whole minute it takes effect on.
#[derive(Debug, Clone)]
struct Window {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The cadence its schedule opens windows on.
    cadence: Cadence,
    /// How long a window of it stays open (`Schedule$Duration`).
    duration: &'static str,
    /// The zone its windows are read in (`Schedule$Timezone`), or none, which means UTC.
    timezone: Option<&'static str>,
    /// How long after it takes effect the rule is no longer evaluated
    /// (`PutAlarmMuteRuleInput$ExpireDate`), in seconds — a whole number of minutes, the
    /// granularity a mute window's boundaries are stated at. A window of this row's schedule holds
    /// every instant before it.
    expire_offset_secs: i64,
    /// The status the instant the rule takes effect is owed: ACTIVE for a schedule that opens a
    /// window exactly then, SCHEDULED for one whose first window opens later.
    at_start: &'static str,
}

/// The rules every row of this suite reads.
fn windows() -> Vec<Window> {
    vec![
        Window {
            case: "a window opening every minute, taking effect on one of those minutes",
            cadence: Cadence::EveryMinute,
            duration: "PT1M",
            timezone: None,
            expire_offset_secs: 300,
            at_start: ACTIVE,
        },
        Window {
            case: "an hourly window read in a zone ahead of UTC, opening as the rule takes effect",
            cadence: Cadence::HourlyOnTheStartMinute,
            duration: "PT1H",
            timezone: Some("Asia/Tokyo"),
            expire_offset_secs: 3_600,
            at_start: ACTIVE,
        },
        Window {
            case: "a daily window read in a zone behind UTC, opening as the rule takes effect",
            cadence: Cadence::DailyAtTheStartTime,
            duration: "PT15M",
            timezone: Some("America/Los_Angeles"),
            expire_offset_secs: 900,
            at_start: ACTIVE,
        },
        Window {
            case: "a weekly window read in a zone half an hour off UTC",
            cadence: Cadence::WeeklyAtTheStartTime,
            duration: "PT1H",
            timezone: Some("Asia/Kolkata"),
            expire_offset_secs: 3_600,
            at_start: ACTIVE,
        },
        Window {
            case: "an hourly window opening a minute after the rule takes effect",
            cadence: Cadence::HourlyAMinuteLater,
            duration: "PT1H",
            timezone: None,
            expire_offset_secs: 3_600,
            at_start: SCHEDULED,
        },
    ]
}

/// Where this row's probes stand relative to the instant the rule takes effect, and the status
/// each instant is owed.
///
/// SCHEDULED at every instant before it, whatever the schedule, since no window of the rule can
/// have opened yet; the row's own answer at the instant itself and a microsecond past it; ACTIVE a
/// minute later, by when every row's schedule has opened a window that is still open; and EXPIRED
/// from the instant the rule is no longer evaluated on, the boundary itself included.
fn probes(window: &Window) -> Vec<(f64, &'static str)> {
    let expire = as_secs(window.expire_offset_secs);
    vec![
        (-86_400.0, SCHEDULED),
        (-1.0, SCHEDULED),
        (-A_MICROSECOND, SCHEDULED),
        (0.0, window.at_start),
        (A_MICROSECOND, window.at_start),
        (60.0, ACTIVE),
        (expire - A_MICROSECOND, ACTIVE),
        (expire, EXPIRED),
        (expire + A_MICROSECOND, EXPIRED),
    ]
}

/// `secs` as the clock measures it.
#[allow(clippy::cast_precision_loss)]
fn as_secs(secs: i64) -> f64 {
    secs as f64
}

/// The zone a row's schedule is read in, as the reading of it this service shares takes it.
fn zone_of(window: &Window) -> Tz {
    window
        .timezone
        .unwrap_or(cloudwatch::state::DEFAULT_SCHEDULE_TIMEZONE)
        .parse::<Tz>()
        .unwrap_or_else(|_| panic!("case {:?}: its zone is a zone", window.case))
}

/// The `PutAlarmMuteRule` request for `window`, named `name`, targeting `alarm`, taking effect at
/// `start` and no longer evaluated from `start + expire_offset_secs`.
fn rule_request(name: &str, alarm: &str, window: &Window, start: i64) -> Value {
    let taking_effect = DateTime::from_timestamp(start, 0).expect("a whole minute is an instant");
    let mut request = with_members(
        put_request(
            name,
            &window.cadence.expression(taking_effect, zone_of(window)),
            window.duration,
        ),
        json!({
            "MuteTargets": {"AlarmNames": [alarm]},
            "StartDate": start,
            "ExpireDate": start + window.expire_offset_secs,
        }),
    );
    if let Some(timezone) = window.timezone {
        request["Rule"]["Schedule"]["Timezone"] = json!(timezone);
    }
    request
}

/// How far ahead of the clock the rules of the first test take effect, so every probe it makes is
/// a clock value it hands the projection rather than an instant it waits for.
const TAKES_EFFECT_AHEAD_SECS: i64 = 3_600;

#[tokio::test]
async fn a_mute_rule_is_active_from_the_instant_its_first_window_opens() {
    let (router, engine) = build_router_with_engine();
    let start = minute_aligned(Utc::now()) + TAKES_EFFECT_AHEAD_SECS;
    let state = cloudwatch::state::service_state(&*engine).expect("the CloudWatch store exists");

    for (index, window) in windows().iter().enumerate() {
        let case = window.case;
        let name = format!("first-window-{index}");
        let alarm = format!("first-window-alarm-{index}");

        ok(&router, "PutMetricAlarm", &put_alarm(&alarm)).await;
        ok(
            &router,
            "PutAlarmMuteRule",
            &rule_request(&name, &alarm, window, start),
        )
        .await;

        // The configuration the write persisted, which is everything the status reading has to go
        // on: the status itself is not stored.
        let configuration = {
            let store = state.lock();
            store
                .alarm_mute_rules
                .get(&cloudwatch::state::alarm_mute_rule_key(
                    DEFAULT_REGION,
                    &name,
                ))
                .unwrap_or_else(|| panic!("case {case:?}: the write stored the rule {name:?}"))
                .configuration
                .clone()
        };

        for (offset, expected) in probes(window) {
            let at = as_secs(start) + offset;
            let (status, muting) = {
                let store = state.lock();
                (
                    cloudwatch::state::alarm_mute_rule_status(&configuration, at),
                    // The alarm is matched by name alone here: which Region's rules may mute an
                    // alarm is not what these rows vary.
                    store.muting_alarm_mute_rule(&alarm, None, at),
                )
            };
            assert_eq!(
                status, expected,
                "case {case:?} at {offset} s from its StartDate: expected status {expected:?}, \
                 got {status:?}"
            );
            // The same reading answers whether the rule is muting that alarm's actions, so the
            // mute a client observes begins and lapses with the reported status.
            assert_eq!(
                muting.as_deref() == Some(name.as_str()),
                expected == ACTIVE,
                "case {case:?} at {offset} s from its StartDate: expected the rule to mute the \
                 alarm only while it is {ACTIVE}, got {muting:?} beside status {status:?}"
            );
        }
    }
}

/// The window the wire test's rules stay open for, and how long after taking effect the companion
/// rule's first window opens: long enough that the suite reads both rules well inside the span the
/// row asserts rather than racing it.
const AN_HOUR_SECS: i64 = 3_600;

#[tokio::test]
async fn every_reader_reports_a_rule_whose_window_opened_as_it_took_effect_as_active() {
    let router = build_router();
    let took_effect = minute_aligned(Utc::now());
    let taking_effect =
        DateTime::from_timestamp(took_effect, 0).expect("a whole minute is an instant");
    let alarm = "first-window-reader-alarm";
    ok(&router, "PutMetricAlarm", &put_alarm(alarm)).await;

    // Two rules taking effect at the SAME instant — the whole minute this test started in — and
    // differing only in whether the one window their schedule opens today opens at that instant or
    // an hour after it. The daily cadence leaves exactly one window in the next day, so what makes
    // the first rule ACTIVE is that window's own instant and not merely that its StartDate passed.
    let rules: Vec<(&str, &str, &str)> = vec![
        (
            "its window opens as the rule takes effect",
            "first-window-reader-open",
            ACTIVE,
        ),
        (
            "its window opens an hour after the rule takes effect",
            "first-window-reader-booked",
            SCHEDULED,
        ),
    ];
    let opens_at = [took_effect, took_effect + AN_HOUR_SECS];

    for ((case, name, expected), opens) in rules.iter().zip(opens_at) {
        let opening = DateTime::from_timestamp(opens, 0).expect("a whole minute is an instant");
        let request = with_members(
            put_request(
                name,
                &Cadence::DailyAtTheStartTime.expression(opening, Tz::UTC),
                "PT1H",
            ),
            json!({
                "MuteTargets": {"AlarmNames": [alarm]},
                "StartDate": took_effect,
                "ExpireDate": took_effect + 86_400,
            }),
        );
        ok(&router, "PutAlarmMuteRule", &request).await;

        let read = ok(
            &router,
            "GetAlarmMuteRule",
            &json!({"AlarmMuteRuleName": name}),
        )
        .await;
        assert_eq!(
            text(&read, "Status").as_deref(),
            Some(*expected),
            "case {case:?}: a rule taking effect at {taking_effect} must read {expected:?}, \
             got {read}"
        );
        assert_eq!(
            read.get("StartDate").and_then(Value::as_f64),
            Some(as_secs(took_effect)),
            "case {case:?}: expected the StartDate it was written with, got {read}"
        );

        // A read REPORTS the status and never moves it, so reading again answers the same.
        let again = ok(
            &router,
            "GetAlarmMuteRule",
            &json!({"AlarmMuteRuleName": name}),
        )
        .await;
        assert_eq!(
            text(&again, "Status").as_deref(),
            Some(*expected),
            "case {case:?}: a second read must report the same status, got {again}"
        );
    }

    // The listing answers from the same reading, so it places each rule in the same bucket.
    for (filter, reported, withheld) in [
        (ACTIVE, rules[0].1, rules[1].1),
        (SCHEDULED, rules[1].1, rules[0].1),
    ] {
        let listed = ok(&router, "ListAlarmMuteRules", &json!({"Statuses": [filter]})).await;
        let arns = listed_arns(&listed);
        assert!(
            arns.contains(&rule_arn(DEFAULT_REGION, reported)),
            "the {filter} listing must report {reported:?}, got {arns:?}"
        );
        assert!(
            !arns.contains(&rule_arn(DEFAULT_REGION, withheld)),
            "the {filter} listing must not report {withheld:?}, got {arns:?}"
        );
    }

    // No rule here is past the date it is no longer evaluated, a whole day out.
    let listed = ok(
        &router,
        "ListAlarmMuteRules",
        &json!({"Statuses": [EXPIRED]}),
    )
    .await;
    let expired = listed_arns(&listed);
    for (_, name, _) in &rules {
        assert!(
            !expired.contains(&rule_arn(DEFAULT_REGION, name)),
            "the {EXPIRED} listing must report no rule still to be evaluated, got {expired:?}"
        );
    }

    // The rule that took effect a day ago on the same cadence is ACTIVE for that day's window too,
    // so the boundary this suite asserts is the window's and not the first day of the rule's life.
    let yesterday = took_effect - TimeDelta::days(1).num_seconds();
    let name = "first-window-reader-yesterday";
    let request = with_members(
        put_request(
            name,
            &Cadence::DailyAtTheStartTime.expression(taking_effect, Tz::UTC),
            "PT1H",
        ),
        json!({
            "MuteTargets": {"AlarmNames": [alarm]},
            "StartDate": yesterday,
            "ExpireDate": took_effect + 86_400,
        }),
    );
    ok(&router, "PutAlarmMuteRule", &request).await;
    let read = ok(
        &router,
        "GetAlarmMuteRule",
        &json!({"AlarmMuteRuleName": name}),
    )
    .await;
    assert_eq!(
        text(&read, "Status").as_deref(),
        Some(ACTIVE),
        "a rule that took effect a day before the window holding the clock must read {ACTIVE:?}, \
         got {read}"
    );
}
