// SPDX-License-Identifier: CC0-1.0

//! What the remaining members of a submitted DASH manifest configuration are judged against
//! before an origin endpoint is stored with them, driven end-to-end over HTTP through the
//! harness `dash_manifest_dvb_and_availability` drives the family's other rules through —
//! every row through BOTH writers of an endpoint, so a refused create mints nothing and a
//! refused update leaves the stored endpoint and its entity tag as they were.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than over one recorded
//! request:
//!
//! 1. A `UtcTiming` block names a `TimingSource` exactly when its `TimingMode` reads the UTC
//!    time from one: the mode that carries the time in the manifest itself (`UTC_DIRECT`)
//!    may not be given a source, and every other mode must be. The model names a
//!    `ValidationExceptionType` for each half — `DIRECT_MODE_WITH_TIMING_SOURCE` and
//!    `TIMING_SOURCE_MISSING` — and `DashUtcTimingMode` declares `HTTP_HEAD`, `HTTP_ISO`,
//!    `HTTP_XSDATE` and `UTC_DIRECT` (`smithy_query(query="shape",
//!    shape="ValidationExceptionType,DashUtcTimingMode,DashUtcTiming")`).
//! 2. A `PeriodTriggers` list does not name `NONE` — the value that leaves "the manifest
//!    contained all in one period" — together with a trigger that breaks the manifest into
//!    periods; the model names `PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES` for
//!    that combination, and `DashPeriodTrigger` declares `AVAILS`, `DRM_KEY_ROTATION`,
//!    `SOURCE_CHANGES`, `SOURCE_DISRUPTIONS` and `NONE`.
//! 3. A `MinUpdatePeriodSeconds` is at least the segment target duration the SAME write
//!    materialises for the endpoint, whether the request named that duration or the service
//!    applied its own; the model names
//!    `UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION` for a shorter one.
//!
//! The rows differ along what each rule generalises over: which timing mode is named and
//! whether a source sits beside it, where `NONE` sits in the trigger list and which other
//! trigger it is named with, the segment target duration the period is judged against
//! (including the bound itself and one second either side), and the list position of the
//! DASH manifest the offending member sits on.

use serde_json::{json, Value};

use crate::channel_lifecycle::{at, error_type, Emulator};
use crate::dash_manifest_dvb_and_availability::{
    dash_member, drive, endpoint_with_dash, Case, Expected,
};

/// The `ValidationExceptionType` values the model names for the three rules, from
/// `smithy_query(query="shape", shape="ValidationExceptionType")`.
const DIRECT_MODE_WITH_TIMING_SOURCE: &str = "DIRECT_MODE_WITH_TIMING_SOURCE";
const TIMING_SOURCE_MISSING: &str = "TIMING_SOURCE_MISSING";
const PERIOD_TRIGGERS_NONE_WITH_ADDITIONAL: &str =
    "PERIOD_TRIGGERS_NONE_SPECIFIED_WITH_ADDITIONAL_VALUES";
const UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION: &str =
    "UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION";

/// The one `DashUtcTimingMode` value that publishes the UTC time in the manifest itself;
/// the other three are the methods a player reads it from a source with.
const UTC_DIRECT: &str = "UTC_DIRECT";

/// A URL shaped like the `TimingSource` a player reads the time from, inside the member's
/// `@length(1, 1024)`.
const TIMING_SOURCE: &str = "https://time.example.com/utc";

/// The sentences the two halves of rule 1 state.
fn direct_mode_requirement() -> String {
    "Member must not name a timing source when its timing mode carries the UTC time in the \
     manifest itself"
        .to_string()
}

fn missing_source_requirement() -> String {
    "Member must name a timing source when its timing mode reads the UTC time from one"
        .to_string()
}

/// A DASH manifest set of one manifest carrying `extra` beside its required name.
fn one_dash_manifest(extra: Value) -> Value {
    let mut manifest = json!({"ManifestName": "dash"});
    for (key, value) in extra.as_object().expect("the extra members are an object") {
        manifest[key] = value.clone();
    }
    endpoint_with_dash(json!([manifest]))
}

/// The rows about rule 1 — the UTC timing block's mode and source.
fn utc_timing_cases() -> Vec<Case> {
    // Every mode `DashUtcTimingMode` declares that reads the time from a source, so the
    // "missing source" half is asserted on each of them rather than on the one the issue
    // cited (`smithy_query(query="shape", shape="DashUtcTimingMode")`).
    let fetching_modes = ["HTTP_HEAD", "HTTP_ISO", "HTTP_XSDATE"];
    let member = dash_member(0, "utcTiming");
    let mut cases = vec![
        Case {
            label: "the direct mode carrying a timing source".to_string(),
            body: one_dash_manifest(json!({
                "UtcTiming": {"TimingMode": UTC_DIRECT, "TimingSource": TIMING_SOURCE},
            })),
            expected: Expected::Refused {
                exception_type: DIRECT_MODE_WITH_TIMING_SOURCE,
                member: member.clone(),
                requirement: direct_mode_requirement(),
            },
        },
        Case {
            label: "the direct mode alone, which needs no source".to_string(),
            body: one_dash_manifest(json!({"UtcTiming": {"TimingMode": UTC_DIRECT}})),
            expected: Expected::Stored(vec![
                (
                    "/DashManifests/0/UtcTiming/TimingMode".to_string(),
                    json!(UTC_DIRECT),
                ),
                (
                    "/DashManifests/0/UtcTiming/TimingSource".to_string(),
                    Value::Null,
                ),
            ]),
        },
        Case {
            label: "a timing source with no mode beside it: the rule relates nothing"
                .to_string(),
            body: one_dash_manifest(json!({"UtcTiming": {"TimingSource": TIMING_SOURCE}})),
            expected: Expected::Stored(vec![(
                "/DashManifests/0/UtcTiming/TimingSource".to_string(),
                json!(TIMING_SOURCE),
            )]),
        },
        Case {
            label: "no UTC timing block at all".to_string(),
            body: one_dash_manifest(json!({"MinBufferTimeSeconds": 4})),
            expected: Expected::Stored(vec![
                ("/DashManifests/0/UtcTiming".to_string(), Value::Null),
                (
                    "/DashManifests/0/MinBufferTimeSeconds".to_string(),
                    json!(4),
                ),
            ]),
        },
        Case {
            label: "the offending block on the SECOND DASH manifest, while the first is \
                    consistent"
                .to_string(),
            body: endpoint_with_dash(json!([
                {
                    "ManifestName": "good",
                    "UtcTiming": {"TimingMode": "HTTP_ISO", "TimingSource": TIMING_SOURCE},
                },
                {"ManifestName": "bad", "UtcTiming": {"TimingMode": "HTTP_ISO"}},
            ])),
            expected: Expected::Refused {
                exception_type: TIMING_SOURCE_MISSING,
                member: dash_member(1, "utcTiming"),
                requirement: missing_source_requirement(),
            },
        },
    ];
    for mode in fetching_modes {
        cases.push(Case {
            label: format!("{mode} with no timing source"),
            body: one_dash_manifest(json!({"UtcTiming": {"TimingMode": mode}})),
            expected: Expected::Refused {
                exception_type: TIMING_SOURCE_MISSING,
                member: member.clone(),
                requirement: missing_source_requirement(),
            },
        });
        cases.push(Case {
            label: format!("{mode} with the timing source it reads the time from"),
            body: one_dash_manifest(json!({
                "UtcTiming": {"TimingMode": mode, "TimingSource": TIMING_SOURCE},
            })),
            expected: Expected::Stored(vec![
                (
                    "/DashManifests/0/UtcTiming/TimingMode".to_string(),
                    json!(mode),
                ),
                (
                    "/DashManifests/0/UtcTiming/TimingSource".to_string(),
                    json!(TIMING_SOURCE),
                ),
            ]),
        });
    }
    cases
}

/// The sentence rule 2 states.
fn period_triggers_requirement() -> String {
    "Member must not name NONE together with another period trigger".to_string()
}

/// The rows about rule 2 — the period trigger list.
fn period_trigger_cases() -> Vec<Case> {
    let member = dash_member(0, "periodTriggers");
    let refused = || Expected::Refused {
        exception_type: PERIOD_TRIGGERS_NONE_WITH_ADDITIONAL,
        member: member.clone(),
        requirement: period_triggers_requirement(),
    };
    vec![
        Case {
            label: "NONE first, beside a trigger".to_string(),
            body: one_dash_manifest(json!({"PeriodTriggers": ["NONE", "AVAILS"]})),
            expected: refused(),
        },
        Case {
            label: "NONE last, beside a trigger the issue did not cite".to_string(),
            body: one_dash_manifest(json!({"PeriodTriggers": ["SOURCE_DISRUPTIONS", "NONE"]})),
            expected: refused(),
        },
        Case {
            label: "NONE in the middle of three triggers".to_string(),
            body: one_dash_manifest(json!({
                "PeriodTriggers": ["DRM_KEY_ROTATION", "NONE", "SOURCE_CHANGES"],
            })),
            expected: refused(),
        },
        Case {
            label: "NONE alone, which is what the member means by one period".to_string(),
            body: one_dash_manifest(json!({"PeriodTriggers": ["NONE"]})),
            expected: Expected::Stored(vec![(
                "/DashManifests/0/PeriodTriggers".to_string(),
                json!(["NONE"]),
            )]),
        },
        Case {
            label: "every trigger that is not NONE, together".to_string(),
            body: one_dash_manifest(json!({
                "PeriodTriggers": ["AVAILS", "DRM_KEY_ROTATION", "SOURCE_CHANGES"],
            })),
            expected: Expected::Stored(vec![(
                "/DashManifests/0/PeriodTriggers".to_string(),
                json!(["AVAILS", "DRM_KEY_ROTATION", "SOURCE_CHANGES"]),
            )]),
        },
        Case {
            label: "an EMPTY trigger list, which the member's `@length(0, 100)` admits"
                .to_string(),
            body: one_dash_manifest(json!({"PeriodTriggers": []})),
            expected: Expected::Stored(vec![(
                "/DashManifests/0/PeriodTriggers".to_string(),
                json!([]),
            )]),
        },
        Case {
            label: "NONE beside a trigger on the SECOND DASH manifest".to_string(),
            body: endpoint_with_dash(json!([
                {"ManifestName": "good", "PeriodTriggers": ["AVAILS"]},
                {"ManifestName": "bad", "PeriodTriggers": ["AVAILS", "NONE"]},
            ])),
            expected: Expected::Refused {
                exception_type: PERIOD_TRIGGERS_NONE_WITH_ADDITIONAL,
                member: dash_member(1, "periodTriggers"),
                requirement: period_triggers_requirement(),
            },
        },
    ]
}

/// The sentence rule 3 states.
fn update_period_requirement() -> String {
    "Member must have value greater than or equal to the segment target duration".to_string()
}

/// An endpoint body whose segment names `duration` as its target duration and whose single
/// DASH manifest asks players to refetch every `period` seconds.
fn endpoint_with_update_period(duration: Option<i32>, period: i32) -> Value {
    let mut body = one_dash_manifest(json!({"MinUpdatePeriodSeconds": period}));
    if let Some(duration) = duration {
        body["Segment"] = json!({"SegmentDurationSeconds": duration});
    }
    body
}

/// The rows about rule 3 — the minimum update period against the segment target duration.
///
/// The durations are inside `Segment$SegmentDurationSeconds`'s own `@range(1, 30)` and the
/// periods inside `MinUpdatePeriodSeconds`'s `@range(1, 3600)`
/// (`smithy_query(query="shape", shape="Segment,CreateDashManifestConfiguration")`), with
/// both published segment-duration bounds among the rows.
fn update_period_cases() -> Vec<Case> {
    let member = dash_member(0, "minUpdatePeriodSeconds");
    let refused = || Expected::Refused {
        exception_type: UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION,
        member: member.clone(),
        requirement: update_period_requirement(),
    };
    let stored = |period: i32| {
        Expected::Stored(vec![(
            "/DashManifests/0/MinUpdatePeriodSeconds".to_string(),
            json!(period),
        )])
    };
    vec![
        Case {
            label: "a one-second refetch on 30-second segments".to_string(),
            body: endpoint_with_update_period(Some(30), 1),
            expected: refused(),
        },
        Case {
            label: "one second below the 30-second segment duration".to_string(),
            body: endpoint_with_update_period(Some(30), 29),
            expected: refused(),
        },
        Case {
            label: "the 30-second segment duration itself, the published upper bound of the \
                    duration"
                .to_string(),
            body: endpoint_with_update_period(Some(30), 30),
            expected: stored(30),
        },
        Case {
            label: "one second above the 30-second segment duration".to_string(),
            body: endpoint_with_update_period(Some(30), 31),
            expected: stored(31),
        },
        Case {
            label: "one second below a 10-second segment duration".to_string(),
            body: endpoint_with_update_period(Some(10), 9),
            expected: refused(),
        },
        Case {
            label: "a 3600-second refetch, the member's published upper bound, on 10-second \
                    segments"
                .to_string(),
            body: endpoint_with_update_period(Some(10), 3600),
            expected: stored(3600),
        },
        Case {
            label: "a one-second refetch on one-second segments, the published lower bound \
                    of both"
                .to_string(),
            body: endpoint_with_update_period(Some(1), 1),
            expected: stored(1),
        },
        Case {
            label: "no minimum update period at all: the rule constrains nothing, and the \
                    service applies its own period"
                .to_string(),
            body: one_dash_manifest(json!({"MinBufferTimeSeconds": 2})),
            // What the service applies to a manifest that named no period; the applied
            // settings of the DASH family are the subject of
            // `crate::dash_manifest_service_applied_settings`, which pins each of them.
            expected: Expected::Stored(vec![(
                "/DashManifests/0/MinUpdatePeriodSeconds".to_string(),
                json!(2),
            )]),
        },
        Case {
            label: "the offending period on the SECOND DASH manifest".to_string(),
            body: json!({
                "ContainerType": "CMAF",
                "Segment": {"SegmentDurationSeconds": 20},
                "DashManifests": [
                    {"ManifestName": "good", "MinUpdatePeriodSeconds": 20},
                    {"ManifestName": "bad", "MinUpdatePeriodSeconds": 19},
                ],
            }),
            expected: Expected::Refused {
                exception_type: UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION,
                member: dash_member(1, "minUpdatePeriodSeconds"),
                requirement: update_period_requirement(),
            },
        },
    ]
}

/// RULE — a DASH manifest's `UtcTiming` names a timing source exactly when its timing mode
/// reads the UTC time from one, for every mode the model declares; a block whose halves
/// disagree is refused with the discriminator the model names for that half, and nothing is
/// stored.
#[tokio::test]
async fn a_utc_timing_block_names_a_source_exactly_when_its_mode_reads_one() {
    drive("dash-utc", utc_timing_cases()).await;
}

/// RULE — a DASH manifest's `PeriodTriggers` does not name the value that asks for one
/// period together with a trigger that breaks the manifest into periods, wherever in the
/// list it sits and whichever manifest of the set carries it.
#[tokio::test]
async fn period_triggers_do_not_name_none_together_with_a_trigger() {
    drive("dash-periods", period_trigger_cases()).await;
}

/// RULE — a DASH manifest's `MinUpdatePeriodSeconds` is at least the segment target duration
/// the write materialises for the endpoint; a shorter one is refused with the model's own
/// discriminator and nothing is stored.
#[tokio::test]
async fn a_minimum_update_period_is_at_least_the_segment_target_duration() {
    drive("dash-update-period", update_period_cases()).await;
}

/// RULE — the duration a minimum update period is judged against is the one the SAME write
/// materialises, so an endpoint whose request named no segment configuration at all is
/// judged against the duration the service applies and REPORTS: a period one second below
/// the reported duration is refused and the reported duration itself is stored. Read off the
/// endpoint's own response rather than off a constant, so the rule stays stated against what
/// the service materialises.
#[tokio::test]
async fn a_minimum_update_period_is_judged_against_the_duration_the_write_materialises() {
    let emulator = Emulator::new();
    let group = "dash-materialised-group";
    let channel = "dash-materialised-channel";
    let (status, answer) = emulator.create_group(group, json!({})).await;
    assert_eq!(
        status, 200,
        "CreateChannelGroup expected 200, got {status} {answer}"
    );
    let (status, answer) = emulator
        .create_channel(group, channel, json!({"InputType": "CMAF"}))
        .await;
    assert_eq!(
        status, 200,
        "CreateChannel expected 200, got {status} {answer}"
    );

    // What the service applies when the request names no segment configuration at all.
    let (status, baseline) = emulator
        .create_endpoint(group, channel, "materialised", one_dash_manifest(json!({})))
        .await;
    assert_eq!(
        status, 200,
        "the baseline create expected 200, got {status} {baseline}"
    );
    let applied = at(&baseline, "/Segment/SegmentDurationSeconds")
        .as_i64()
        .expect("every origin endpoint reports a segment target duration");
    assert!(
        applied > 1,
        "the applied segment target duration must leave a shorter period to refuse, got \
         {applied}"
    );

    let (status, refusal) = emulator
        .create_endpoint(
            group,
            channel,
            "below",
            one_dash_manifest(json!({"MinUpdatePeriodSeconds": applied - 1})),
        )
        .await;
    assert_eq!(
        status, 400,
        "a period below the applied duration expected 400, got {status} {refusal}"
    );
    assert_eq!(
        error_type(&refusal),
        "ValidationException",
        "a period below the applied duration expected ValidationException, got {refusal}"
    );
    assert_eq!(
        at(&refusal, "/ValidationExceptionType"),
        json!(UPDATE_PERIOD_SMALLER_THAN_SEGMENT_DURATION),
        "a period below the applied duration expected the model's own discriminator, got \
         {refusal}"
    );
    let (status, read) = emulator.get_endpoint(group, channel, "below").await;
    assert_eq!(
        status, 404,
        "a refused create must mint nothing, got {status} {read}"
    );

    let (status, created) = emulator
        .create_endpoint(
            group,
            channel,
            "at-the-bound",
            one_dash_manifest(json!({"MinUpdatePeriodSeconds": applied})),
        )
        .await;
    assert_eq!(
        status, 200,
        "a period at the applied duration expected 200, got {status} {created}"
    );
    assert_eq!(
        at(&created, "/DashManifests/0/MinUpdatePeriodSeconds"),
        json!(applied),
        "a period at the applied duration must be stored, got {created}"
    );
}
