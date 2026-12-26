// SPDX-License-Identifier: CC0-1.0

//! The settings MediaPackage APPLIES to a submitted DASH or MSS manifest configuration that
//! names none, driven end-to-end over HTTP through the router the emulator boots, with the
//! client from `channel_lifecycle.rs`.
//!
//! The rule under test, asserted over a TABLE of manifest configurations rather than over
//! one recorded request: a manifest member the create shape leaves optional but the packager
//! still has to settle is materialised ONCE, by the write, from the submitted value or the
//! service's own — so the create response, the read and a later update all report the same
//! concrete value, and a manifest that NAMED a value is reported as it named it.
//!
//! The members the DASH family settles this way are `MinUpdatePeriodSeconds`,
//! `MinBufferTimeSeconds`, `SegmentTemplateFormat`, `PeriodTriggers`, `Compactness` and
//! `AudioTimelinePattern`, and the MSS family settles `ManifestLayout`
//! (`smithy_query(query="shape", shape="CreateDashManifestConfiguration,
//! GetDashManifestConfiguration,CreateMssManifestConfiguration,
//! GetMssManifestConfiguration")`); the window, the URI path type, the bandwidth reporting
//! mode and the `availabilityStartTime` block are settled the same way and are covered next
//! door, in [`crate::server_materialised_members`] and
//! [`crate::dash_availability_start_time`].
//!
//! The rows differ along what the rule generalises over: whether the member is named or
//! absent, which value of the member's own catalogue is named (each enum's values come from
//! the model — `DashCompactness` STANDARD | NONE, `DashAudioTimelinePattern` NONE |
//! PATTERNED, `DashSegmentTemplateFormat` NUMBER_WITH_TIMELINE, `MssManifestLayout` FULL |
//! COMPACT, `DashPeriodTrigger` AVAILS | DRM_KEY_ROTATION | SOURCE_CHANGES |
//! SOURCE_DISRUPTIONS | NONE), where a named timing value sits in the member's published
//! range, how many manifests the set carries and which of them named the member, and which
//! manifest FAMILY the manifest belongs to — the families that do not model these members
//! report none of them.

use serde_json::{json, Value};

use crate::channel_lifecycle::{at, Emulator};

/// One row: an origin endpoint body, and what every reporting path must say about it.
struct Case {
    label: &'static str,
    /// The create (and update) body, whose container type decides which families it may
    /// carry.
    body: fn() -> Value,
    /// JSON pointers into the reported endpoint, with the value each must report.
    expected: Vec<(&'static str, Value)>,
}

/// The settings the service applies to a DASH manifest configuration that names none, as
/// the response reports them.
fn applied_dash_settings(index: usize) -> Vec<(String, Value)> {
    vec![
        (
            format!("/DashManifests/{index}/MinUpdatePeriodSeconds"),
            json!(2),
        ),
        (
            format!("/DashManifests/{index}/MinBufferTimeSeconds"),
            json!(5),
        ),
        (
            format!("/DashManifests/{index}/SegmentTemplateFormat"),
            json!("NUMBER_WITH_TIMELINE"),
        ),
        (
            format!("/DashManifests/{index}/PeriodTriggers"),
            json!(["AVAILS", "DRM_KEY_ROTATION", "SOURCE_CHANGES", "SOURCE_DISRUPTIONS"]),
        ),
        (
            format!("/DashManifests/{index}/Compactness"),
            json!("STANDARD"),
        ),
        (
            format!("/DashManifests/{index}/AudioTimelinePattern"),
            json!("NONE"),
        ),
    ]
}

/// The rows.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a bare DASH manifest: every setting is the service's own",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [{"ManifestName": "dash"}],
                })
            },
            expected: Vec::new(),
        },
        Case {
            label: "every setting named, each one a value the service does not apply itself",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [{
                        "ManifestName": "dash",
                        // The published upper bound of the period's `@range(1, 3600)`, and
                        // the lower bound of the buffer time's `@range(0, 3600)`.
                        "MinUpdatePeriodSeconds": 3600,
                        "MinBufferTimeSeconds": 0,
                        "SegmentTemplateFormat": "NUMBER_WITH_TIMELINE",
                        "PeriodTriggers": ["NONE"],
                        "Compactness": "NONE",
                        "AudioTimelinePattern": "PATTERNED",
                    }],
                })
            },
            expected: vec![
                ("/DashManifests/0/MinUpdatePeriodSeconds", json!(3600)),
                ("/DashManifests/0/MinBufferTimeSeconds", json!(0)),
                (
                    "/DashManifests/0/SegmentTemplateFormat",
                    json!("NUMBER_WITH_TIMELINE"),
                ),
                ("/DashManifests/0/PeriodTriggers", json!(["NONE"])),
                ("/DashManifests/0/Compactness", json!("NONE")),
                ("/DashManifests/0/AudioTimelinePattern", json!("PATTERNED")),
            ],
        },
        Case {
            label: "the other end of each published timing range, with an EMPTY trigger \
                    list: a list the request named is kept as named, empty or not",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [{
                        "ManifestName": "dash",
                        // At the segment target duration the service applies, which is the
                        // smallest period such an endpoint accepts, and at the buffer
                        // time's published upper bound.
                        "MinUpdatePeriodSeconds": 6,
                        "MinBufferTimeSeconds": 3600,
                        "PeriodTriggers": [],
                    }],
                })
            },
            expected: vec![
                ("/DashManifests/0/MinUpdatePeriodSeconds", json!(6)),
                ("/DashManifests/0/MinBufferTimeSeconds", json!(3600)),
                ("/DashManifests/0/PeriodTriggers", json!([])),
                // The settings this manifest did NOT name are still the service's own.
                ("/DashManifests/0/Compactness", json!("STANDARD")),
                ("/DashManifests/0/AudioTimelinePattern", json!("NONE")),
            ],
        },
        Case {
            label: "three DASH manifests: a bare one, one naming every setting, and one \
                    naming a single trigger",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "DashManifests": [
                        {"ManifestName": "bare"},
                        {
                            "ManifestName": "named",
                            "MinUpdatePeriodSeconds": 30,
                            "MinBufferTimeSeconds": 12,
                            "PeriodTriggers": ["SOURCE_DISRUPTIONS"],
                            "Compactness": "NONE",
                            "AudioTimelinePattern": "PATTERNED",
                        },
                        {"ManifestName": "triggered", "PeriodTriggers": ["DRM_KEY_ROTATION"]},
                    ],
                })
            },
            expected: vec![
                ("/DashManifests/1/MinUpdatePeriodSeconds", json!(30)),
                ("/DashManifests/1/MinBufferTimeSeconds", json!(12)),
                (
                    "/DashManifests/1/PeriodTriggers",
                    json!(["SOURCE_DISRUPTIONS"]),
                ),
                ("/DashManifests/1/Compactness", json!("NONE")),
                ("/DashManifests/1/AudioTimelinePattern", json!("PATTERNED")),
                (
                    "/DashManifests/2/PeriodTriggers",
                    json!(["DRM_KEY_ROTATION"]),
                ),
                ("/DashManifests/2/MinUpdatePeriodSeconds", json!(2)),
                ("/DashManifests/2/MinBufferTimeSeconds", json!(5)),
                ("/DashManifests/2/Compactness", json!("STANDARD")),
            ],
        },
        Case {
            label: "a bare MSS manifest: the layout is the service's own",
            body: || {
                json!({
                    "ContainerType": "ISM",
                    "MssManifests": [{"ManifestName": "mss"}],
                })
            },
            expected: vec![("/MssManifests/0/ManifestLayout", json!("FULL"))],
        },
        Case {
            label: "two MSS manifests, one naming the compact layout",
            body: || {
                json!({
                    "ContainerType": "ISM",
                    "MssManifests": [
                        {"ManifestName": "compact", "ManifestLayout": "COMPACT"},
                        {"ManifestName": "bare"},
                    ],
                })
            },
            expected: vec![
                ("/MssManifests/0/ManifestLayout", json!("COMPACT")),
                ("/MssManifests/1/ManifestLayout", json!("FULL")),
            ],
        },
        Case {
            label: "DASH beside the families that model none of these members",
            body: || {
                json!({
                    "ContainerType": "CMAF",
                    "HlsManifests": [{"ManifestName": "hls"}],
                    "LowLatencyHlsManifests": [{"ManifestName": "ll"}],
                    "DashManifests": [{"ManifestName": "dash"}],
                })
            },
            expected: vec![
                ("/HlsManifests/0/MinBufferTimeSeconds", Value::Null),
                ("/HlsManifests/0/PeriodTriggers", Value::Null),
                ("/LowLatencyHlsManifests/0/Compactness", Value::Null),
                ("/LowLatencyHlsManifests/0/ManifestLayout", Value::Null),
            ],
        },
    ]
}

/// What a row expects of a reported endpoint: the pointers it names, plus the applied DASH
/// settings for every DASH manifest member it left bare.
fn expectations(case: &Case) -> Vec<(String, Value)> {
    let named: Vec<(String, Value)> = case
        .expected
        .iter()
        .map(|(pointer, value)| ((*pointer).to_string(), value.clone()))
        .collect();
    let dash_manifests = (case.body)()["DashManifests"]
        .as_array()
        .map_or(0, Vec::len);
    let mut all = named.clone();
    for index in 0..dash_manifests {
        for (pointer, value) in applied_dash_settings(index) {
            // A setting the row already states for this manifest was NAMED by the request;
            // every other one is the service's own.
            if !named.iter().any(|(stated, _)| *stated == pointer) {
                all.push((pointer, value));
            }
        }
    }
    all
}

/// RULE — every manifest setting the service settles is materialised by the write and
/// reported identically by the create, the read and a later update; a setting the request
/// named is reported as named.
#[tokio::test]
async fn a_manifest_reports_the_settings_the_write_materialised() {
    let emulator = Emulator::new();
    let group = "applied-group";
    let channel = "applied-channel";
    assert_eq!(emulator.create_group(group, json!({})).await.0, 200);
    assert_eq!(
        emulator.create_channel(group, channel, json!({})).await.0,
        200
    );

    for (index, case) in cases().into_iter().enumerate() {
        let label = case.label;
        let name = format!("applied-{index}");
        let (status, created) = emulator
            .create_endpoint(group, channel, &name, (case.body)())
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateOriginEndpoint expected 200, got {status} {created}"
        );
        let (status, read) = emulator.get_endpoint(group, channel, &name).await;
        assert_eq!(
            status, 200,
            "case {label:?}: GetOriginEndpoint expected 200, got {status} {read}"
        );
        let (status, updated) = emulator
            .update_endpoint(group, channel, &name, (case.body)(), &[])
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: UpdateOriginEndpoint expected 200, got {status} {updated}"
        );

        for (pointer, expected) in expectations(&case) {
            for (reporter, answer) in [
                ("CreateOriginEndpoint", &created),
                ("GetOriginEndpoint", &read),
                ("UpdateOriginEndpoint", &updated),
            ] {
                assert_eq!(
                    at(answer, &pointer),
                    expected,
                    "case {label:?}: {reporter} {pointer} expected {expected}, got {} in \
                     {answer}",
                    at(answer, &pointer)
                );
            }
        }
    }
}
