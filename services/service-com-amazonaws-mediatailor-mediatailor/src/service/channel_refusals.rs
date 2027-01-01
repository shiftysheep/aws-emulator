// SPDX-License-Identifier: CC0-1.0

//! How the channel create states a member whose value the model refuses.
//!
//! # The rule
//!
//! `CreateChannel` refuses a member of its input whose value lies outside the value set that
//! member's enum declares with ONE fixed sentence that names THAT MEMBER, as the model spells
//! it, and nothing else: the submitted value is not echoed, no member path is named and the
//! accepted set is not listed.
//!
//! It is the operation's own sentence, not the framework's constraint envelope
//! (`N validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: Member must satisfy enum value set: […]`), which names an internal lowerCamel
//! member path, echoes the value and lists the set — three things this refusal never carries.
//!
//! # Which members it covers
//!
//! Every enum-valued member `CreateChannelRequest` reaches, at whatever depth: the required
//! `PlaybackMode`, the optional `Tier`, and the `AdMarkupType` elements of an output's HLS
//! playlist settings (`smithy_query(query="closure",operation="CreateChannel")`). The
//! sentence names whichever of them the walk refused, so a member the model adds to this
//! input one day is stated the same way without a line here.
//!
//! Every OTHER class of this operation's refusals — an absent required member, a value under
//! a declared bound — keeps the wording the framework's own walk gives it, because nothing
//! recorded shows this service's words for those.

use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Refused, Violation};

use super::worded_refusals::{first_enum_violation, modelled_member_name, OperationWords};

/// The sentence this create states for a value outside the set a member's enum declares:
/// fixed text around the member alone.
fn invalid_enum_value(member: &str) -> String {
    format!("Value for {member} is not valid.")
}

/// How this create words the first violation it has a sentence for, or `None` to leave the
/// request to the layers behind it — which is every class but the one above.
fn member_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let violation = first_enum_violation(refused)?;
    Some(Refused {
        code: super::BAD_REQUEST_EXCEPTION.to_string(),
        message: invalid_enum_value(&modelled_member_name(&violation.path)),
    })
}

/// The channel create's own words, as the layer in front of it states them.
pub struct ChannelWords;

impl OperationWords for ChannelWords {
    fn refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
        member_refusal(refused)
    }
}

#[cfg(test)]
mod tests {
    //! The sentence, over the members it is stated for and the classes it is not.

    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// A violation at `path` of `kind`, as the framework's walk reports one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// Every enum-valued member of this input is stated as the member alone, whatever its
    /// depth, its value set and the value the request sent.
    ///
    /// The rows are the enum members of `CreateChannelRequest`'s closure
    /// (`smithy_query(query="closure",operation="CreateChannel")`), each with a value outside
    /// its set.
    #[test]
    fn an_enum_member_is_stated_as_the_member_alone() {
        for (case, path, accepted, submitted, expected) in [
            (
                "PlaybackMode, a required top-level member",
                "playbackMode",
                vec!["LOOP".to_string(), "LINEAR".to_string()],
                "SHUFFLE",
                "Value for PlaybackMode is not valid.",
            ),
            (
                "Tier, an optional top-level member",
                "tier",
                vec!["BASIC".to_string(), "STANDARD".to_string()],
                "PREMIUM",
                "Value for Tier is not valid.",
            ),
            (
                "AdMarkupType, an element of a list two structures down",
                "outputs.1.member.hlsPlaylistSettings.adMarkupType.2.member",
                vec!["DATERANGE".to_string(), "SCTE35_ENHANCED".to_string()],
                "SCTE35",
                "Value for AdMarkupType is not valid.",
            ),
        ] {
            let refused = vec![(
                violation(
                    path,
                    ViolationKind::EnumValue(accepted),
                    Some(submitted),
                ),
                SubmittedEcho::Rendered(submitted.to_string()),
            )];
            let stated = member_refusal(&refused).expect("the enum class is worded");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert!(
                !stated.message.contains(submitted),
                "case {case:?}: the submitted value is not echoed, got {:?}",
                stated.message
            );
        }
    }

    /// Every other class is left to the layers behind this one, so no refusal is stated half
    /// in this operation's voice.
    #[test]
    fn another_class_is_left_to_the_framework() {
        for (case, kind) in [
            (
                "an absent required member",
                ViolationKind::MissingRequiredMember,
            ),
            ("a value over a length maximum", ViolationKind::MaxLength(8)),
            (
                "a value under a range minimum",
                ViolationKind::MinValue("0".to_string()),
            ),
            (
                "a value over a range maximum",
                ViolationKind::MaxValue("21600".to_string()),
            ),
        ] {
            let refused = vec![(
                violation("timeShiftConfiguration.maxTimeDelaySeconds", kind, Some("x")),
                SubmittedEcho::Rendered("x".to_string()),
            )];
            assert!(
                member_refusal(&refused).is_none(),
                "case {case:?}: expected the refusal left to the framework"
            );
        }
    }
}
