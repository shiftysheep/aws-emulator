// SPDX-License-Identifier: CC0-1.0

//! Whether the instance profile a configuration names is one this account holds.
//!
//! `CreateInfrastructureConfiguration`'s `instanceProfileName` is "the instance profile to
//! associate with the instance used to customize your Amazon EC2 AMI" — an IAM resource of
//! the caller's own account. Its model says only what such a NAME looks like (required,
//! `@length(1..256)`, `@pattern ^[\w+=,.@-]+$`), so a well-formed name that no profile
//! exists under satisfies the model and whether it resolves is a question for IAM: Image
//! Builder resolves it when the configuration is created, and refuses the create — writing
//! nothing — when this account holds no such profile.
//!
//! IAM is reached the way any emulated service reaches another: the ONE in-process IAM
//! client this tree builds that hop with ([`service_common::iam_client::iam_client`]), over
//! the operation callback, so this crate names no other service crate and no request leaves
//! the process.
//!
//! ## What grounds a refusal
//!
//! The two ways the lookup fails to find a profile are different claims, and only one of
//! them is about the value the request carried:
//!
//! * IAM ANSWERED that this account holds no profile of that name (`NoSuchEntity`) — a fact
//!   about the ACCOUNT behind `instanceProfileName`, so the create is refused as that
//!   parameter's value, in the one sentence this service states every refused parameter value
//!   in, stating the requirement that value had to satisfy
//!   ([`missing_instance_profile_message`]);
//! * nothing answered the lookup at all — this emulator was assembled with no IAM to ask —
//!   so nothing about the profile is established and the create proceeds rather than
//!   refusing a value no answer placed.

use ::aws_sdk_iam::error::SdkError;
use ::aws_sdk_iam::operation::get_instance_profile::GetInstanceProfileError;
use ::aws_smithy_runtime_api::client::orchestrator::HttpResponse;

/// The member an instance profile name arrives in, as the API addresses it — the parameter a
/// refusal of such a value names.
pub const INSTANCE_PROFILE_NAME_MEMBER: &str = "instanceProfileName";

/// Why a create or an update naming an instance profile this account holds none of is
/// refused.
///
/// RECORDED, on this service's OWN API, in the ONE sentence it states every refused parameter
/// value in — `The value supplied for parameter '<member>' is not valid. <requirement>`
/// ([`::service_common::validation_message::parameter_value_mismatch`]) — closed by the
/// requirement that value had to satisfy, that this account already hold the IAM resource the
/// value names.
///
/// What established the refusal decides the REQUIREMENT and nothing else: a requirement the
/// REQUEST broke (a modelled constraint, a document the request carried, a page token this
/// service never issued), the topic whose own service's answer this service relays
/// ([`super::missing_sns_topic_message`]) and this account-level lookup are each stated in that
/// same sentence, so a client splitting it on its fixed text recovers the refused member
/// whichever class placed it.
///
/// Both call sites that state the requirement — the create that mints a configuration and the
/// update that replaces one — answer it.
///
/// The member the value arrived in is the only variable part: nothing of the name the request
/// carried, and no id, ARN or timestamp, appears in it, and the value itself is WITHHELD.
#[must_use]
pub fn missing_instance_profile_message(member: &str) -> String {
    ::service_common::validation_message::parameter_value_mismatch(
        member,
        MISSING_INSTANCE_PROFILE_REQUIREMENT,
    )
}

/// The requirement a name this account holds no instance profile under had to satisfy: that
/// such a profile exists, and what a caller does about it.
const MISSING_INSTANCE_PROFILE_REQUIREMENT: &str =
    "The provided instance profile does not exist. Please specify a different instance \
     profile and try again.";

/// What a lookup of the instance profile a request named established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceProfileLookup {
    /// IAM holds an instance profile of that name in this account.
    Held,
    /// IAM answered that this account holds no instance profile of that name.
    Absent,
    /// Nothing established whether the profile exists: no IAM answered the lookup.
    Unestablished,
}

/// What IAM answers about the instance profile `name` of this account, asked in the Region
/// this request was signed for.
pub async fn instance_profile_named(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    name: &str,
) -> InstanceProfileLookup {
    let region = super::request_region(ctx.parts());
    let answer = ::service_common::iam_client::iam_client(ctx, &region)
        .get_instance_profile()
        .instance_profile_name(name)
        .send()
        .await;
    match answer {
        Ok(_) => InstanceProfileLookup::Held,
        // IAM itself says this account holds no such profile: the refusal is grounded in
        // its answer.
        Err(error) if profile_is_absent(&error) => InstanceProfileLookup::Absent,
        // Any other answer is this emulator failing to ask IAM rather than IAM reporting an
        // unresolvable profile, so it refuses nothing — and it is worth a warning, because a
        // deployment with no IAM to ask is one where this resolution does not happen. The
        // caller's own value is rendered in its escaped `Debug` form, so a name carrying a
        // newline cannot forge a log line.
        Err(error) => {
            ::tracing::warn!(
                instance_profile_name = ?name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an instance profile could not be resolved against the emulator's IAM"
            );
            InstanceProfileLookup::Unestablished
        }
    }
}

/// Whether an IAM `GetInstanceProfile` failure is IAM reporting that the account holds no
/// such profile (`NoSuchEntity`), as opposed to the call not reaching IAM at all.
fn profile_is_absent(error: &SdkError<GetInstanceProfileError, HttpResponse>) -> bool {
    error
        .as_service_error()
        .is_some_and(GetInstanceProfileError::is_no_such_entity_exception)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal of a name this account holds no instance profile under names the
    /// member the value arrived in, quoted, inside the one sentence this service states every
    /// refused parameter value in — `The value supplied for parameter '<member>' is not valid. `
    /// — then the requirement that value had to satisfy, the member being the only variable
    /// part.
    #[test]
    fn the_member_is_the_only_variable_part_of_the_refusal() {
        // The member a request carries such a value in is read from the request, so the
        // rendering holds for any of them, not only the one this service asks IAM about.
        let rows: &[(&str, &str)] = &[
            ("the member this service resolves", INSTANCE_PROFILE_NAME_MEMBER),
            ("a member of a nested shape", "instanceMetadataOptions.instanceProfileName"),
            ("another member entirely", "roleName"),
        ];
        for (case, member) in rows {
            let stated = missing_instance_profile_message(member);
            let expected = format!(
                "The value supplied for parameter '{member}' is not valid. \
                 {MISSING_INSTANCE_PROFILE_REQUIREMENT}"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // A client recovers the refused member by splitting the fixed opening off the
            // front and the requirement off the back.
            let named = stated
                .strip_prefix("The value supplied for parameter '")
                .and_then(|rest| rest.split_once("' is not valid. "))
                .map(|(named, _)| named);
            assert_eq!(
                named,
                Some(*member),
                "case {case:?}: expected the refusal to name {member:?}, got {named:?} from \
                 {stated:?}"
            );
        }
    }

    /// RULE, the other half: the CLASS that established a refused parameter value decides the
    /// REQUIREMENT the sentence closes on and nothing else. The requirement about the ACCOUNT —
    /// that it already hold the IAM resource a value names — a requirement of the REQUEST (the
    /// expression the member's own value had to match) and the topic a configuration names,
    /// whose own service's answer this service relays, are all stated in the one sentence, each
    /// closing on its own requirement. One member can carry either class, so the requirement
    /// cannot follow the member or the operation.
    #[test]
    fn the_requirement_follows_the_class_and_not_the_member() {
        let member = INSTANCE_PROFILE_NAME_MEMBER;
        let absent_profile = missing_instance_profile_message(member);
        // The same member refused for a requirement of the REQUEST — the expression its value
        // had to match.
        let pattern_requirement =
            ::service_common::validation_message::must_match_pattern(member, r"^[\w+=,.@-]+$");
        let inadmissible_value = ::service_common::validation_message::parameter_value_mismatch(
            member,
            &pattern_requirement,
        );
        // The refusal of the topic a configuration names: the other resource another service
        // owns.
        let absent_topic = super::super::missing_sns_topic_message("snsTopicArn");
        // (case, the message, the fixed opening every class is stated with)
        let rows: &[(&str, &str, &str)] = &[
            (
                "the instance profile the account has to already hold",
                &absent_profile,
                "The value supplied for parameter '",
            ),
            (
                "a value the member's own expression does not admit",
                &inadmissible_value,
                "The value supplied for parameter '",
            ),
            (
                "the topic a configuration names",
                &absent_topic,
                "The value supplied for parameter '",
            ),
        ];
        for (case, stated, opening) in rows {
            assert!(
                stated.starts_with(opening),
                "case {case:?}: expected the refusal to open with {opening:?}, got {stated:?}"
            );
        }
        // One member, two classes: each states WHICH requirement the value missed, so two
        // classes of one member are still two messages.
        assert_ne!(
            absent_profile, inadmissible_value,
            "the two classes of the same member must report their own requirements, got \
             {absent_profile:?} for both"
        );
    }

    /// RULE, over every class this service refuses a parameter's value for: the whole message is
    /// `The value supplied for parameter '<member>' is not valid. <requirement>` — fixed text
    /// that is the SERVICE's, the member the value arrived in quoted inside it, and the
    /// requirement that value had to satisfy closing it. A class contributes the requirement and
    /// nothing else, so no class states a sentence of its own.
    ///
    /// The rows span what the rule generalises over: which class established the refusal (a
    /// resource the ACCOUNT had to already hold, a resource another service answers about, a
    /// modelled expression, an opaque page token, a document the request carried, a filter name
    /// the operation does not filter on) and which member the value rode in.
    #[test]
    fn every_refused_parameter_value_is_stated_in_the_one_sentence() {
        let absent_profile = missing_instance_profile_message(INSTANCE_PROFILE_NAME_MEMBER);
        let absent_profile_elsewhere = missing_instance_profile_message("roleName");
        let absent_topic = super::super::missing_sns_topic_message("snsTopicArn");
        let pattern_requirement = ::service_common::validation_message::must_match_pattern(
            INSTANCE_PROFILE_NAME_MEMBER,
            r"^[\w+=,.@-]+$",
        );
        let inadmissible_value = ::service_common::validation_message::parameter_value_mismatch(
            INSTANCE_PROFILE_NAME_MEMBER,
            &pattern_requirement,
        );
        let unissued_token = super::super::invalid_pagination_token_message();
        let malformed_policy = super::super::malformed_policy_message("policy");
        let unsupported_filter =
            super::super::unsupported_filter_message("ListImages", &["name", "version"]);

        // (case, the message, the member it names, the requirement it closes on)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "the instance profile the account has to already hold",
                &absent_profile,
                INSTANCE_PROFILE_NAME_MEMBER,
                MISSING_INSTANCE_PROFILE_REQUIREMENT,
            ),
            (
                "that same requirement about another member",
                &absent_profile_elsewhere,
                "roleName",
                MISSING_INSTANCE_PROFILE_REQUIREMENT,
            ),
            (
                "the topic a configuration names",
                &absent_topic,
                "snsTopicArn",
                "Topic does not exist",
            ),
            (
                "a value the member's own expression does not admit",
                &inadmissible_value,
                INSTANCE_PROFILE_NAME_MEMBER,
                &pattern_requirement,
            ),
            (
                "a page token this service never issued",
                &unissued_token,
                "nextToken",
                "The provided token does not meet the required format.",
            ),
            (
                "a policy document that cannot be parsed",
                &malformed_policy,
                "policy",
                "Policy is malformed and cannot be parsed",
            ),
            (
                "a filter the operation does not filter on",
                &unsupported_filter,
                "filters",
                "Allowed filters for ListImages are: name, version.",
            ),
        ];
        for (case, stated, member, requirement) in rows {
            let expected =
                format!("The value supplied for parameter '{member}' is not valid. {requirement}");
            assert_eq!(
                *stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // The reading a client does of any of them: the member sits between the fixed
            // opening and the text that introduces the requirement.
            let split = stated
                .strip_prefix("The value supplied for parameter '")
                .and_then(|rest| rest.split_once("' is not valid. "));
            assert_eq!(
                split,
                Some((*member, *requirement)),
                "case {case:?}: expected the sentence to name {member:?} and state \
                 {requirement:?}, got {split:?} from {stated:?}"
            );
        }
    }
}
