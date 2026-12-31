// SPDX-License-Identifier: CC0-1.0

//! The ROLE a rule's action assumes: which value is one, and how this service refuses a value
//! that is not.
//!
//! Eight of the thirteen `RuleAction` variants carry a `RoleArn`
//! (`smithy_query(query="shape",shape="RuleAction")` and the action shapes it names: the S3
//! write, the send, the mailbox delivery, the Amazon Q Business delivery, the SNS publish, the
//! bounce, the Lambda invocation and the reply), each targeting
//! `com.amazonaws.mailmanager#IamRoleArn` — "the Amazon Resource Name (ARN) of the IAM Role to
//! use while …", declared with `@arnReference { type: AWS::IAM::Role }`. The action cannot run
//! under anything else, so a rule set naming a value that is not an IAM role ARN is refused
//! rather than stored.
//!
//! The value is read in TWO steps, because the service states a different sentence for each:
//! a value that is no ARN at all is refused as a role that is not an ARN, and a value that IS
//! an ARN but is not a well-formed IAM role ARN is refused for the FORM of that ARN. Both are
//! read ahead of the member's own modelled `@length`/`@pattern`, which is why a value outside
//! those bounds is answered with these sentences as well
//! (`crate::service::identifier_refusal`).
//!
//! The ARN itself is read by the workspace's own parse (`::service_common::arn` and
//! `::service_common::iam_role`), which every service that takes a caller-supplied role ARN
//! shares: what this module adds is the IAM role-NAME bound that parse does not carry and the
//! sentences this service refuses with.

use crate::ops::types::{Rule, RuleAction};

/// How this service words the refusal of a rule action's role that is no ARN at all.
///
/// The fixed text is "Invalid Role ARN: " and the one variable part is the value the request
/// carried, copied verbatim after it — recorded behaviour, read from the refusal
/// `CreateRuleSet` answers for an action whose role member is a bare name. The sentence names
/// neither the action nor the rule it sits in: what it states is the value it will not take as
/// a role.
#[must_use]
pub fn invalid_role_arn_message(submitted: &str) -> String {
    format!("Invalid Role ARN: {submitted}")
}

/// How this service words the refusal of a rule action's role that IS an ARN but is not one an
/// IAM role is written as.
///
/// The fixed text is "Invalid role: wrong format for arn " and the one variable part is the ARN
/// the request carried, copied verbatim after it — recorded behaviour, read from the refusal
/// `CreateRuleSet` answers for an IAM ARN whose role name is longer than IAM holds a role
/// under. A different sentence from [`invalid_role_arn_message`] because a different thing
/// failed: the value is an ARN, and it is the FORM of that ARN that is not a role's.
#[must_use]
pub fn wrong_role_arn_format_message(submitted: &str) -> String {
    format!("Invalid role: wrong format for arn {submitted}")
}

/// The member of a rule action the role it assumes is named by, as the model spells it; the
/// eight action shapes that carry a role all spell it alike.
pub const ROLE_ARN_MEMBER: &str = "RoleArn";

/// The `RuleAction` member the SNS publish action travels in, as the model spells it
/// (`smithy_query(query="shape",shape="RuleAction")`: `PublishToSns`, targeting `SnsAction`).
///
/// It is named because that action states its OWN sentence for a role it will not take
/// ([`SNS_ROLE_NOT_A_ROLE`]), which is what the recordings of the two role-carrying actions the
/// corpus covers show: the refusal is worded per action, not once for the rule tree.
pub const PUBLISH_TO_SNS_MEMBER: &str = "PublishToSns";

/// How the SNS publish action words the refusal of a role ARN that names no valid IAM role —
/// an ARN that is not a role's, or one whose role this account's IAM holds nothing under.
///
/// The whole text is fixed: it names neither the member nor the value it was handed —
/// recorded behaviour, read from the refusals `CreateRuleSet` answers for an SNS publish
/// action's `RoleArn`. A value that is no ARN at all is refused in the service's own sentence
/// even there ([`invalid_role_arn_message`]), and every other action states the service's
/// sentence for a malformed role ARN too ([`wrong_role_arn_format_message`]).
pub const SNS_ROLE_NOT_A_ROLE: &str = "The specified ARN is not a valid IAM Role";

/// The longest name IAM holds a role under, and the characters such a name is written with.
///
/// MODELLED, not chosen: IAM's own `roleNameType` is `@length 1..64` with `@pattern
/// ^[\w+=,.@-]+$`
/// (`smithy_query(query="shape",shape="roleNameType",model_path="services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json")`),
/// so an ARN whose role name is outside it names no role IAM could hold, whatever the
/// `IamRoleArn` member's own 20..2048 bound admits.
const MAX_ROLE_NAME_LENGTH: usize = 64;

/// The characters beyond the word characters that IAM's `roleNameType` pattern admits; see
/// [`MAX_ROLE_NAME_LENGTH`] for where the form is read from.
const ROLE_NAME_EXTRA_CHARACTERS: [char; 6] = ['+', '=', ',', '.', '@', '-'];

/// Why this service refuses the value a rule action names its role by — the two things it can
/// fail, each stating its own sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleArnRefusal {
    /// The value is no ARN at all, so it names no resource of any service:
    /// [`invalid_role_arn_message`].
    NotAnArn,
    /// The value is an ARN, but not one an IAM role is written as — another vendor's, one
    /// carrying a Region (an IAM ARN is partition-global), one whose resource is not a role, or
    /// one whose role name is outside the name IAM holds a role under:
    /// [`wrong_role_arn_format_message`].
    WrongFormat,
}

impl RoleArnRefusal {
    /// The sentence this refusal states about `submitted` for an action in the `RuleAction`
    /// member `action_member`.
    ///
    /// A value that is no ARN at all is refused in the service's own sentence whichever action
    /// carries it ([`invalid_role_arn_message`]); a value that IS an ARN but not a role's is
    /// refused in the SNS publish action's own sentence ([`SNS_ROLE_NOT_A_ROLE`]) and in the
    /// service's ([`wrong_role_arn_format_message`]) for every other action.
    #[must_use]
    pub fn message(self, action_member: &str, submitted: &str) -> String {
        match self {
            Self::NotAnArn => invalid_role_arn_message(submitted),
            Self::WrongFormat if action_member == PUBLISH_TO_SNS_MEMBER => {
                SNS_ROLE_NOT_A_ROLE.to_string()
            }
            Self::WrongFormat => wrong_role_arn_format_message(submitted),
        }
    }
}

/// Why `submitted` is not a role a rule action can run under, or `None` when it is one.
///
/// The ARN form is the workspace's reading (`::service_common::arn::has_arn_fields` for the
/// six fields an ARN is written with at all, and `::service_common::iam_role::is_role_arn` for
/// an IAM role's own form); the role NAME is read against IAM's own bound on it
/// ([`MAX_ROLE_NAME_LENGTH`]), which no ARN parse carries.
#[must_use]
pub fn role_arn_refusal(submitted: &str) -> Option<RoleArnRefusal> {
    if !submitted.starts_with(::service_common::arn::ARN_PREFIX)
        || !::service_common::arn::has_arn_fields(submitted)
    {
        return Some(RoleArnRefusal::NotAnArn);
    }
    if !::service_common::iam_role::is_role_arn(submitted) || !names_a_role_iam_can_hold(submitted)
    {
        return Some(RoleArnRefusal::WrongFormat);
    }
    None
}

/// Whether the role ARN `submitted` names a role under a name IAM holds a role under: the
/// segment after the last `/` of its resource, within [`MAX_ROLE_NAME_LENGTH`] and written with
/// the characters IAM's own name pattern admits.
///
/// The ARN's six fields come from the workspace's one ARN parse; only the step from the
/// resource to the name it ends with is taken here.
fn names_a_role_iam_can_hold(submitted: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse_of(submitted, "iam") else {
        return false;
    };
    let Some((_, name)) = arn.resource.rsplit_once('/') else {
        return false;
    };
    !name.is_empty()
        && name.chars().count() <= MAX_ROLE_NAME_LENGTH
        && name
            .chars()
            .all(|character| {
                character.is_alphanumeric()
                    || character == '_'
                    || ROLE_NAME_EXTRA_CHARACTERS.contains(&character)
            })
}

/// The first role an action of `rules` names that is not one a rule action can run under, in
/// the order the rules and their actions were submitted, with the sentence that action refuses
/// it in.
///
/// The actions are walked in submitted order so a rule set with more than one such value is
/// refused for the FIRST of them, which is the one a caller reading the refusal fixes first.
/// An action that carries no role (the drop, the relay, the archive, the header, the recipient
/// replacement) has nothing to read here.
#[must_use]
pub fn invalid_action_role_arn(rules: &[Rule]) -> Option<String> {
    rules
        .iter()
        .flat_map(|rule| rule.actions.iter())
        .filter_map(action_role_arn)
        .find_map(|(action_member, role_arn)| {
            role_arn_refusal(role_arn).map(|refusal| refusal.message(action_member, role_arn))
        })
}

/// The role every SNS publish action of `rules` names, in the order the rules and their
/// actions were submitted.
///
/// That action's role is RESOLVED against IAM beside being read for its form: the recorded
/// refusal for one naming a role of a well-formed ARN that this account's IAM holds nothing
/// under is [`SNS_ROLE_NOT_A_ROLE`], the same sentence the action states for a value that is no
/// role ARN at all. The other role-carrying actions are read for their FORM only — which is
/// what the corpus records of them — so none of them is resolved here.
#[must_use]
pub fn sns_action_role_arns(rules: &[Rule]) -> Vec<&str> {
    rules
        .iter()
        .flat_map(|rule| rule.actions.iter())
        .filter_map(|action| match action {
            RuleAction::PublishToSns(action) => Some(action.role_arn.as_str()),
            _ => None,
        })
        .collect()
}

/// The `RuleAction` member `action` travels in, as the model spells it, and the role it
/// assumes — or `None` for an action that assumes none.
///
/// One arm per `RuleAction` variant, so a variant the model gains is a compile error here
/// rather than an action whose role is never read.
#[must_use]
pub fn action_role_arn(action: &RuleAction) -> Option<(&'static str, &str)> {
    match action {
        RuleAction::WriteToS3(action) => Some(("WriteToS3", action.role_arn.as_str())),
        RuleAction::Send(action) => Some(("Send", action.role_arn.as_str())),
        RuleAction::DeliverToMailbox(action) => {
            Some(("DeliverToMailbox", action.role_arn.as_str()))
        }
        RuleAction::DeliverToQBusiness(action) => {
            Some(("DeliverToQBusiness", action.role_arn.as_str()))
        }
        RuleAction::PublishToSns(action) => {
            Some((PUBLISH_TO_SNS_MEMBER, action.role_arn.as_str()))
        }
        RuleAction::Bounce(action) => Some(("Bounce", action.role_arn.as_str())),
        RuleAction::InvokeLambda(action) => Some(("InvokeLambda", action.role_arn.as_str())),
        RuleAction::Reply(action) => Some(("Reply", action.role_arn.as_str())),
        // The actions the model declares no role for: each runs inside Mail Manager itself.
        RuleAction::Drop(_)
        | RuleAction::Relay(_)
        | RuleAction::Archive(_)
        | RuleAction::AddHeader(_)
        | RuleAction::ReplaceRecipient(_) => None,
    }
}
