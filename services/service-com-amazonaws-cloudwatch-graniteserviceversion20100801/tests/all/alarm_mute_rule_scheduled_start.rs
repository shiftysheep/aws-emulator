// SPDX-License-Identifier: CC0-1.0

//! The instant an alarm mute rule BEGINS muting: the SCHEDULED→ACTIVE boundary its stored
//! `StartDate` names.
//!
//! THE RULE: a mute rule's reported status is decided on each read from the rule's own stored
//! schedule and window boundaries against the clock alone — a rule whose `StartDate` has not been
//! reached has no window open yet, so it is "SCHEDULED: The mute rule is configured and will become
//! active in the future" and mutes nothing, it is "ACTIVE: The mute rule is currently muting alarm
//! actions" only once a window the schedule opens after that instant holds the clock, and it is
//! "EXPIRED: The mute rule has passed its expiration date" from its `ExpireDate` on
//! (`GetAlarmMuteRule`). The status is never frozen at the instant of the write.
//!
//! Two tests pin it. The first drives the one status reading every mute-rule reader and the mute
//! question share, with the CLOCK as its parameter, so the whole SCHEDULED → ACTIVE → EXPIRED walk
//! of one stored rule is asserted — down to the millisecond before the rule takes effect — without
//! any test waiting for an instant to arrive. The second drives the readers over the wire, where a
//! rule still to take effect and a rule that took effect long ago are written side by side.
//!
//! Rows span what the rule generalises over: the cadence the schedule opens its windows on, how
//! long a window stays open, which time zone it is read in, and how far ahead the rule takes
//! effect — a minute, five minutes, an hour, a day, a month. The recorded case — a rule read before
//! its `StartDate` has come — is one row among them.

use ::chrono::Utc;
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

/// One mute rule a row writes, stated relative to the whole minute the test starts in.
#[derive(Debug, Clone)]
struct Window {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The schedule expression, in the recurring form: a one-time schedule carries its single
    /// window inside the expression and is refused a `StartDate` of its own, so only the recurring
    /// form has one to be judged against.
    expression: &'static str,
    /// How long a window of it stays open (`Schedule$Duration`). At least as long as the cadence
    /// above, so the rule's windows tile the timeline from the first one that opens: what a probe
    /// after the `StartDate` asserts is then that boundary and not which window the instant it is
    /// taken at happens to fall in.
    duration: &'static str,
    /// The zone its windows are read in (`Schedule$Timezone`), or none, which means UTC.
    timezone: Option<&'static str>,
    /// How far ahead of that minute the rule takes effect, in seconds
    /// (`PutAlarmMuteRuleInput$StartDate`) — a whole number of minutes, the granularity a mute
    /// window's boundaries are stated at.
    start_offset_secs: i64,
    /// How long after the rule takes effect this row probes for a window holding the clock: an
    /// instant inside the first window the schedule opens after that boundary.
    active_offset_secs: i64,
    /// How long after the rule takes effect it is no longer evaluated
    /// (`PutAlarmMuteRuleInput$ExpireDate`), in whole minutes as well.
    expire_offset_secs: i64,
}

/// The rules every row of this suite reads.
fn windows() -> Vec<Window> {
    vec![
        Window {
            case: "a window opening every minute, five minutes before the rule takes effect",
            expression: "cron(* * * * *)",
            duration: "PT15M",
            timezone: None,
            start_offset_secs: 300,
            active_offset_secs: 61,
            expire_offset_secs: 86_400,
        },
        Window {
            case: "the shortest window a schedule may state, taking effect next minute",
            expression: "cron(* * * * *)",
            duration: "PT1M",
            timezone: Some("UTC"),
            start_offset_secs: 60,
            active_offset_secs: 90,
            expire_offset_secs: 3_600,
        },
        Window {
            case: "an hourly window read in a zone ahead of UTC, taking effect in an hour",
            expression: "cron(0 * * * *)",
            duration: "PT1H",
            timezone: Some("Asia/Tokyo"),
            start_offset_secs: 3_600,
            active_offset_secs: 7_200,
            expire_offset_secs: 864_000,
        },
        Window {
            case: "a five-minute cadence read in a zone behind UTC",
            expression: "cron(*/5 * * * *)",
            duration: "PT15M",
            timezone: Some("America/Los_Angeles"),
            start_offset_secs: 600,
            active_offset_secs: 900,
            expire_offset_secs: 86_400,
        },
        Window {
            case: "a daily window read in a zone ahead of UTC, taking effect tomorrow",
            expression: "cron(30 2 * * *)",
            duration: "P1D",
            timezone: Some("Asia/Tokyo"),
            start_offset_secs: 86_400,
            active_offset_secs: 172_800,
            expire_offset_secs: 864_000,
        },
        Window {
            case: "a maintenance window booked a month out",
            expression: "cron(* * * * *)",
            duration: "PT15M",
            timezone: None,
            start_offset_secs: 2_592_000,
            active_offset_secs: 61,
            expire_offset_secs: 86_400,
        },
    ]
}

/// The `PutAlarmMuteRule` request for `window`, named `name`, targeting `alarm`, taking effect at
/// `start` and no longer evaluated from `expire`.
fn rule_request(name: &str, alarm: &str, window: &Window, start: i64, expire: i64) -> Value {
    let mut request = with_members(
        put_request(name, window.expression, window.duration),
        json!({
            "MuteTargets": {"AlarmNames": [alarm]},
            "StartDate": start,
            "ExpireDate": expire,
        }),
    );
    if let Some(timezone) = window.timezone {
        request["Rule"]["Schedule"]["Timezone"] = json!(timezone);
    }
    request
}

/// `secs` as the clock measures it.
#[allow(clippy::cast_precision_loss)]
fn as_secs(secs: i64) -> f64 {
    secs as f64
}

/// Where this row's probes stand relative to the instant the rule takes effect, and the status each
/// instant is owed: SCHEDULED at every instant before the boundary, whatever the schedule, since no
/// window of the rule can have opened yet; ACTIVE inside the first window that opens after it; and
/// EXPIRED from the instant the rule is no longer evaluated on, the boundary itself included.
fn probes(window: &Window) -> Vec<(f64, &'static str)> {
    let expire = as_secs(window.expire_offset_secs);
    vec![
        (-86_400.0, SCHEDULED),
        (-60.0, SCHEDULED),
        (-1.0, SCHEDULED),
        (-0.001, SCHEDULED),
        (as_secs(window.active_offset_secs), ACTIVE),
        (expire, EXPIRED),
        (expire + 0.001, EXPIRED),
        (expire + 86_400.0, EXPIRED),
    ]
}

#[tokio::test]
async fn a_mute_rule_is_scheduled_until_its_start_date_and_mutes_nothing_before_it() {
    let (router, engine) = build_router_with_engine();
    let floor = minute_aligned(Utc::now());
    let state = cloudwatch::state::service_state(&*engine).expect("the CloudWatch store exists");

    for (index, window) in windows().iter().enumerate() {
        let case = window.case;
        let name = format!("scheduled-start-{index}");
        let alarm = format!("scheduled-start-alarm-{index}");
        let start = floor + window.start_offset_secs;
        let expire = start + window.expire_offset_secs;

        ok(&router, "PutMetricAlarm", &put_alarm(&alarm)).await;
        ok(
            &router,
            "PutAlarmMuteRule",
            &rule_request(&name, &alarm, window, start, expire),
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
            // The same reading answers whether the rule is muting that alarm's actions, so a rule
            // that has not taken effect suppresses nothing.
            assert_eq!(
                muting.as_deref() == Some(name.as_str()),
                expected == ACTIVE,
                "case {case:?} at {offset} s from its StartDate: expected the rule to mute the \
                 alarm only while it is {ACTIVE}, got {muting:?} beside status {status:?}"
            );
        }
    }
}

/// How far ahead of the clock the rule that has NOT taken effect states its `StartDate`: enough
/// whole minutes that the instant stays ahead of the clock for as long as this suite runs, so the
/// row asserts the boundary rather than racing it.
const TAKES_EFFECT_AHEAD_SECS: i64 = 300;

/// How far back the companion rule took effect: long enough that every row's schedule has opened a
/// window since, and — because each row's window stays open at least as long as its cadence — the
/// newest of those windows holds the clock's own instant.
const TOOK_EFFECT_SECS: i64 = -864_000;

/// How far ahead both rules of a row are no longer evaluated, so what the clock makes of them is
/// decided by their `StartDate` and not by an expiry that has already come.
const NO_LONGER_EVALUATED_SECS: i64 = 2_592_000;

#[tokio::test]
async fn every_reader_reports_a_rule_whose_start_date_is_still_ahead_as_scheduled() {
    let router = build_router();
    let floor = minute_aligned(Utc::now());

    // Two rules per row, differing only in where their `StartDate` sits: a whole minute still ahead
    // of the clock, and one long past.
    let mut booked: Vec<String> = Vec::new();
    let mut live: Vec<String> = Vec::new();
    for (index, window) in windows().iter().enumerate() {
        let case = window.case;
        let alarm = format!("scheduled-reader-alarm-{index}");
        ok(&router, "PutMetricAlarm", &put_alarm(&alarm)).await;

        for (suffix, start, expected) in [
            ("booked", floor + TAKES_EFFECT_AHEAD_SECS, SCHEDULED),
            ("live", floor + TOOK_EFFECT_SECS, ACTIVE),
        ] {
            let name = format!("scheduled-reader-{index}-{suffix}");
            ok(
                &router,
                "PutAlarmMuteRule",
                &rule_request(
                    &name,
                    &alarm,
                    window,
                    start,
                    floor + NO_LONGER_EVALUATED_SECS,
                ),
            )
            .await;

            let read = ok(
                &router,
                "GetAlarmMuteRule",
                &json!({"AlarmMuteRuleName": name}),
            )
            .await;
            assert_eq!(
                text(&read, "Status").as_deref(),
                Some(expected),
                "case {case:?} ({suffix}): expected status {expected:?}, got {read}"
            );
            assert_eq!(
                read.get("StartDate").and_then(Value::as_f64),
                Some(as_secs(start)),
                "case {case:?} ({suffix}): expected the StartDate it was written with, got {read}"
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
                Some(expected),
                "case {case:?} ({suffix}): a second read must report the same status, got {again}"
            );

            if expected == SCHEDULED {
                booked.push(name);
            } else {
                live.push(name);
            }
        }
    }

    // No rule of this suite is past the date it is no longer evaluated, so that bucket holds none
    // of them.
    let listed = ok(
        &router,
        "ListAlarmMuteRules",
        &json!({"Statuses": [EXPIRED]}),
    )
    .await;
    let expired_arns = listed_arns(&listed);
    for name in booked.iter().chain(live.iter()) {
        assert!(
            !expired_arns.contains(&rule_arn(DEFAULT_REGION, name)),
            "the {EXPIRED} listing must report no rule still to be evaluated, got {expired_arns:?}"
        );
    }

    // The listing answers from the same reading, so it places each rule in the same bucket.
    for (filter, reported, withheld) in [(SCHEDULED, &booked, &live), (ACTIVE, &live, &booked)] {
        let listed = ok(&router, "ListAlarmMuteRules", &json!({"Statuses": [filter]})).await;
        let arns = listed_arns(&listed);
        for name in reported {
            assert!(
                arns.contains(&rule_arn(DEFAULT_REGION, name)),
                "the {filter} listing must report {name:?}, got {arns:?}"
            );
        }
        for name in withheld {
            assert!(
                !arns.contains(&rule_arn(DEFAULT_REGION, name)),
                "the {filter} listing must not report {name:?}, got {arns:?}"
            );
        }
    }
}
