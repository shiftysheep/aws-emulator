// SPDX-License-Identifier: CC0-1.0

//! How a refusal taken on a MEMBER ABILITY is worded.
//!
//! Two different decisions can refuse a call to this service with `AccessDeniedException`, and
//! they have two different remedies:
//!
//! * the caller's IAM policy does not allow the action — stated by
//!   [`authorization_denied_message`], the principal/action/resource wording an IAM denial
//!   carries, and fixed by editing that policy;
//! * the MEMBERSHIP the call is made under was not granted the `MemberAbility` the operation
//!   requires — stated here, and fixed by the collaboration's creator granting that ability to
//!   the member.
//!
//! So an ability gate words its refusal from the membership it refused, the collaboration that
//! membership joined and the ability that would let the call through, and never through the IAM
//! wording: a client or an operator reading one of these messages is told which of the two
//! things to change, and tooling that classifies a denial can read the missing ability out of
//! it.

use super::*;

/// What the ability named by `ability` lets its holder do, as the refusal about a membership
/// that lacks it names the action.
///
/// One phrase per member of the model's `MemberAbility` catalog (`CAN_QUERY |
/// CAN_RECEIVE_RESULTS | CAN_RUN_JOB | CAN_EXPORT_QUERY_ANALYSIS_LOG`,
/// `smithy_query(query="shape",shape="MemberAbility")`); the model carries no prose for the
/// enum, so the phrase for every ability but the export one is this service's wording for what
/// the ability permits, stated in the one frame all four are stated in. An ability outside the
/// catalog — the shape is an open enum on the wire — names no one action, so the refusal about
/// it says only that the call was the action refused.
fn member_ability_action(ability: &str) -> &'static str {
    match ability {
        ABILITY_CAN_QUERY => "run queries",
        ABILITY_CAN_RECEIVE_RESULTS => "receive results",
        ABILITY_CAN_RUN_JOB => "run jobs",
        ABILITY_CAN_EXPORT_QUERY_ANALYSIS_LOG => "request query analysis logs",
        _ => "perform this action",
    }
}

/// The message an operation reports when the membership it was called under holds no
/// `ability`.
///
/// `Membership '<membership id>' in collaboration '<collaboration id>' does not have permission
/// to <what the ability permits>. Please add the <ability> member ability and try again.` —
/// everything but the two identifiers, the action phrase
/// ([`member_ability_action`]) and the ability's own name is fixed text. The two identifiers are
/// facts of THIS request and the state behind it: the membership the operation addresses, and the
/// collaboration that membership joined, which is what says WHERE the ability has to be granted,
/// since a grant lives in the collaboration and not in the membership.
pub fn member_ability_denied_message(
    membership_id: &str,
    collaboration_id: &str,
    ability: &str,
) -> String {
    format!(
        "Membership '{membership_id}' in collaboration '{collaboration_id}' does not have \
         permission to {}. Please add the {ability} member ability and try again.",
        member_ability_action(ability)
    )
}
