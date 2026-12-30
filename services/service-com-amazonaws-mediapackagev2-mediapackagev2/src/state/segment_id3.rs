// SPDX-License-Identifier: CC0-1.0

//! The packed-audio ID3 header settings of an origin endpoint's `Segment`: the value the
//! service applies inside a configured block, and what a submitted value is judged
//! against.
//!
//! A third sibling of the two modules holding the rest of the same segment's rules. The
//! restriction here is on a member's VALUE rather than on the member being present — the
//! way [`segment_audio_rendition_group_violation`] is for the audio rendition group — but
//! it reads TWO facts outside the segment rather than one: the container format the
//! endpoint packages with and the input type of the channel it hangs under, and the model
//! declares a `ValidationExceptionType` for each half. Both writers of an endpoint's
//! segment read these rules, so a stored tag and a refused one can never disagree.

use super::*;

/// The member path a refusal of the setup-information tag names, as a validation message
/// paths it (lowerCamel, as on the wire).
const SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG_MEMBER: &str =
    "segment.tsId3Configuration.sampleAesAudioSetupInformationTag";

/// What the setting is called in the sentence either of its refusals states.
const SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG_LABEL: &str = "SampleAesAudioSetupInformationTag";

/// The `ContainerType` whose endpoints package MPEG-2 transport streams, from the model's
/// `ContainerType` enum — the one container format that carries packed-audio segments, and
/// so the only one the restricted tag layout can be asked for on.
pub const CONTAINER_TYPE_TS: &str = "TS";

/// The `InputType` whose channels ingest HTTP live streaming, from the model's `InputType`
/// enum — the ingest the restricted tag layout is documented as available under.
pub const INPUT_TYPE_HLS: &str = "HLS";

/// The `SampleAesAudioSetupInformationTag` the service applies inside a configured ID3
/// block whose request named no value: the member's doc states `SEPARATE` is "the
/// default", which puts the audio setup information in its own ID3 tag after the one that
/// carries the transport stream timestamp.
pub const DEFAULT_SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG: &str = "SEPARATE";

/// The `SampleAesAudioSetupInformationTag` value the model restricts to one container
/// format and one parent input type: "You can set `COMBINED_WITH_TIMESTAMP` only on origin
/// endpoints with a `ContainerType` of `TS` on channels with an `InputType` of `HLS`.
/// Otherwise, the request fails with a validation error. `SEPARATE` is accepted on any
/// origin endpoint."
///
/// The VALUE half of a member restriction, like the refused audio rendition group of
/// [`segment_audio_rendition_group_violation`] and
/// [`MULTIVIEW_REFUSED_OUTPUT_LOCKING_MODE`]: the member itself is carried by every
/// endpoint that configures the block, at one of its two values only away from that
/// combination.
const RESTRICTED_SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG: &str = "COMBINED_WITH_TIMESTAMP";

/// The `ValidationExceptionType` the model declares for the restricted tag layout asked
/// for on an endpoint whose container format packages no packed-audio segments, from the
/// model's `ValidationExceptionType` enum.
pub const VALIDATION_TS_ID3_CONFIGURATION_INCOMPATIBLE_CONTAINER_TYPE: &str =
    "TS_ID3_CONFIGURATION_INCOMPATIBLE_CONTAINER_TYPE";

/// The `ValidationExceptionType` the model declares for the same layout asked for under a
/// channel whose ingest is not the one it is available for, from the same enum.
pub const VALIDATION_TS_ID3_CONFIGURATION_INCOMPATIBLE_INPUT_TYPE: &str =
    "TS_ID3_CONFIGURATION_INCOMPATIBLE_INPUT_TYPE";

/// The refusal a segment earns for asking for the restricted packed-audio ID3 tag layout
/// on an endpoint the model does not offer it on, or `None` when the request names no
/// value, names the unrestricted one, or names the restricted one on the combination that
/// carries it.
///
/// The container format is read first because it is what the endpoint IS — a required
/// member of the request itself — and the parent channel's ingest second, so a request
/// that misses on both is told about its own member before being told about its parent.
/// Decided from the request, the container type and the parent input type alone, so both
/// writers settle it before the block is materialised
/// ([`materialized_ts_id3_configuration`]) and stored.
pub fn segment_ts_id3_configuration_violation(
    segment: Option<&Segment>,
    container: &str,
    input_type: &str,
) -> Option<ValidationException> {
    let submitted = segment?
        .ts_id3_configuration
        .as_ref()?
        .sample_aes_audio_setup_information_tag
        .as_deref()?;
    if submitted != RESTRICTED_SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG {
        return None;
    }
    if container != CONTAINER_TYPE_TS {
        return Some(validation_failed(
            SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG_MEMBER,
            &format!(
                "{SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG_LABEL} can't be \
                 {RESTRICTED_SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG} when the origin \
                 endpoint ContainerType is {container}. {CHECK_THE_VALUE}"
            ),
            VALIDATION_TS_ID3_CONFIGURATION_INCOMPATIBLE_CONTAINER_TYPE,
        ));
    }
    (input_type != INPUT_TYPE_HLS).then(|| {
        validation_failed(
            SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG_MEMBER,
            &format!(
                "{SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG_LABEL} can't be \
                 {RESTRICTED_SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG} when the channel \
                 InputType is {input_type}. {CHECK_THE_VALUE}"
            ),
            VALIDATION_TS_ID3_CONFIGURATION_INCOMPATIBLE_INPUT_TYPE,
        )
    })
}

/// The packed-audio ID3 block an origin endpoint is stored with: the submitted one with
/// the layout the service applies ([`DEFAULT_SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG`])
/// when the request named none, and `None` for an endpoint that configured no block at
/// all.
///
/// The same rule the segment's other optional blocks are materialised by
/// ([`materialized_scte`], [`materialized_encryption`]): a block the request did not
/// configure is not invented, and a block it DID configure reports every member the model
/// documents the service as supplying inside it — so the create response, every later read
/// and an update that names no layout all report one concrete value.
pub fn materialized_ts_id3_configuration(
    submitted: Option<TsId3Configuration>,
) -> Option<TsId3Configuration> {
    let mut configuration = submitted?;
    configuration.sample_aes_audio_setup_information_tag = Some(
        configuration
            .sample_aes_audio_setup_information_tag
            .unwrap_or_else(|| DEFAULT_SAMPLE_AES_AUDIO_SETUP_INFORMATION_TAG.to_string()),
    );
    Some(configuration)
}
