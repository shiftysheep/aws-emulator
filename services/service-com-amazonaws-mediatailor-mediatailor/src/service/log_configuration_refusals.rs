// SPDX-License-Identifier: CC0-1.0

//! How the playback-configuration log write states a member whose value the model refuses.
//!
//! # The rule
//!
//! `ConfigureLogsForPlaybackConfiguration` refuses a member of its input whose value lies
//! outside the value set that member's enum declares by naming THAT MEMBER, as the model
//! spells it, and pointing the caller at the API reference for the values it admits: the
//! submitted value is not echoed, no member path is named and the accepted set is not listed —
//! these sets run to dozens of event types, which is why the refusal names the documentation
//! instead of restating them.
//!
//! It is this operation's own sentence, not the framework's constraint envelope
//! (`N validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: Member must satisfy enum value set: […]`), which leaks an internal list-index
//! member path and the whole value set.
//!
//! # Which members it covers
//!
//! Every enum-valued member this operation's input reaches, each of them an element of a
//! list: `EnabledLoggingStrategies`, and the `PublishOptInEventTypes` and `ExcludeEventTypes`
//! of both the ADS-interaction and the manifest-service interaction log
//! (`smithy_query(query="closure",operation="ConfigureLogsForPlaybackConfiguration")`). The
//! sentence names whichever of them the walk refused, by the LIST member that holds the
//! element rather than by the element's position, which is how the recorded refusal names it.
//!
//! Every OTHER class of this operation's refusals — an absent required member, a percentage
//! outside its bounds — keeps the wording the framework's own walk gives it, because nothing
//! recorded shows this service's words for those.

use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Refused, Violation};

use super::worded_refusals::{first_enum_violation, modelled_member_name, OperationWords};

/// Where this refusal sends a caller for the values a member admits: the API reference for
/// MediaTailor's operations, as the recorded sentence names it.
const VALID_VALUES_REFERENCE: &str =
    "https://docs.aws.amazon.com/mediatailor/latest/apireference/API_Operations.html";

/// The sentence this write states for a value outside the set a member's enum declares: fixed
/// text around the member, and the reference the caller reads the admitted values from. The
/// text runs on without a full stop before "More", which is how the service words it.
fn invalid_enum_value(member: &str) -> String {
    format!(
        "You are using an invalid value for {member} More information on valid values can be \
         found here: {VALID_VALUES_REFERENCE}"
    )
}

/// How this write words the first violation it has a sentence for, or `None` to leave the
/// request to the layers behind it — which is every class but the one above.
fn member_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let violation = first_enum_violation(refused)?;
    Some(Refused {
        code: super::BAD_REQUEST_EXCEPTION.to_string(),
        message: invalid_enum_value(&modelled_member_name(&violation.path)),
    })
}

/// The log write's own words, as the layer in front of it states them.
pub struct LogConfigurationWords;

impl OperationWords for LogConfigurationWords {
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

    /// Every enum-valued member of this input is stated as the LIST member and the reference,
    /// whichever element of it carried the value and whatever that value was.
    ///
    /// The rows are the enum members of this operation's closure
    /// (`smithy_query(query="closure",operation="ConfigureLogsForPlaybackConfiguration")`),
    /// each with a value outside its set.
    #[test]
    fn an_enum_member_is_stated_as_the_member_and_the_reference() {
        for (case, path, submitted, member) in [
            (
                "an ADS-interaction opt-in event type, the third element",
                "adsInteractionLog.publishOptInEventTypes.3.member",
                "RAW_TRACKING_EVENT",
                "PublishOptInEventTypes",
            ),
            (
                "an ADS-interaction excluded event type, the first element",
                "adsInteractionLog.excludeEventTypes.1.member",
                "BEACON_SKIPPED",
                "ExcludeEventTypes",
            ),
            (
                "a manifest-service opt-in event type",
                "manifestServiceInteractionLog.publishOptInEventTypes.2.member",
                "PRE_SESSION_INIT_SUMMARY",
                "PublishOptInEventTypes",
            ),
            (
                "a manifest-service excluded event type",
                "manifestServiceInteractionLog.excludeEventTypes.1.member",
                "MANIFEST_WARNING",
                "ExcludeEventTypes",
            ),
            (
                "a logging strategy, a top-level list",
                "enabledLoggingStrategies.1.member",
                "CLOUDWATCH",
                "EnabledLoggingStrategies",
            ),
        ] {
            let refused = vec![(
                violation(
                    path,
                    ViolationKind::EnumValue(vec!["RAW_ADS_RESPONSE".to_string()]),
                    Some(submitted),
                ),
                SubmittedEcho::Rendered(submitted.to_string()),
            )];
            let stated = member_refusal(&refused).expect("the enum class is worded");
            let expected = format!(
                "You are using an invalid value for {member} More information on valid values \
                 can be found here: {VALID_VALUES_REFERENCE}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert!(
                !stated.message.contains(submitted) && !stated.message.contains("RAW_ADS_RESPONSE"),
                "case {case:?}: neither the submitted value nor the accepted set is stated, got \
                 {:?}",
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
            (
                "a percentage under its minimum",
                ViolationKind::MinValue("0".to_string()),
            ),
            (
                "a percentage over its maximum",
                ViolationKind::MaxValue("100".to_string()),
            ),
        ] {
            let refused = vec![(
                violation("percentEnabled", kind, Some("101")),
                SubmittedEcho::Rendered("101".to_string()),
            )];
            assert!(
                member_refusal(&refused).is_none(),
                "case {case:?}: expected the refusal left to the framework"
            );
        }
    }
}
