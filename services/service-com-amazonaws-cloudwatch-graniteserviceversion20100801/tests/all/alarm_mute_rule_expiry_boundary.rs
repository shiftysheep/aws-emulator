// SPDX-License-Identifier: CC0-1.0

//! The instant an alarm mute rule stops muting: the ACTIVE→EXPIRED boundary its stored
//! `ExpireDate` names.
//!
//! THE RULE: a mute rule's reported status is decided on each read from the stored `ExpireDate`
//! and the clock alone — the rule "expires and is no longer evaluated" from that instant on
//! (`GetAlarmMuteRuleOutput$ExpireDate`), so a read taken strictly BEFORE it reports the status of
//! the window holding that instant and a read taken AT OR AFTER it reports "EXPIRED: The mute rule
//! has passed its expiration date and will no longer become active" (`GetAlarmMuteRule`), with no
//! settling span between the two.
//!
//! Two tests pin it. The first drives the one status reading every mute-rule reader and the mute
//! question share, with the CLOCK as its parameter, so the boundary is asserted at the second and
//! at the millisecond on either side of it without any test waiting for an instant to arrive. The
//! second drives the readers over the wire, where a rule whose `ExpireDate` has come and a rule
//! whose `ExpireDate` is still ahead are written side by side.
//!
//! Rows span what the rule generalises over: which expression states the rule's windows, how long
//! a window stays open, which time zone it is read in, whether the write bounded the rule with a
//! `StartDate`, and whether the `ExpireDate` sits in the past, a minute ahead or a day away. The
//! recorded case — a window boundary one minute ahead of a rule that took effect two minutes
//! ago — is one row among them.

use ::chrono::Utc;
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;
use smithy_server_runtime::MultiServiceRouter;

use crate::alarm_mute_rules::{
    listed_arns, minute_aligned, put_alarm, put_request, rule_arn, text, with_members,
};
use crate::harness::{build_router, build_router_with_engine, ok, DEFAULT_REGION};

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
    /// window inside the expression and is refused a window boundary of its own, so only the
    /// recurring form has an `ExpireDate` to be judged against.
    expression: &'static str,
    /// How long a window of it stays open (`Schedule$Duration`).
    duration: &'static str,
    /// The zone its windows are read in (`Schedule$Timezone`), or none, which means UTC.
    timezone: Option<&'static str>,
    /// Where the instant the rule takes effect sits, in seconds from that minute
    /// (`PutAlarmMuteRuleInput$StartDate`), or none for a rule that "takes effect immediately upon
    /// creation".
    start_offset_secs: Option<i64>,
    /// Where the instant the rule is no longer evaluated sits, in seconds from that minute — a
    /// whole number of minutes, the granularity a mute window's boundaries are stated at.
    expire_offset_secs: i64,
}

/// Where the clock stands relative to a rule's `ExpireDate`, and the status that instant is owed.
///
/// ACTIVE at every instant strictly before it — a window of every row below holds those instants,
/// and each row's rule has taken effect by the earliest of them — and EXPIRED from the boundary
/// second on, the boundary itself included.
const PROBES: [(f64, &str); 7] = [
    (-60.0, ACTIVE),
    (-1.0, ACTIVE),
    (-0.001, ACTIVE),
    (0.0, EXPIRED),
    (0.001, EXPIRED),
    (1.0, EXPIRED),
    (86_400.0, EXPIRED),
];

/// The rules every row of this suite reads: schedules whose windows abut or overlap, so that what
/// a probe before the boundary asserts is the `ExpireDate` and not which window the instant it is
/// taken at happens to fall in.
fn windows() -> Vec<Window> {
    vec![
        Window {
            case: "a window opening every minute, expiring at the next minute",
            expression: "cron(* * * * *)",
            duration: "PT15M",
            timezone: None,
            start_offset_secs: Some(-120),
            expire_offset_secs: 60,
        },
        Window {
            case: "the shortest window a schedule may state, with no start date",
            expression: "cron(* * * * *)",
            duration: "PT1M",
            timezone: None,
            start_offset_secs: None,
            expire_offset_secs: 60,
        },
        Window {
            case: "an hourly window read in a zone ahead of UTC",
            expression: "cron(0 * * * *)",
            duration: "PT1H",
            timezone: Some("Asia/Tokyo"),
            start_offset_secs: Some(-3_600),
            expire_offset_secs: 180,
        },
        Window {
            case: "a five-minute cadence read in a zone behind UTC",
            expression: "cron(*/5 * * * *)",
            duration: "PT15M",
            timezone: Some("America/Los_Angeles"),
            start_offset_secs: Some(-7_200),
            expire_offset_secs: 300,
        },
        Window {
            case: "an expire date that has already come",
            expression: "cron(* * * * *)",
            duration: "PT15M",
            timezone: Some("UTC"),
            start_offset_secs: Some(-36_000),
            expire_offset_secs: -300,
        },
        Window {
            case: "an expire date a day away",
            expression: "cron(* * * * *)",
            duration: "PT1H",
            timezone: None,
            start_offset_secs: Some(-3_600),
            expire_offset_secs: 86_400,
        },
    ]
}

/// The `PutAlarmMuteRule` request for `window`, named `name`, targeting `alarm`, stated relative to
/// the whole minute `floor` and expiring at `expire`.
fn rule_request(name: &str, alarm: &str, window: &Window, floor: i64, expire: i64) -> Value {
    let mut request = with_members(
        put_request(name, window.expression, window.duration),
        json!({"MuteTargets": {"AlarmNames": [alarm]}, "ExpireDate": expire}),
    );
    if let Some(timezone) = window.timezone {
        request["Rule"]["Schedule"]["Timezone"] = json!(timezone);
    }
    if let Some(start) = window.start_offset_secs {
        request["StartDate"] = json!(floor + start);
    }
    request
}

/// The ARN of the metric alarm `name`, as a client reads it: the Region a mute rule's own Region is
/// compared against when the mute question is asked about that alarm.
async fn alarm_arn(router: &MultiServiceRouter, name: &str) -> String {
    let described = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    let arn = text(&described["MetricAlarms"][0], "AlarmArn").unwrap_or_default();
    assert!(
        !arn.is_empty(),
        "the alarm {name:?} must report its ARN, got {described}"
    );
    arn
}

/// `secs` as the clock measures it.
#[allow(clippy::cast_precision_loss)]
fn as_secs(secs: i64) -> f64 {
    secs as f64
}

#[tokio::test]
async fn a_mute_rules_expiry_is_decided_by_its_expire_date_and_the_clock_alone() {
    let (router, engine) = build_router_with_engine();
    let floor = minute_aligned(Utc::now());
    let state = cloudwatch::state::service_state(&*engine).expect("the CloudWatch store exists");

    for (index, window) in windows().iter().enumerate() {
        let case = window.case;
        let name = format!("expiry-boundary-{index}");
        let alarm = format!("expiry-boundary-alarm-{index}");
        let expire = floor + window.expire_offset_secs;

        ok(&router, "PutMetricAlarm", &put_alarm(&alarm)).await;
        let alarm_arn = alarm_arn(&router, &alarm).await;
        ok(
            &router,
            "PutAlarmMuteRule",
            &rule_request(&name, &alarm, window, floor, expire),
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

        for (offset, expected) in PROBES {
            let at = as_secs(expire) + offset;
            let (status, muting) = {
                let store = state.lock();
                (
                    cloudwatch::state::alarm_mute_rule_status(&configuration, at),
                    store.muting_alarm_mute_rule(&alarm, Some(&alarm_arn), at),
                )
            };
            assert_eq!(
                status, expected,
                "case {case:?} at {offset} s from its ExpireDate: expected status {expected:?}, \
                 got {status:?}"
            );
            // The same reading answers whether the rule is muting that alarm's actions, so the
            // mute a client observes lapses at the instant the reported status does.
            assert_eq!(
                muting.as_deref() == Some(name.as_str()),
                expected == ACTIVE,
                "case {case:?} at {offset} s from its ExpireDate: expected the rule to mute the \
                 alarm only while it is {ACTIVE}, got {muting:?} beside status {status:?}"
            );
        }
    }
}

/// How far ahead the rule that has NOT lapsed states its `ExpireDate`: enough whole minutes that
/// the instant stays ahead of the clock for as long as this suite runs, so the row asserts the
/// boundary rather than racing it.
const STILL_AHEAD_SECS: i64 = 300;

/// How far back the rules of the wire test take effect, so a window of each is open at the clock's
/// own instant and the rule still ahead of its boundary is the one the clock makes ACTIVE.
const TOOK_EFFECT_SECS: i64 = -3_600;

#[tokio::test]
async fn every_reader_reports_a_rule_whose_expire_date_has_come_as_expired() {
    let router = build_router();
    let floor = minute_aligned(Utc::now());

    // Two rules per row, differing only in where their `ExpireDate` sits: the whole minute this
    // test started in, which the clock has already reached, and a whole minute still ahead of it.
    let mut lapsed: Vec<String> = Vec::new();
    let mut live: Vec<String> = Vec::new();
    for (index, window) in windows().iter().enumerate() {
        let case = window.case;
        let alarm = format!("expiry-reader-alarm-{index}");
        ok(&router, "PutMetricAlarm", &put_alarm(&alarm)).await;
        let took_effect = Window {
            start_offset_secs: Some(TOOK_EFFECT_SECS),
            ..window.clone()
        };

        for (suffix, expire, expected) in [
            ("lapsed", floor, EXPIRED),
            ("live", floor + STILL_AHEAD_SECS, ACTIVE),
        ] {
            let name = format!("expiry-reader-{index}-{suffix}");
            ok(
                &router,
                "PutAlarmMuteRule",
                &rule_request(&name, &alarm, &took_effect, floor, expire),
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
                read.get("ExpireDate").and_then(Value::as_f64),
                Some(as_secs(expire)),
                "case {case:?} ({suffix}): expected the ExpireDate it was written with, got {read}"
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

            if expected == EXPIRED {
                lapsed.push(name);
            } else {
                live.push(name);
            }
        }
    }

    // The listing answers from the same reading, so it places each rule in the same bucket.
    for (filter, reported, withheld) in [(EXPIRED, &lapsed, &live), (ACTIVE, &live, &lapsed)] {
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
