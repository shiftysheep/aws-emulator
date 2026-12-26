// SPDX-License-Identifier: CC0-1.0

//! The values a schedule's variable tags may carry: the value set
//! `Schedule$VariableTags` publishes on the tags it collects.
//!
//! "A collection of key/value pairs with values determined dynamically when the
//! policy is executed. Keys may be any valid Amazon EC2 tag key. Values must be
//! in one of the two following formats: `$(instance-id)` or `$(timestamp)`."
//! (`smithy_query(query="doc", shape="Schedule", member="VariableTags")`). The
//! sentence enumerates the whole domain of each tag's VALUE — the values are the
//! placeholders Amazon Data Lifecycle Manager substitutes when it runs the
//! schedule, not text a caller chooses — so a tag carrying anything else states a
//! value the member does not offer, just as an `Interval` outside "1, 2, 3, 4, 6,
//! 8, 12, and 24" does for the sibling member
//! ([`super::schedule_with_unsupported_create_interval`]). The KEY is held to no
//! such set: "Keys may be any valid Amazon EC2 tag key", which is the domain the
//! modelled `@length` and `@pattern` of `Tag$Key` already carry.
//!
//! Nothing in the model expresses the value set: `Tag$Value` targets `String`
//! with `@length(0, 500)` and `@pattern("^[\p{all}]*$")`
//! (`smithy_query(query="shape", shape="Tag")`), which admits any text, so the
//! domain is enforced here, on EVERY element of `Schedules`
//! (`@length(min: 1, max: 4)`) and on EVERY element of the list a schedule states
//! (`@length(min: 0, max: 45)`), so a policy is refused for whichever variable tag
//! carries the fault.
//!
//! WHICH policies may state the member at all is the other half of the same
//! sentence — "[AMI policies and snapshot policies that target instances only]"
//! — and is judged where the member-admission tables live
//! ([`super::target_resource_type`], [`super::policy_type`]), against the target
//! and the type of the policy being written rather than against the values.

use super::*;

/// The two values a variable tag may carry: "Values must be in one of the two
/// following formats: `$(instance-id)` or `$(timestamp)`"
/// (`smithy_query(query="doc", shape="Schedule", member="VariableTags")`).
pub const VARIABLE_TAG_VALUE_FORMATS: [&str; 2] = ["$(instance-id)", "$(timestamp)"];

/// How a refusal names the member that states the tags, relative to the schedule
/// carrying it, as every other schedule refusal names a nested member.
const VARIABLE_TAGS: &str = "VariableTags";

/// Why Amazon Data Lifecycle Manager refuses a variable tag `schedule` states, or
/// `None` when the schedule states no variable tags or every one of them carries
/// one of the two documented values.
///
/// Both write paths run it through [`schedule_rule_violation`], before the first
/// write, so no stored policy carries a variable tag whose value the member's
/// documentation rules out and no read reports one.
///
/// `label` is how the refusal names the schedule, as every other schedule refusal
/// names it ([`schedule_label`]).
pub fn variable_tag_value_violation(
    label: &str,
    schedule: &Schedule,
) -> Option<InvalidRequestException> {
    schedule
        .variable_tags
        .as_ref()?
        .iter()
        .enumerate()
        .find(|(_, tag)| !VARIABLE_TAG_VALUE_FORMATS.contains(&tag.value.as_str()))
        .map(|(position, tag)| outside_documented_formats(label, position, &tag.value))
}

/// The `InvalidRequestException` for a variable tag value outside the member's
/// documented formats. The message is built from the request: it names the
/// element that carries the value, the schedule carrying it, the value itself and
/// the two formats it falls outside.
fn outside_documented_formats(
    label: &str,
    position: usize,
    value: &str,
) -> InvalidRequestException {
    invalid_request(format!(
        "The parameter {} in schedule {{{label}}} was {value}. Values must be in one of the two \
         following formats: {} or {}.",
        collection_element(VARIABLE_TAGS, &element_key(position)),
        VARIABLE_TAG_VALUE_FORMATS[0],
        VARIABLE_TAG_VALUE_FORMATS[1]
    ))
}
