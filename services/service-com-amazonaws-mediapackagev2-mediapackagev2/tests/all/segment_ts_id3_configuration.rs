// SPDX-License-Identifier: CC0-1.0

//! The packed-audio ID3 header settings of an origin endpoint's `Segment`, driven
//! end-to-end over HTTP through the same router the emulator boots and reusing the
//! restJson1 client in `channel_lifecycle`.
//!
//! The rule under test, asserted over a TABLE of inputs rather than over one request: a
//! member whose doc restricts ONE of its values to endpoints of a particular container
//! format under a parent channel of a particular input type is refused with the
//! `ValidationExceptionType` the model declares for the half that was missed whenever a
//! write names that value anywhere else, storing nothing; the member's other values are
//! accepted on any endpoint, and the value the model documents the service as supplying
//! inside the block is materialised by the write, so the create response, every later read
//! and an update that names no value all report one concrete value.
//!
//! The member, its values and both discriminators are the model's own:
//! `Segment$TsId3Configuration` ("It applies only to origin endpoints with a
//! `ContainerType` of `TS` on channels with an `InputType` of `HLS`"),
//! `TsId3Configuration$SampleAesAudioSetupInformationTag` ("`SEPARATE` … This is the
//! default" and "You can set `COMBINED_WITH_TIMESTAMP` only on origin endpoints with a
//! `ContainerType` of `TS` on channels with an `InputType` of `HLS`. Otherwise, the request
//! fails with a validation error. `SEPARATE` is accepted on any origin endpoint"), and
//! `TS_ID3_CONFIGURATION_INCOMPATIBLE_CONTAINER_TYPE` /
//! `TS_ID3_CONFIGURATION_INCOMPATIBLE_INPUT_TYPE` from `ValidationExceptionType`
//! (`smithy_query(query="shape", shape="Segment,TsId3Configuration,SampleAesAudioSetupInformationTag,ValidationExceptionType")`).
//!
//! Every row differs from the others along what the rule generalises over: the container
//! format the endpoint packages with (each of the three the model's `ContainerType` enum
//! names), the input type of the channel it hangs under, and whether the request names the
//! restricted value, the unrestricted one, an empty block or no block at all.

use serde_json::{json, Value};

use crate::channel_lifecycle::{at, Emulator};

/// The group every endpoint in this suite hangs under.
const GROUP: &str = "id3-group";

/// The channel whose ingest is the one the restricted layout is offered under, and the one
/// whose ingest is not — so the rows can span the parent half of the restriction.
const HLS_CHANNEL: &str = "id3-hls-channel";
const CMAF_CHANNEL: &str = "id3-cmaf-channel";

/// The `SampleAesAudioSetupInformationTag` the model restricts, and the one it accepts
/// everywhere.
const COMBINED: &str = "COMBINED_WITH_TIMESTAMP";
const SEPARATE: &str = "SEPARATE";

/// Where every projection of an endpoint reports the layout.
const TAG_POINTER: &str = "/Segment/TsId3Configuration/SampleAesAudioSetupInformationTag";

/// The `ValidationExceptionType` the model declares for the restricted layout asked for on
/// an endpoint whose container format packages no packed-audio segments.
const INCOMPATIBLE_CONTAINER_TYPE: &str = "TS_ID3_CONFIGURATION_INCOMPATIBLE_CONTAINER_TYPE";

/// And the one it declares for the same layout asked for under a channel of another ingest.
const INCOMPATIBLE_INPUT_TYPE: &str = "TS_ID3_CONFIGURATION_INCOMPATIBLE_INPUT_TYPE";

/// A create body for `container`, carrying the manifest family that container serves and
/// `segment` as its `Segment` — `Value::Null` for a request that names no segment at all.
fn endpoint_body(container: &str, segment: Value) -> Value {
    let mut body = json!({"ContainerType": container});
    // A TS container serves the HLS families, CMAF adds DASH and ISM serves MSS alone, and
    // an endpoint publishes at least one manifest.
    if container == "ISM" {
        body["MssManifests"] = json!([{"ManifestName": "index"}]);
    } else {
        body["HlsManifests"] = json!([{"ManifestName": "index"}]);
    }
    if !segment.is_null() {
        body["Segment"] = segment;
    }
    body
}

/// The `Segment` a row submits: an ID3 block carrying `tag`, or an EMPTY block when `tag`
/// is `None`.
fn segment_with_block(tag: Option<&str>) -> Value {
    let block = match tag {
        Some(tag) => json!({"SampleAesAudioSetupInformationTag": tag}),
        None => json!({}),
    };
    json!({"TsId3Configuration": block})
}

/// The `ValidationExceptionType` discriminator of an error envelope.
fn exception_type(body: &Value) -> &str {
    body.get("ValidationExceptionType")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// One row: the parents and the container format the endpoint is created with, the segment
/// it submits, and what the write must answer — the layout every projection reports, or
/// the discriminator the write is refused with.
struct Case {
    label: &'static str,
    channel: &'static str,
    container: &'static str,
    segment: Value,
    /// The layout every projection of the stored endpoint must report, `Value::Null` for
    /// an endpoint that carries no ID3 block at all. Read only on an accepted row.
    reported: Value,
    /// `None` on a row the service accepts; otherwise the `ValidationExceptionType` the
    /// refusal names.
    refused_as: Option<&'static str>,
}

fn cases() -> Vec<Case> {
    vec![
        // Accepted: the restricted layout on exactly the combination the model offers it on.
        Case {
            label: "TS container under an HLS channel asking for the combined tag",
            channel: HLS_CHANNEL,
            container: "TS",
            segment: segment_with_block(Some(COMBINED)),
            reported: json!(COMBINED),
            refused_as: None,
        },
        Case {
            label: "TS container under an HLS channel asking for the separate tag",
            channel: HLS_CHANNEL,
            container: "TS",
            segment: segment_with_block(Some(SEPARATE)),
            reported: json!(SEPARATE),
            refused_as: None,
        },
        // The service-applied value: a block with no member set reports the default.
        Case {
            label: "TS container under an HLS channel with an empty ID3 block",
            channel: HLS_CHANNEL,
            container: "TS",
            segment: segment_with_block(None),
            reported: json!(SEPARATE),
            refused_as: None,
        },
        Case {
            label: "CMAF container under a CMAF channel with an empty ID3 block",
            channel: CMAF_CHANNEL,
            container: "CMAF",
            segment: segment_with_block(None),
            reported: json!(SEPARATE),
            refused_as: None,
        },
        // No block configured, so none is invented.
        Case {
            label: "TS container under an HLS channel configuring no ID3 block",
            channel: HLS_CHANNEL,
            container: "TS",
            segment: json!({"SegmentName": "seg"}),
            reported: Value::Null,
            refused_as: None,
        },
        Case {
            label: "TS container under an HLS channel submitting no segment at all",
            channel: HLS_CHANNEL,
            container: "TS",
            segment: Value::Null,
            reported: Value::Null,
            refused_as: None,
        },
        // The unrestricted value, "accepted on any origin endpoint": every container
        // format, under either ingest.
        Case {
            label: "CMAF container under an HLS channel asking for the separate tag",
            channel: HLS_CHANNEL,
            container: "CMAF",
            segment: segment_with_block(Some(SEPARATE)),
            reported: json!(SEPARATE),
            refused_as: None,
        },
        Case {
            label: "ISM container under an HLS channel asking for the separate tag",
            channel: HLS_CHANNEL,
            container: "ISM",
            segment: segment_with_block(Some(SEPARATE)),
            reported: json!(SEPARATE),
            refused_as: None,
        },
        Case {
            label: "TS container under a CMAF channel asking for the separate tag",
            channel: CMAF_CHANNEL,
            container: "TS",
            segment: segment_with_block(Some(SEPARATE)),
            reported: json!(SEPARATE),
            refused_as: None,
        },
        // Refused on the container half: the endpoint packages no packed-audio segments.
        Case {
            label: "CMAF container under an HLS channel asking for the combined tag",
            channel: HLS_CHANNEL,
            container: "CMAF",
            segment: segment_with_block(Some(COMBINED)),
            reported: Value::Null,
            refused_as: Some(INCOMPATIBLE_CONTAINER_TYPE),
        },
        Case {
            label: "ISM container under an HLS channel asking for the combined tag",
            channel: HLS_CHANNEL,
            container: "ISM",
            segment: segment_with_block(Some(COMBINED)),
            reported: Value::Null,
            refused_as: Some(INCOMPATIBLE_CONTAINER_TYPE),
        },
        // Refused on the parent half: the right container, the wrong ingest.
        Case {
            label: "TS container under a CMAF channel asking for the combined tag",
            channel: CMAF_CHANNEL,
            container: "TS",
            segment: segment_with_block(Some(COMBINED)),
            reported: Value::Null,
            refused_as: Some(INCOMPATIBLE_INPUT_TYPE),
        },
        // Both halves missed: the endpoint's own member is reported first.
        Case {
            label: "CMAF container under a CMAF channel asking for the combined tag",
            channel: CMAF_CHANNEL,
            container: "CMAF",
            segment: segment_with_block(Some(COMBINED)),
            reported: Value::Null,
            refused_as: Some(INCOMPATIBLE_CONTAINER_TYPE),
        },
    ]
}

/// A channel group and one channel per input type the rows span.
async fn emulator_with_parents() -> Emulator {
    let emulator = Emulator::new();
    let (status, body) = emulator.create_group(GROUP, json!({})).await;
    assert_eq!(status, 200, "CreateChannelGroup expected 200, got {body}");
    for (channel, input_type) in [(HLS_CHANNEL, "HLS"), (CMAF_CHANNEL, "CMAF")] {
        let (status, body) = emulator
            .create_channel(GROUP, channel, json!({"InputType": input_type}))
            .await;
        assert_eq!(
            status, 200,
            "case {channel:?}: CreateChannel expected 200, got {status} {body}"
        );
    }
    emulator
}

/// RULE — `CreateOriginEndpoint` refuses the restricted layout with the discriminator the
/// model names for the half that was missed and stores nothing, accepts the unrestricted
/// one on any endpoint, and reports the layout it stored on the create response and on
/// every later read.
#[tokio::test]
async fn a_create_refuses_the_restricted_id3_layout_off_the_combination_that_carries_it() {
    let emulator = emulator_with_parents().await;

    for (index, case) in cases().into_iter().enumerate() {
        let label = case.label;
        let endpoint = format!("id3-ep-{index}");
        let body = endpoint_body(case.container, case.segment.clone());

        let (status, answer) = emulator
            .create_endpoint(GROUP, case.channel, &endpoint, body)
            .await;

        match case.refused_as {
            Some(expected_type) => {
                assert_eq!(
                    status, 400,
                    "case {label:?}: CreateOriginEndpoint expected 400, got {status} {answer}"
                );
                assert_eq!(
                    exception_type(&answer),
                    expected_type,
                    "case {label:?}: expected ValidationExceptionType {expected_type}, got \
                     {answer}"
                );
                // Nothing was stored, so the endpoint does not resolve.
                let (status, read) = emulator.get_endpoint(GROUP, case.channel, &endpoint).await;
                assert_eq!(
                    status, 404,
                    "case {label:?}: a refused create stores nothing, GetOriginEndpoint got \
                     {status} {read}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: CreateOriginEndpoint expected 200, got {status} {answer}"
                );
                let (status, read) = emulator.get_endpoint(GROUP, case.channel, &endpoint).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: GetOriginEndpoint expected 200, got {status} {read}"
                );
                for (projection, reported) in [
                    ("CreateOriginEndpoint", &answer),
                    ("GetOriginEndpoint", &read),
                ] {
                    let actual = at(reported, TAG_POINTER);
                    assert_eq!(
                        actual, case.reported,
                        "case {label:?}: {projection} {TAG_POINTER} expected {}, got {actual}",
                        case.reported
                    );
                }
            }
        }
    }
}

/// RULE, the update side — the same rule is read by the other writer of an endpoint's
/// segment, off the same combination: a refused layout leaves the stored one exactly as it
/// was, and because the model documents the setting as taking effect on the segments
/// written after the update, an accepted write REPLACES it.
#[tokio::test]
async fn an_update_is_held_to_the_same_rule_and_may_replace_an_accepted_layout() {
    let emulator = emulator_with_parents().await;
    let endpoint = "id3-updated-ep";
    // A TS container under the HLS channel, created with the unrestricted layout.
    let created_with = endpoint_body("TS", segment_with_block(Some(SEPARATE)));
    let (status, created) = emulator
        .create_endpoint(GROUP, HLS_CHANNEL, endpoint, created_with)
        .await;
    assert_eq!(
        status, 200,
        "CreateOriginEndpoint expected 200, got {status} {created}"
    );
    assert_eq!(
        at(&created, TAG_POINTER),
        json!(SEPARATE),
        "case \"created with the separate tag\": expected {SEPARATE}, got {created}"
    );

    // The setting is not immutable: this endpoint IS the combination the restricted layout
    // is offered on, so the update stores it.
    let (status, updated) = emulator
        .update_endpoint(
            GROUP,
            HLS_CHANNEL,
            endpoint,
            endpoint_body("TS", segment_with_block(Some(COMBINED))),
            &[],
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateOriginEndpoint expected 200, got {status} {updated}"
    );
    assert_eq!(
        at(&updated, TAG_POINTER),
        json!(COMBINED),
        "case \"an update naming the combined tag\": expected {COMBINED}, got {updated}"
    );

    // An update that names NO layout inside a configured block gets the service's own,
    // exactly as the create does.
    let (status, defaulted) = emulator
        .update_endpoint(
            GROUP,
            HLS_CHANNEL,
            endpoint,
            endpoint_body("TS", segment_with_block(None)),
            &[],
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateOriginEndpoint expected 200, got {status} {defaulted}"
    );
    assert_eq!(
        at(&defaulted, TAG_POINTER),
        json!(SEPARATE),
        "case \"an update naming no tag\": expected {SEPARATE}, got {defaulted}"
    );

    // And an endpoint under a channel whose ingest is not the one the layout is offered
    // under is refused on the update too, leaving its stored block untouched.
    let other = "id3-other-ingest-ep";
    let (status, created) = emulator
        .create_endpoint(
            GROUP,
            CMAF_CHANNEL,
            other,
            endpoint_body("TS", segment_with_block(Some(SEPARATE))),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateOriginEndpoint expected 200, got {status} {created}"
    );
    let (status, refused) = emulator
        .update_endpoint(
            GROUP,
            CMAF_CHANNEL,
            other,
            endpoint_body("TS", segment_with_block(Some(COMBINED))),
            &[],
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"an update under another ingest\": expected 400, got {status} {refused}"
    );
    assert_eq!(
        exception_type(&refused),
        INCOMPATIBLE_INPUT_TYPE,
        "case \"an update under another ingest\": expected ValidationExceptionType \
         {INCOMPATIBLE_INPUT_TYPE}, got {refused}"
    );
    let (status, read) = emulator.get_endpoint(GROUP, CMAF_CHANNEL, other).await;
    assert_eq!(
        status, 200,
        "GetOriginEndpoint expected 200, got {status} {read}"
    );
    assert_eq!(
        at(&read, TAG_POINTER),
        json!(SEPARATE),
        "case \"an update under another ingest\": a refused update must not move the stored \
         tag, got {read}"
    );
    assert_eq!(
        read["ETag"], created["ETag"],
        "case \"an update under another ingest\": a refused update must not rotate the \
         entity tag, got {} after {}",
        read["ETag"], created["ETag"]
    );
}
