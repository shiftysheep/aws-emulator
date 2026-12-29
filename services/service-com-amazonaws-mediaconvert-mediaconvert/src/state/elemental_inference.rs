// SPDX-License-Identifier: CC0-1.0

//! Which AWS Elemental Inference features a job's settings USE, as `Job` reports them.
//!
//! `Job$ElementalInferenceConfiguration` is "The Elemental Inference configuration used in
//! this job", and its `Features` member is "A list of Elemental Inference features used in
//! this job" — a list of `ElementalInferenceFeature`. That enum declares exactly the
//! features this API's own encoder settings can ask for, and the model says which setting
//! asks for each one:
//!
//! * `VideoDescription$ScalingBehavior` — "Select Smart Cropping using Elemental Inference
//!   as your scaling behavior to have Elemental Inference automatically crop your video."
//! * `CaptionDescription$Source` (`CaptionSource`) — "Choose Smart subtitling
//!   (SMART_SUBTITLE) to have MediaConvert and Elemental Inference generate subtitles
//!   automatically from an audio source that you specify."
//!
//! So the configuration a job reports is READ OFF the settings that job was stored with,
//! one feature per setting that selects it: a projection, like every other derived member
//! of `Job`, so every reader of the job reports the same configuration and reading one
//! changes nothing.

use super::*;
use crate::ops::types::ElementalInferenceConfiguration;

/// `ElementalInferenceFeature`'s Smart crop value, the feature
/// `VideoDescription$ScalingBehavior`'s own Smart Cropping value asks for
/// (`smithy_query(query="shape",shape="ElementalInferenceFeature")`).
pub const ELEMENTAL_INFERENCE_FEATURE_SMART_CROP: &str = "SMART_CROP";
/// `ElementalInferenceFeature`'s Smart subtitle value, the feature
/// `CaptionDescription$Source`'s own Smart subtitling value asks for. See
/// [`ELEMENTAL_INFERENCE_FEATURE_SMART_CROP`].
pub const ELEMENTAL_INFERENCE_FEATURE_SMART_SUBTITLE: &str = "SMART_SUBTITLE";

/// `ScalingBehavior`'s Smart Cropping value
/// (`smithy_query(query="shape",shape="ScalingBehavior")`). Spelled apart from
/// [`ELEMENTAL_INFERENCE_FEATURE_SMART_CROP`] because they are values of two different
/// enums: one is what an output's video description ASKS FOR, the other is the feature
/// that answers it.
const SCALING_BEHAVIOR_SMART_CROP: &str = "SMART_CROP";
/// `CaptionSource`'s Smart subtitling value
/// (`smithy_query(query="shape",shape="CaptionSource")`). See
/// [`SCALING_BEHAVIOR_SMART_CROP`].
const CAPTION_SOURCE_SMART_SUBTITLE: &str = "SMART_SUBTITLE";

/// Whether this output's video description selects Smart Cropping, which is what asks for
/// [`ELEMENTAL_INFERENCE_FEATURE_SMART_CROP`].
///
/// The description read is the one the output is ENCODED from — its own, or the one the
/// preset it named contributed when the job was stored
/// ([`settings_with_presets_resolved`]) — so a preset that selects Smart Cropping asks for
/// the feature exactly as an inline description does.
fn output_uses_smart_crop(output: &Output) -> bool {
    output
        .video_description
        .as_ref()
        .and_then(|description| description.scaling_behavior.as_deref())
        == Some(SCALING_BEHAVIOR_SMART_CROP)
}

/// Whether any of this output's caption descriptions sources its captions from Smart
/// subtitling, which is what asks for [`ELEMENTAL_INFERENCE_FEATURE_SMART_SUBTITLE`].
///
/// An output may carry many caption descriptions ("For each output that has captions,
/// include one instance of CaptionDescriptions"), and one of them stating the source is
/// enough for the job to use the feature.
fn output_uses_smart_subtitle(output: &Output) -> bool {
    output
        .caption_descriptions
        .iter()
        .flatten()
        .any(|description| description.source.as_deref() == Some(CAPTION_SOURCE_SMART_SUBTITLE))
}

/// Whether ONE output states the setting that asks for a given feature.
type AsksForFeature = fn(&Output) -> bool;

/// Every `ElementalInferenceFeature` paired with the test that says whether ONE output
/// asks for it, in the order the enum declares them.
///
/// The pairing is the whole rule: a feature is used by a job when some output of it states
/// the setting the model documents as using Elemental Inference for that feature. Adding a
/// feature to the model means adding its row here, which
/// [`tests::the_catalogue_spans_the_model`] is what keeps honest.
const FEATURE_SELECTORS: [(&str, AsksForFeature); 2] = [
    (
        ELEMENTAL_INFERENCE_FEATURE_SMART_CROP,
        output_uses_smart_crop,
    ),
    (
        ELEMENTAL_INFERENCE_FEATURE_SMART_SUBTITLE,
        output_uses_smart_subtitle,
    ),
];

/// The Elemental Inference features these settings use, in `ElementalInferenceFeature`'s
/// own declaration order, each listed at most once however many outputs ask for it.
///
/// The outputs are read through the module's one walk over them
/// ([`settings_outputs`]), so this reports over the same list every other reader of a
/// job's outputs does.
pub fn elemental_inference_features(settings: &JobSettings) -> Vec<String> {
    FEATURE_SELECTORS
        .into_iter()
        .filter(|(_, uses)| settings_outputs(settings).any(*uses))
        .map(|(feature, _)| feature.to_string())
        .collect()
}

/// The modelled `ElementalInferenceConfiguration` of a job stored with these settings, or
/// `None` for a job that uses no Elemental Inference feature at all — which has no
/// Elemental Inference configuration to report, rather than an empty one.
///
/// `Feeds` is "A list of Elemental Inference feeds created during this job": a feed is a
/// resource of AWS Elemental Inference, a service this emulator does not hold, so no feed
/// is ever created during a job here and the member is left absent rather than carrying a
/// feed nothing created. `ElementalInferenceSettings$FeedConfigurationSource` — the feed a
/// caller points the job at — is reported back on its own member
/// (`Job$ElementalInferenceSettings`), which is where the request stated it.
pub fn elemental_inference_configuration(
    settings: &JobSettings,
) -> Option<ElementalInferenceConfiguration> {
    let features = elemental_inference_features(settings);
    if features.is_empty() {
        return None;
    }
    Some(ElementalInferenceConfiguration {
        features: Some(features),
        feeds: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::ELEMENTAL_INFERENCE_FEATURE_VALUES;

    /// [`FEATURE_SELECTORS`] pairs EVERY feature the model declares, and nothing else: the
    /// class this module reports over is the model's own, so it can neither fall behind
    /// the value set nor invent a feature outside it.
    #[test]
    fn the_catalogue_spans_the_model() {
        let paired: Vec<&str> = FEATURE_SELECTORS.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            paired.len(),
            ELEMENTAL_INFERENCE_FEATURE_VALUES.len(),
            "the module pairs {paired:?}, which is not the published \
             ElementalInferenceFeature value set ({ELEMENTAL_INFERENCE_FEATURE_VALUES:?})"
        );
        for feature in ELEMENTAL_INFERENCE_FEATURE_VALUES {
            assert!(
                paired.contains(feature),
                "the module must pair the ElementalInferenceFeature value {feature:?}, and \
                 pairs only {paired:?}"
            );
        }
    }

    /// Settings that ask for nothing report no configuration, so a job that does not use
    /// Elemental Inference carries no `ElementalInferenceConfiguration`.
    #[test]
    fn settings_that_ask_for_nothing_report_no_configuration() {
        let got = elemental_inference_configuration(&JobSettings::default());
        assert!(
            got.is_none(),
            "settings with no output group must report no configuration, got {got:?}"
        );
    }
}
