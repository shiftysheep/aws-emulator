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
//!   parameter's value, worded as this service words a refused parameter value of that class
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
/// RECORDED, on this service's OWN API, in the COLON rendering of a refused parameter value —
/// `Invalid parameter value for <member>: <requirement>`
/// ([`::service_common::validation_message::invalid_parameter_value`]) — the rendering this
/// CLASS of refusal is recorded in: a requirement the ACCOUNT had to satisfy before the request
/// was written, that it already hold an IAM instance profile of that name. A requirement the
/// REQUEST broke — a modelled constraint, a document the request carried, a page token this
/// service never issued — and the topic a configuration names, whose own service's answer this
/// service relays ([`super::missing_sns_topic_message`]), are recorded in the SENTENCE rendering
/// instead ([`::service_common::validation_message::parameter_value_mismatch`]), so which of the
/// two renderings a refused value takes follows the requirement it missed and is decided where
/// that requirement is stated.
///
/// This is the refusal this service's own API answers, which is what a client reading the 400
/// sees, and both call sites that state the requirement — the create that mints a configuration
/// and the update that replaces one — answer it. A resource provider of another service that
/// WRAPS this refusal into a deployment's failure reason states that reason in its own rendering
/// rather than relaying this one, so the rendering is a property of the call site as well as of
/// the class.
///
/// The member the value arrived in is the only variable part: nothing of the name the request
/// carried, and no id, ARN or timestamp, appears in it, and the value itself is WITHHELD.
#[must_use]
pub fn missing_instance_profile_message(member: &str) -> String {
    ::service_common::validation_message::invalid_parameter_value(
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
    /// member the value arrived in in the COLON rendering of a refused parameter value —
    /// `Invalid parameter value for <member>: ` — then the requirement that value had to
    /// satisfy, the member being the only variable part.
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
                "Invalid parameter value for {member}: {MISSING_INSTANCE_PROFILE_REQUIREMENT}"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // A client recovers the refused member by splitting the fixed opening off the
            // front and the requirement off the back.
            let named = stated
                .strip_prefix("Invalid parameter value for ")
                .and_then(|rest| rest.split_once(": "))
                .map(|(named, _)| named);
            assert_eq!(
                named,
                Some(*member),
                "case {case:?}: expected the refusal to name {member:?}, got {named:?} from \
                 {stated:?}"
            );
            // Nothing of the VALUE that was refused reaches the message: the requirement is
            // what the parameter admits.
            assert!(
                !stated.contains("The value supplied for parameter"),
                "case {case:?}: expected the colon rendering, got {stated:?}"
            );
        }
    }

    /// RULE, the other half: which of the two renderings a refused parameter value takes follows
    /// the REQUIREMENT the value missed, stated where that requirement is stated, and not the
    /// member, the operation or the service — one member refused for two requirements is two
    /// renderings: the requirement that this account already hold the IAM instance profile a
    /// value names opens with the colon rendering, while a requirement of the REQUEST (the
    /// expression the member's own value had to match) and the topic a configuration names,
    /// whose own service's answer this service relays, open with the sentence rendering, for the
    /// SAME member as well as for another.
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
        // (case, the message, the fixed opening its class is recorded with)
        let rows: &[(&str, &str, &str)] = &[
            (
                "the instance profile the account has to already hold",
                &absent_profile,
                "Invalid parameter value for ",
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
}
