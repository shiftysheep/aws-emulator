// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of `Job$ElementalInferenceConfiguration`.
//!
//! The rule every row below is one case of: a job reports, as the Elemental Inference
//! configuration used in it, each `ElementalInferenceFeature` its EFFECTIVE encoder
//! settings ask for — `SMART_CROP` when an output's video description selects Smart
//! Cropping as its `ScalingBehavior` ("Select Smart Cropping using Elemental Inference as
//! your scaling behavior to have Elemental Inference automatically crop your video") and
//! `SMART_SUBTITLE` when an output's caption description sources captions from Smart
//! subtitling ("Choose Smart subtitling (SMART_SUBTITLE) to have MediaConvert and Elemental
//! Inference generate subtitles automatically from an audio source that you specify") — and
//! reports no configuration at all for a job that asks for neither. The configuration is a
//! projection of the stored job, so every reader of the job reports the same value and
//! reading one never changes it.
//!
//! Each case drives the real restJson1 wire path through the router (the harness is the one
//! `job_lifecycle` builds), so what is asserted is the bytes a client would see.

use serde_json::{json, Value};
use service_com_amazonaws_mediaconvert_mediaconvert::ops::types::{
    CAPTION_SOURCE_VALUES, ELEMENTAL_INFERENCE_FEATURE_VALUES, SCALING_BEHAVIOR_VALUES,
};

use super::job_lifecycle::{Emulator, Reply, ROLE};

/// The `ElementalInferenceFeature` values, each a member of the model's own value set
/// ([`ELEMENTAL_INFERENCE_FEATURE_VALUES`], which [`assert_the_features_span_the_model`]
/// checks the table against).
const SMART_CROP: &str = "SMART_CROP";
const SMART_SUBTITLE: &str = "SMART_SUBTITLE";

/// The `ScalingBehavior` value that asks for Smart Cropping, and one that asks for nothing
/// — both members of `SCALING_BEHAVIOR_VALUES`, asserted by
/// [`assert_the_settings_are_published_values`].
const SCALING_SMART_CROP: &str = "SMART_CROP";
const SCALING_FIT: &str = "FIT";

/// The `CaptionSource` value that asks for Smart subtitling, and the other one the enum
/// declares, which asks for nothing.
const SOURCE_SMART_SUBTITLE: &str = "SMART_SUBTITLE";
const SOURCE_INPUT_CAPTION_SELECTOR: &str = "INPUT_CAPTION_SELECTOR";

/// Every feature the table expects somewhere is a published `ElementalInferenceFeature`,
/// and every published value is expected by some row: the class under test is the model's
/// own, so the suite can neither fall behind the value set nor invent a feature outside it.
fn assert_the_features_span_the_model(rows: &[Row]) {
    for feature in ELEMENTAL_INFERENCE_FEATURE_VALUES {
        assert!(
            rows.iter().any(|row| row.features.contains(feature)),
            "the table must cover the ElementalInferenceFeature value {feature:?}, and \
             covers only {:?}",
            rows.iter().map(|row| row.features).collect::<Vec<_>>()
        );
    }
    for row in rows {
        for feature in row.features {
            assert!(
                ELEMENTAL_INFERENCE_FEATURE_VALUES.contains(feature),
                "case {:?}: {feature:?} is not an ElementalInferenceFeature value \
                 ({ELEMENTAL_INFERENCE_FEATURE_VALUES:?})",
                row.case
            );
        }
    }
}

/// The settings values the rows state really are values their own enums declare, so no row
/// asks the service about a value the model does not have.
fn assert_the_settings_are_published_values() {
    for value in [SCALING_SMART_CROP, SCALING_FIT] {
        assert!(
            SCALING_BEHAVIOR_VALUES.contains(&value),
            "{value:?} is not a ScalingBehavior value ({SCALING_BEHAVIOR_VALUES:?})"
        );
    }
    for value in [SOURCE_SMART_SUBTITLE, SOURCE_INPUT_CAPTION_SELECTOR] {
        assert!(
            CAPTION_SOURCE_VALUES.contains(&value),
            "{value:?} is not a CaptionSource value ({CAPTION_SOURCE_VALUES:?})"
        );
    }
    // Every published `CaptionSource` is stated by some row, so the table spans that enum
    // too rather than only the value that asks for a feature.
    for value in CAPTION_SOURCE_VALUES {
        assert!(
            [SOURCE_SMART_SUBTITLE, SOURCE_INPUT_CAPTION_SELECTOR].contains(value),
            "the suite must state the CaptionSource value {value:?}"
        );
    }
}

/// One row: the outputs a job's settings carry, and the features the job must then report.
struct Row {
    case: &'static str,
    /// The `CreatePreset` body this row needs first, if any — a preset contributes the very
    /// members an output states inline, so a row can ask for a feature through one.
    preset: Option<Value>,
    /// The `OutputGroups` of the job's `Settings`.
    output_groups: Value,
    /// The features the job must report, in `ElementalInferenceFeature` order. Empty means
    /// the job reports no `elementalInferenceConfiguration` at all.
    features: &'static [&'static str],
}

/// One `FILE_GROUP_SETTINGS` output group holding `outputs`.
fn file_group(outputs: Value) -> Value {
    json!({
        "name": "File Group",
        "outputs": outputs,
        "outputGroupSettings": {
            "type": "FILE_GROUP_SETTINGS",
            "fileGroupSettings": { "destination": "s3://example-bucket/out/" }
        }
    })
}

/// An output written in the MP4 container, with whatever else `extra` states merged onto
/// it.
fn output(name_modifier: &str, extra: Value) -> Value {
    let mut output = json!({
        "nameModifier": name_modifier,
        "containerSettings": { "container": "MP4" }
    });
    for (member, value) in extra.as_object().into_iter().flatten() {
        output[member] = value.clone();
    }
    output
}

/// The rows: a job that asks for neither feature, a job asking for each feature on its own,
/// a job asking for both — once through two outputs of one group and once through two
/// output groups — a job whose feature comes from the PRESET its output names rather than
/// from members it states itself, and a job that states both settings at values which ask
/// for nothing, so the table spans how a job can reach each feature rather than one way of
/// reaching one.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an output that states neither setting",
            preset: None,
            output_groups: json!([file_group(json!([output("_plain", json!({}))]))]),
            features: &[],
        },
        Row {
            case: "both settings at values that ask for nothing",
            preset: None,
            output_groups: json!([file_group(json!([output(
                "_none",
                json!({
                    "videoDescription": { "scalingBehavior": SCALING_FIT },
                    "captionDescriptions": [{
                        "source": SOURCE_INPUT_CAPTION_SELECTOR,
                        "captionSelectorName": "Captions Selector 1",
                    }],
                })
            )]))]),
            features: &[],
        },
        Row {
            case: "an output whose video description selects Smart Cropping",
            preset: None,
            output_groups: json!([file_group(json!([output(
                "_crop",
                json!({ "videoDescription": { "scalingBehavior": SCALING_SMART_CROP } })
            )]))]),
            features: &[SMART_CROP],
        },
        Row {
            case: "an output whose caption description sources Smart subtitling",
            preset: None,
            output_groups: json!([file_group(json!([output(
                "_subs",
                json!({
                    "captionDescriptions": [{
                        "source": SOURCE_SMART_SUBTITLE,
                        "audioSourceNames": ["Audio Selector 1"],
                    }],
                })
            )]))]),
            features: &[SMART_SUBTITLE],
        },
        Row {
            case: "one output asking for each feature, in one group",
            preset: None,
            output_groups: json!([file_group(json!([
                output(
                    "_both_subs",
                    json!({
                        "captionDescriptions": [{ "source": SOURCE_SMART_SUBTITLE }],
                    })
                ),
                output(
                    "_both_crop",
                    json!({ "videoDescription": { "scalingBehavior": SCALING_SMART_CROP } })
                ),
            ]))]),
            features: &[SMART_CROP, SMART_SUBTITLE],
        },
        Row {
            case: "one output asking for each feature, in two output groups",
            preset: None,
            output_groups: json!([
                file_group(json!([output(
                    "_split_crop",
                    json!({ "videoDescription": { "scalingBehavior": SCALING_SMART_CROP } })
                )])),
                file_group(json!([output(
                    "_split_subs",
                    json!({
                        "captionDescriptions": [{ "source": SOURCE_SMART_SUBTITLE }],
                    })
                )])),
            ]),
            features: &[SMART_CROP, SMART_SUBTITLE],
        },
        Row {
            case: "an output whose named preset selects Smart Cropping",
            preset: Some(json!({
                "name": "smart-crop-preset",
                "settings": {
                    "containerSettings": { "container": "MP4" },
                    "videoDescription": { "scalingBehavior": SCALING_SMART_CROP },
                }
            })),
            output_groups: json!([file_group(json!([json!({
                "nameModifier": "_preset",
                "preset": "smart-crop-preset",
            })]))]),
            features: &[SMART_CROP],
        },
        Row {
            case: "an output whose named preset selects no Elemental Inference feature",
            preset: Some(json!({
                "name": "plain-preset",
                "settings": {
                    "containerSettings": { "container": "MP4" },
                    "videoDescription": { "scalingBehavior": SCALING_FIT },
                }
            })),
            output_groups: json!([file_group(json!([json!({
                "nameModifier": "_plain_preset",
                "preset": "plain-preset",
            })]))]),
            features: &[],
        },
    ]
}

/// The `elementalInferenceConfiguration` of one `Job` projection, or `Value::Null` when it
/// is absent.
fn configuration_of(view: &Value) -> &Value {
    view.pointer("/elementalInferenceConfiguration")
        .unwrap_or(&Value::Null)
}

/// Assert one projection reports exactly `features`, and nothing for `feeds`: no Elemental
/// Inference feed exists in this emulator, so a job never reports one as created during it.
fn assert_configuration(case: &str, where_from: &str, view: &Value, features: &[&str]) {
    let got = configuration_of(view);
    if features.is_empty() {
        assert_eq!(
            got,
            &Value::Null,
            "case {case:?}: a job that asks for no Elemental Inference feature must report \
             no elementalInferenceConfiguration in the {where_from} projection, got {got} \
             in {view}"
        );
        return;
    }
    assert_eq!(
        got.pointer("/features").unwrap_or(&Value::Null),
        &json!(features),
        "case {case:?}: expected features {features:?} in the {where_from} projection, got \
         {got} in {view}"
    );
    assert_eq!(
        got.pointer("/feeds"),
        None,
        "case {case:?}: the {where_from} projection must report no feeds, because no \
         Elemental Inference feed was created, got {got}"
    );
}

/// The projection of the job `id` in a reply carrying a `jobs` list.
fn job_in(case: &str, where_from: &str, reply: &Reply, id: &str) -> Value {
    reply
        .at("/jobs")
        .as_array()
        .into_iter()
        .flatten()
        .find(|job| job.pointer("/id").and_then(Value::as_str) == Some(id))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the {where_from} projection must carry the job {id:?}, got {}",
                reply.body
            )
        })
}

/// Every way a job's settings can ask Elemental Inference for a feature reports exactly the
/// features asked for, and every reader of the job — `CreateJob`, `GetJob`, `ListJobs` and
/// `SearchJobs` — reports that same configuration.
#[tokio::test]
async fn a_job_reports_the_elemental_inference_features_its_settings_use() {
    assert_the_settings_are_published_values();
    let rows = rows();
    assert_the_features_span_the_model(&rows);

    let emulator = Emulator::new();

    for (index, row) in rows.into_iter().enumerate() {
        if let Some(preset) = row.preset {
            let created = emulator.create_preset(preset.clone()).await;
            assert_eq!(
                created.status, 201,
                "case {:?}: the row's preset must be created, got {} with body {}",
                row.case, created.status, created.body
            );
        }

        let created = emulator
            .create_job(json!({
                "role": ROLE,
                "settings": {
                    "inputs": [{
                        "fileInput": format!("s3://example-bucket/in/inference-{index}.mp4"),
                    }],
                    "outputGroups": row.output_groups,
                },
            }))
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected HTTP 201, got {} with body {}",
            row.case, created.status, created.body
        );
        let id = created.string("/job/id");

        let fetched = emulator.get_job(&id).await;
        let listed = emulator.send("GET", "/2017-08-29/jobs", None).await;
        let searched = emulator.send("GET", "/2017-08-29/search", None).await;

        for (where_from, view) in [
            ("create", created.at("/job").clone()),
            ("get", fetched.at("/job").clone()),
            ("list", job_in(row.case, "list", &listed, &id)),
            ("search", job_in(row.case, "search", &searched, &id)),
        ] {
            assert_configuration(row.case, where_from, &view, row.features);
        }
    }
}

/// A preset's caption descriptions are `CaptionDescriptionPreset`, which carries no
/// `Source` member — so Smart subtitling can only ever be asked for by the OUTPUT, and a
/// preset that carries captions asks for no feature. Reading the job twice reports the same
/// configuration both times, because the configuration is a projection of stored settings
/// and reading one changes nothing.
#[tokio::test]
async fn a_presets_captions_ask_for_nothing_and_repeated_reads_agree() {
    let emulator = Emulator::new();

    let created = emulator
        .create_preset(json!({
            "name": "captions-preset",
            "settings": {
                "containerSettings": { "container": "MP4" },
                "captionDescriptions": [{ "languageCode": "FRA" }],
            }
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "the preset must be created, got {} with body {}",
        created.status, created.body
    );

    let created = emulator
        .create_job(json!({
            "role": ROLE,
            "settings": {
                "inputs": [{ "fileInput": "s3://example-bucket/in/captions-preset.mp4" }],
                "outputGroups": [file_group(json!([
                    json!({ "nameModifier": "_captions", "preset": "captions-preset" }),
                    output(
                        "_crop",
                        json!({ "videoDescription": { "scalingBehavior": SCALING_SMART_CROP } })
                    ),
                ]))],
            },
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201, got {} with body {}",
        created.status, created.body
    );
    let id = created.string("/job/id");
    // Only the output's own Smart Cropping is asked for: the preset's captions state no
    // source, because the shape a preset carries has none.
    assert_configuration(
        "a preset's captions beside an output's Smart Cropping",
        "create",
        created.at("/job"),
        &[SMART_CROP],
    );

    let first = emulator.get_job(&id).await;
    let second = emulator.get_job(&id).await;
    assert_eq!(
        configuration_of(first.at("/job")),
        configuration_of(second.at("/job")),
        "reading the job must not change its elementalInferenceConfiguration, got {} then {}",
        first.body,
        second.body
    );
    assert_configuration(
        "a preset's captions beside an output's Smart Cropping",
        "second get",
        second.at("/job"),
        &[SMART_CROP],
    );
}
