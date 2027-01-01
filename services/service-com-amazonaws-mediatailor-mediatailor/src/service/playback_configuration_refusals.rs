// SPDX-License-Identifier: CC0-1.0

//! How the playback-configuration write states a member whose value the model refuses.
//!
//! # The rule
//!
//! `PutPlaybackConfiguration` refuses a member of its input whose value lies outside the
//! value set that member's enum declares by naming THAT MEMBER, as the model spells it, and
//! the values the enum admits in the order it declares them — the submitted value is not
//! echoed and no member path is named — and refuses a string member longer than the `@length`
//! maximum its target shape declares by naming the member, that maximum, the number of
//! characters the request sent and the submitted value cut to the maximum.
//!
//! Both sentences are the operation's own, and neither is the framework's constraint envelope
//! (`N validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: …`), which names an internal lowerCamel member path and echoes the value.
//!
//! # Why it lives in a layer in FRONT of the operation
//!
//! Every one of these values is refused by the framework's own constraint walk BEFORE the
//! handler runs, so no handler of this crate can word the refusal. The service-level seam
//! that words a pre-handler refusal (`crate::service::EmulatedService::override_refusal`) is
//! handed the violations alone — no operation and no request — and these sentences are this
//! ONE operation's: the sibling playback-configuration write
//! (`ConfigureLogsForPlaybackConfiguration`) and the channel writes word the same classes
//! differently, so a service-wide seam cannot state them. The length sentence needs the
//! request for a second reason: it quotes the submitted value cut at the member's maximum,
//! and the framework stores only an ELIDED rendering of a long value on the violation.
//!
//! So the operation is served behind [`super::worded_refusals::WordedRefusals`], which reads
//! the request with the framework's own machinery and words what that walk found through the
//! [`PlaybackConfigurationWords`] below. A request it does not refuse is handed on untouched:
//! deserialize -> validate -> handle -> serialize, telemetry and every modelled error stay the
//! generated operation's, and a class this module states no sentence for — an absent required
//! member, a value outside a `@range`, a value outside a `@pattern`, a string under a
//! `@length` minimum — keeps the wording the framework's own walk gives it, because nothing
//! recorded shows this service's words for those.

use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Refused, Violation, ViolationKind};

use super::worded_refusals::{modelled_member_name, OperationWords};

/// The largest `@length` maximum this operation's input declares on a member whose value one
/// of these sentences QUOTES: `OpenRtbTemplateString`, which
/// `YieldOptimizationConfiguration$OpenRtbTemplate` targets
/// (`smithy_query(query="shape",shape="OpenRtbTemplateString")`: `@length` min 1, max
/// 102400).
const LARGEST_QUOTED_DECLARED_LENGTH: usize = 102_400;

/// What the walk's ceiling leaves for everything ELSE one request carries.
///
/// The collecting walk holds its renderings under ONE budget, which a stated ceiling raises
/// to that ceiling — so a request whose other members are themselves long would spend the
/// budget before the member a length sentence is about is reached, and the sentence would
/// fall back to the framework's wording. The allowance is the shared walk's own default
/// budget (`service_common::validation::MAX_RESTORED_TOTAL`, 64 KiB) for those other
/// members, stated here because it is added to a ceiling of this model's own.
const OTHER_MEMBERS_ALLOWANCE: usize = 64 * 1024;

/// The largest single value one of these sentences quotes, in BYTES.
///
/// The length sentence quotes the submitted value cut to the member's maximum, and a value
/// that BREAKS that maximum is one character longer than it — so the ceiling the walk
/// restores an echo up to has to hold a value of `LARGEST_QUOTED_DECLARED_LENGTH + 1`
/// characters. `@length` counts CHARACTERS while the walk's ceiling is in bytes, and UTF-8
/// encodes one character in up to four of them, so the value is four times that many bytes
/// at most, plus [`OTHER_MEMBERS_ALLOWANCE`] for what else the request carried.
///
/// The shared default (16 KiB, `service_common::validation::MAX_RESTORED_ECHO`) is far under
/// that: beneath it the walk hands back its own elision — a bounded prefix plus a byte count
/// — which is wire text this service never emits. Every term here is a MODEL constant, so
/// nothing of the request sizes the answer; past the ceiling the framework's own wording
/// stands, which is the fail-safe direction.
const MAX_QUOTED_VALUE: usize =
    4 * (LARGEST_QUOTED_DECLARED_LENGTH + 1) + OTHER_MEMBERS_ALLOWANCE;

/// The sentence this write states for a value outside the set a member's enum declares: fixed
/// text around the member and the accepted values, each single-quoted and separated by a
/// comma and a space, in the order the enum declares them.
fn invalid_enum_value(member: &str, accepted: &[String]) -> String {
    let listed: Vec<String> = accepted.iter().map(|value| format!("'{value}'")).collect();
    format!(
        "{member} has an invalid value. Accepted values are: [{}]",
        listed.join(", ")
    )
}

/// The sentence this write states for a string longer than the `@length` maximum its target
/// shape declares: fixed text around the member, that maximum, the characters the request
/// sent, and the submitted value cut to the maximum — the prefix of its own value a caller
/// can resend.
///
/// The value quoted is a PREFIX of the one the request carried, bounded by the member's
/// declared maximum, so the answer is never larger than the request that drew it.
fn over_length_value(member: &str, max: i64, length: usize, submitted: &str) -> String {
    let kept: String = submitted
        .chars()
        .take(usize::try_from(max).unwrap_or(0))
        .collect();
    format!("{member} length cannot exceed {max}. length: {length}, valueToMaxLength: {kept}")
}

/// How this write words the first violation it has a sentence for, or `None` to leave the
/// request to the layers behind it.
///
/// The FIRST one, because each of these sentences states ONE member: it is the value a caller
/// fixing the request changes next.
fn member_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    refused.iter().find_map(|(violation, echo)| {
        let member = modelled_member_name(&violation.path);
        let message = match &violation.kind {
            ViolationKind::EnumValue(accepted) => invalid_enum_value(&member, accepted),
            ViolationKind::MaxLength(max) => {
                // The value is quoted from the bytes the caller sent, re-read from the
                // request; a value the collecting walk could not restore leaves the
                // framework's own wording in place rather than quoting its elision.
                let SubmittedEcho::Rendered(submitted) = echo else {
                    return None;
                };
                // Measured in CHARACTERS, which is what `@length` counts on a string
                // (`aws_smithy_schema_server::constraints`), and every member of this
                // operation's input that declares a `@length` maximum is a string: the
                // input's maps and lists declare none
                // (`smithy_query(query="closure",operation="PutPlaybackConfiguration")`).
                let length = submitted.chars().count();
                over_length_value(&member, *max, length, submitted)
            }
            // Every other class keeps the framework's wording: see the module docs.
            _ => return None,
        };
        Some(Refused {
            code: super::BAD_REQUEST_EXCEPTION.to_string(),
            message,
        })
    })
}

/// The playback-configuration write's own words, as the layer in front of it states them.
///
/// Every member of this operation's input travels in the BODY (the model binds
/// `PUT /playbackConfiguration` with no `@httpLabel` and no `@httpQuery`), so there is no
/// second half of the request to place a violation in.
pub struct PlaybackConfigurationWords;

impl OperationWords for PlaybackConfigurationWords {
    const MAX_QUOTED_VALUE: usize = MAX_QUOTED_VALUE;

    fn refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
        member_refusal(refused)
    }
}

#[cfg(test)]
mod tests {
    //! The two sentences, over the classes they are stated for and the ones they are not.

    use super::*;

    /// A violation at `path` of `kind`, as the framework's walk reports one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// A value whose own TEXT looks like a rendered collection — the JSON document the member
    /// this sentence is mostly stated for carries — is measured and quoted all the same.
    #[test]
    fn a_value_whose_text_looks_like_a_document_is_still_measured() {
        // The member this sentence is mostly stated for carries a JSON document, so its text
        // opens and closes with braces: the sentence states that value's own length all the
        // same, because `@length` counted the characters of a STRING.
        let submitted = format!("{{\"imp\": [{{\"id\": \"1\"}}], \"pad\": \"{}\"}}", "x".repeat(64));
        let refused = vec![(
            violation(
                "yieldOptimizationConfiguration.openRtbTemplate",
                ViolationKind::MaxLength(32),
                Some(&submitted),
            ),
            SubmittedEcho::Rendered(submitted.clone()),
        )];
        let stated = member_refusal(&refused).expect("the length class is worded");
        let expected = format!(
            "OpenRtbTemplate length cannot exceed 32. length: {}, valueToMaxLength: {}",
            submitted.chars().count(),
            submitted.chars().take(32).collect::<String>()
        );
        assert_eq!(
            stated.message, expected,
            "case a document-shaped value: expected {expected:?}, got {:?}",
            stated.message
        );
    }

    /// A value outside an enum is stated as the member and the accepted values, in the order
    /// the violation carries them and with the submitted value nowhere in the sentence.
    #[test]
    fn an_enum_value_is_stated_as_the_accepted_set() {
        let refused = vec![(
            violation(
                "insertionMode",
                ViolationKind::EnumValue(vec![
                    "STITCHED_ONLY".to_string(),
                    "PLAYER_SELECT".to_string(),
                ]),
                Some("GUIDED_ONLY"),
            ),
            SubmittedEcho::Rendered("GUIDED_ONLY".to_string()),
        )];
        let stated = member_refusal(&refused).expect("the enum class is worded");
        assert_eq!(
            stated.message,
            "InsertionMode has an invalid value. Accepted values are: ['STITCHED_ONLY', 'PLAYER_SELECT']",
            "case enum: got {:?}",
            stated.message
        );
        assert!(
            !stated.message.contains("GUIDED_ONLY"),
            "case enum: the submitted value is not echoed, got {:?}",
            stated.message
        );
    }

    /// A value over a `@length` maximum is stated as the maximum, the characters sent and the
    /// value cut to the maximum.
    #[test]
    fn a_long_value_is_stated_as_the_maximum_and_the_prefix() {
        let submitted = "t".repeat(64);
        let refused = vec![(
            violation(
                "yieldOptimizationConfiguration.openRtbTemplate",
                ViolationKind::MaxLength(32),
                Some(&submitted),
            ),
            SubmittedEcho::Rendered(submitted.clone()),
        )];
        let stated = member_refusal(&refused).expect("the length class is worded");
        assert_eq!(
            stated.message,
            format!(
                "OpenRtbTemplate length cannot exceed 32. length: 64, valueToMaxLength: {}",
                "t".repeat(32)
            ),
            "case length: got {:?}",
            stated.message
        );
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
            ("a value under a length minimum", ViolationKind::MinLength(1)),
            (
                "a value under a range minimum",
                ViolationKind::MinValue("1".to_string()),
            ),
            (
                "a value outside a pattern",
                ViolationKind::Pattern("^[a-z]+$".to_string()),
            ),
        ] {
            let refused = vec![(
                violation("name", kind, Some("x")),
                SubmittedEcho::Rendered("x".to_string()),
            )];
            assert!(
                member_refusal(&refused).is_none(),
                "case {case:?}: expected the refusal left to the framework"
            );
        }
    }
}
