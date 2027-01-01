// SPDX-License-Identifier: CC0-1.0

//! How the prefetch-schedule create states a member whose value the model refuses.
//!
//! # The rule
//!
//! `CreatePrefetchSchedule` refuses a member whose enum admits a SINGLE value by naming the
//! member — as the API addresses that parameter, which is the model's traversal in lowerCamel
//! with each list element addressed by its ZERO-based index on the member that holds it — the
//! one value the member may carry, and the value the request sent.
//!
//! It is this operation's own sentence, not the framework's constraint envelope
//! (`N validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: Member must satisfy enum value set: […]`), and it addresses a list element
//! differently from that envelope: the framework walks into an element as a 1-based position
//! followed by its collection step (`availMatchingCriteria.1.member.operator`), a parameter no
//! caller can edit, where this sentence names the element's index on the list
//! (`availMatchingCriteria[0].operator`) — so a caller fixing the request changes the
//! criterion the refusal points at.
//!
//! # Which members it covers
//!
//! Every member of this operation's input whose enum admits one value, which the model
//! reaches at two places: the `Operator` of an avail-matching criterion of the single
//! consumption window, and of one of the recurring configuration's
//! (`smithy_query(query="closure",operation="CreatePrefetchSchedule")` — `Operator` declares
//! `[EQUALS]`). A member whose enum admits SEVERAL values (`ScheduleType`,
//! `TrafficShapingType`) is left to the sentence this service states for a refused enum
//! wherever an operation has no words of its own
//! (`crate::service::refused_enum_value_message`), because nothing recorded shows this
//! operation's words for a set rather than a single value; so is every other class — an
//! absent required member, a value outside a declared bound.

use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::{Refused, Violation, ViolationKind};

use super::worded_refusals::{first_enum_violation, modelled_member_path, OperationWords};

/// The sentence this create states for a value outside a single-valued enum: fixed text
/// around the member path, the value the member has to carry, and the value the request sent.
fn must_be_the_one_value(path: &str, required: &str, submitted: &str) -> String {
    format!("{path} must be {required}, not {submitted}")
}

/// How this create words the first violation it has a sentence for, or `None` to leave the
/// request to the layers behind it.
fn member_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let violation = first_enum_violation(refused)?;
    let ViolationKind::EnumValue(accepted) = &violation.kind else {
        // Unreachable: that is the class the violation was selected by.
        return None;
    };
    // One admitted value, which is what this sentence states; a larger set is left to the
    // service's own sentence for a refused enum.
    let [required] = accepted.as_slice() else {
        return None;
    };
    let submitted = violation.value.as_deref()?;
    Some(Refused {
        code: super::BAD_REQUEST_EXCEPTION.to_string(),
        message: must_be_the_one_value(
            &modelled_member_path(&violation.path),
            required,
            submitted,
        ),
    })
}

/// The prefetch-schedule create's own words, as the layer in front of it states them.
pub struct PrefetchScheduleWords;

impl OperationWords for PrefetchScheduleWords {
    fn refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
        member_refusal(refused)
    }
}

#[cfg(test)]
mod tests {
    //! The sentence, over the members it is stated for and the ones it is not.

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

    /// The one-valued enum this input reaches is stated with the element addressed by its
    /// index on the list that holds it, wherever in the input that list sits and whichever
    /// element carried the value.
    #[test]
    fn a_single_valued_enum_is_stated_with_the_element_index() {
        for (case, path, submitted, expected) in [
            (
                "the first criterion of the recurring configuration",
                "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria.1.member.operator",
                "NOT_EQUALS",
                "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria[0].operator must be EQUALS, not NOT_EQUALS",
            ),
            (
                "a later criterion of the recurring configuration",
                "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria.3.member.operator",
                "CONTAINS",
                "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria[2].operator must be EQUALS, not CONTAINS",
            ),
            (
                "a criterion of the single consumption window",
                "consumption.availMatchingCriteria.1.member.operator",
                "equals",
                "consumption.availMatchingCriteria[0].operator must be EQUALS, not equals",
            ),
        ] {
            let refused = vec![(
                violation(
                    path,
                    ViolationKind::EnumValue(vec!["EQUALS".to_string()]),
                    Some(submitted),
                ),
                SubmittedEcho::Rendered(submitted.to_string()),
            )];
            let stated = member_refusal(&refused).expect("the one-valued enum class is worded");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// A member whose enum admits several values, and every other class, are left to the
    /// layers behind this one.
    #[test]
    fn another_member_is_left_to_the_layers_behind() {
        for (case, path, kind, value) in [
            (
                "a schedule type, whose enum admits two values",
                "scheduleType",
                ViolationKind::EnumValue(vec!["SINGLE".to_string(), "RECURRING".to_string()]),
                Some("WEEKLY"),
            ),
            (
                "a traffic-shaping type, whose enum admits two values",
                "retrieval.trafficShapingType",
                ViolationKind::EnumValue(vec![
                    "RETRIEVAL_WINDOW".to_string(),
                    "TPS".to_string(),
                ]),
                Some("BURST"),
            ),
            (
                "an absent required member",
                "recurringPrefetchConfiguration.recurringConsumption",
                ViolationKind::MissingRequiredMember,
                None,
            ),
            (
                "a value over a range maximum",
                "retrieval.trafficShapingTpsConfiguration.peakTps",
                ViolationKind::MaxValue("1000".to_string()),
                Some("5000"),
            ),
        ] {
            let refused = vec![(
                violation(path, kind, value),
                SubmittedEcho::Rendered(value.unwrap_or_default().to_string()),
            )];
            assert!(
                member_refusal(&refused).is_none(),
                "case {case:?}: expected the refusal left to the layers behind this one"
            );
        }
    }
}
