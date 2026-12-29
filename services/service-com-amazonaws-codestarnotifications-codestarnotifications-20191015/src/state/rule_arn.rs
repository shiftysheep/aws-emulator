// SPDX-License-Identifier: CC0-1.0

//! Whether the `Arn` a request names a notification rule by is a rule of this service at
//! all — the judgement every operation that addresses a rule by ARN takes BEFORE it reads
//! or writes anything.
//!
//! A request that names a resource by ARN is AUTHORIZED on that resource ahead of being
//! validated or looked up, so the first thing an `Arn` is judged by is the RESOURCE TYPE it
//! names. A value naming any other type — a resource of another service, or another
//! resource type of this one — is outside every grant a policy for these actions can carry,
//! because a policy names the resources of an action by type; it is therefore refused as an
//! authorization failure (`AccessDeniedException`, HTTP 403), and nothing of the rule store
//! is revealed by it. That ordering is also what stops a caller probing which notification
//! rules exist: the refusal is the same whether or not a rule of that id was ever created.
//!
//! A value that is no ARN at all names no resource to authorize, so it keeps the modelled
//! refusal of the member's `@pattern`: `ValidationException`, HTTP 400, in this service's
//! one wording for a constraint refusal ([`crate::service::validation`]). An ARN is read as
//! one by [`::service_common::arn::parse`], the workspace's single parse of a
//! caller-supplied ARN, so a value with no resource field, no vendor or no partition addresses
//! nothing and is judged there rather than here. So is a value that DOES name a notification
//! rule of this service but spells one of the ARN's remaining fields — partition, region,
//! account — in a form the expression excludes: those fields PLACE a resource rather than
//! typing it, and a grant spans them, so breaking one of them leaves a malformed identifier
//! rather than a resource no grant can reach.
//!
//! Because the judgement lives here rather than at the request boundary, every input that
//! carries the member marks it `skip_validation` in `crate::ops::types` and every one of
//! those operations asks [`rule_arn_refusal`] before anything else — so one submitted ARN
//! earns the same answer whichever operation was called, and whether the value travelled in
//! the request body or in the request URI.

/// The wire answer every operation that names a rule by ARN gives a refused `Arn`, driven
/// through this service's own dispatch: the suite that holds the ONE class-to-shape mapping
/// below ([`RuleArnRefusal::into_error`]) to one answer per class.
#[cfg(test)]
mod refusal_wording;

/// The expression `NotificationRuleArn` carries, as the model spells it
/// (`smithy_query(query="shape",shape="NotificationRuleArn")`).
///
/// Stated here because the member it constrains is judged by this module: the inputs that
/// carry it mark it `skip_validation`, so the request boundary holds no trait for it and
/// there is no schema to read the expression back off.
pub const RULE_ARN_PATTERN: &str =
    r"^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$";

/// The member path a refusal of a submitted `Arn` names: how the boundary walk spells the
/// member on every input of this service that carries one, so a refusal this module states
/// names it as a refusal of any other member does.
pub const RULE_ARN_MEMBER: &str = "arn";

/// This service's own namespace, as an ARN spells it — the vendor field of every resource
/// these operations act on.
pub const SERVICE_NAMESPACE: &str = "codestar-notifications";

/// The resource type of a notification rule, as its ARN spells it
/// ([`super::notification_rule_arn`] is what writes that segment).
pub const RULE_RESOURCE_TYPE: &str = "notificationrule";

/// Whether `value` names a notification rule of this service: a well-formed resource ARN
/// ([`::service_common::arn::parse_of`]) of the [`SERVICE_NAMESPACE`] vendor whose resource
/// field names the [`RULE_RESOURCE_TYPE`] type — read through the shared parse, so the
/// `<type>/<id>` and `<type>:<id>` forms and the fields an ARN may leave empty are read the
/// way every other service of this tree reads them.
pub fn names_a_notification_rule(value: &str) -> bool {
    ::service_common::arn::parse_of(value, SERVICE_NAMESPACE)
        .is_some_and(|arn| arn.resource_type() == RULE_RESOURCE_TYPE)
}

/// How this service states that the caller may not act on the resource an ARN names.
///
/// Fixed text either side of ONE slot, the `Arn` the request submitted, which is the
/// resource the decision was about and the only thing of the request the sentence carries:
/// no rule, id, account or instant of this emulator's state enters it, because the refusal
/// is taken before anything is looked up.
///
/// What the slot holds is held to the ceiling this service quotes a request's value under
/// ([`crate::service::validation::quoted_submitted_value`]), the one the sibling branch's
/// constraint clause quotes the very same string under
/// ([`crate::service::validation::pattern_refusal`]): the member carries `skip_validation`
/// and `NotificationRuleArn` declares no `@length`, so nothing ahead of this bounds the
/// value a caller puts there.
pub fn insufficient_permissions(arn: &str) -> String {
    let arn = crate::service::validation::quoted_submitted_value(arn);
    format!(
        "You don't have sufficient permissions to perform operations on the following \
         resource: {arn}. For more information, see the notifications feature documentation \
         in the user guide for the Developer Tools console."
    )
}

/// Why a submitted `Arn` is refused, as the CLASS of the answer that states it: the class
/// is worded in the modelled error of the calling operation's own channel — through the one
/// mapping [`RuleArnRefusal::into_error`] holds — so the status and the code a caller
/// branches on are the model's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleArnRefusal {
    /// The value names a resource no policy for these actions can grant — a resource of
    /// another service, or another resource type of this one. `AccessDeniedException`,
    /// HTTP 403.
    NotAuthorized(String),
    /// The value names no resource to authorize, or names a notification rule in a form
    /// the member's modelled expression excludes. `ValidationException`, HTTP 400.
    OutsideModelledForm(String),
}

impl RuleArnRefusal {
    /// The refusal text, which the handler puts in the modelled error of its own class.
    pub fn into_message(self) -> String {
        match self {
            Self::NotAuthorized(message) | Self::OutsideModelledForm(message) => message,
        }
    }

    /// Word this refusal in the caller's OWN error type: `not_authorized` builds the
    /// operation's `AccessDeniedException` and `outside_form` its `ValidationException`, and
    /// each is handed the text this refusal carries.
    ///
    /// The error enums are per-operation generated types, so the two CONSTRUCTORS have to
    /// come from the handler; which class reaches which of them, and what text it is stated
    /// with, is the business of this ONE function — so no operation that names a rule by ARN
    /// re-derives either, and a change to a class's modelled shape or its text reaches every
    /// one of them at once.
    pub fn into_error<E>(
        self,
        not_authorized: impl FnOnce(String) -> E,
        outside_form: impl FnOnce(String) -> E,
    ) -> E {
        match self {
            // The CLASS is read off the variant and the TEXT comes from the refusal itself
            // (through [`Self::into_message`]), never from a second call to the function
            // that worded it.
            Self::NotAuthorized(_) => not_authorized(self.into_message()),
            Self::OutsideModelledForm(_) => outside_form(self.into_message()),
        }
    }
}

/// How this service refuses the `Arn` a request named a notification rule by, and `None`
/// for a value every operation goes on to serve.
///
/// The authorization decision comes first and the modelled form second, which is the order
/// the service answers them in; see this module's own documentation for why each value falls
/// where it does.
pub fn rule_arn_refusal(arn: &str) -> Option<RuleArnRefusal> {
    if ::service_common::arn::parse(arn).is_some() && !names_a_notification_rule(arn) {
        return Some(RuleArnRefusal::NotAuthorized(insufficient_permissions(arn)));
    }
    if !::service_common::unapplied_patterns::modelled_pattern_admits(RULE_ARN_PATTERN, arn) {
        return Some(RuleArnRefusal::OutsideModelledForm(
            crate::service::validation::pattern_refusal(RULE_ARN_MEMBER, RULE_ARN_PATTERN, arn),
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a row expects of the value it carries.
    #[derive(Debug)]
    enum Expected {
        /// Refused as an authorization failure, with the permissions sentence.
        Denied,
        /// Refused as outside the member's modelled expression, with the constraint clause.
        Invalid,
        /// Refused by neither, so every operation goes on to answer it itself.
        Served,
    }

    /// The refusal `expected` names for `arn`, with the whole text each class states.
    fn refusal_for(expected: &Expected, arn: &str) -> Option<RuleArnRefusal> {
        match expected {
            Expected::Denied => Some(RuleArnRefusal::NotAuthorized(insufficient_permissions(arn))),
            Expected::Invalid => Some(RuleArnRefusal::OutsideModelledForm(format!(
                "1 validation error detected: Value '{arn}' at 'arn' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: {RULE_ARN_PATTERN}"
            ))),
            Expected::Served => None,
        }
    }

    /// RULE: an ARN naming a resource type these actions cannot be granted on is refused as
    /// an authorization failure; a value naming no resource at all, or naming a notification
    /// rule in a form the modelled expression excludes, keeps the constraint refusal; and a
    /// value the expression admits is refused by neither.
    ///
    /// The rows differ along what the rule generalises over: WHICH field of the ARN the
    /// value breaks (resource type, service namespace, partition, region, account, the
    /// resource prefix, whitespace inside the id), whether the value is an ARN at all, and
    /// how the resource type is spelled (`/` and `:` both separate a type from an id). The
    /// admitted rows are read off the expression itself
    /// (`smithy_query(query="shape",shape="NotificationRuleArn")`).
    #[test]
    fn an_arn_is_judged_by_the_resource_type_it_names_before_the_form_it_is_in() {
        let id = "11111111-1111-4111-8111-111111111111";
        // (case, the submitted value, what it earns)
        let rows: Vec<(&str, String, Expected)> = vec![
            (
                "the resource type is not a notification rule",
                format!("arn:aws:codestar-notifications:us-east-1:000000000000:wrongsegment/{id}"),
                Expected::Denied,
            ),
            (
                "another service's namespace",
                format!("arn:aws:codepipeline:us-east-1:000000000000:notificationrule/{id}"),
                Expected::Denied,
            ),
            (
                "no resource prefix at all",
                format!("arn:aws:codestar-notifications:us-east-1:000000000000:{id}"),
                Expected::Denied,
            ),
            (
                "another resource type of this service",
                "arn:aws:codestar-notifications:us-east-1:000000000000:target/t1".to_string(),
                Expected::Denied,
            ),
            (
                "a rule type spelled with the field separator",
                format!(
                    "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule:{id}"
                ),
                Expected::Invalid,
            ),
            (
                "a partition that is not an aws one",
                format!(
                    "arn:notaws:codestar-notifications:us-east-1:000000000000:notificationrule/{id}"
                ),
                Expected::Invalid,
            ),
            (
                "an empty region",
                format!("arn:aws:codestar-notifications::000000000000:notificationrule/{id}"),
                Expected::Invalid,
            ),
            (
                "an account that is not twelve digits",
                format!("arn:aws:codestar-notifications:us-east-1:12345:notificationrule/{id}"),
                Expected::Invalid,
            ),
            (
                "an id that ends on whitespace",
                format!(
                    "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/{id} "
                ),
                Expected::Invalid,
            ),
            (
                "not an ARN at all",
                "not-an-arn".to_string(),
                Expected::Invalid,
            ),
            (
                "too few ARN fields",
                "arn:aws:codestar-notifications:notificationrule/x".to_string(),
                Expected::Invalid,
            ),
            (
                "an empty resource field, which names no resource to authorize",
                "arn:aws:codestar-notifications:us-east-1:000000000000:".to_string(),
                Expected::Invalid,
            ),
            (
                "an empty vendor field, which names no service's resource",
                format!("arn:aws::us-east-1:000000000000:notificationrule/{id}"),
                Expected::Invalid,
            ),
            (
                "an empty partition field",
                format!("arn::codestar-notifications:us-east-1:000000000000:notificationrule/{id}"),
                Expected::Invalid,
            ),
            (
                "an ARN the expression admits",
                format!(
                    "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/{id}"
                ),
                Expected::Served,
            ),
            (
                "another partition the expression admits",
                "arn:aws-cn:codestar-notifications:cn-north-1:000000000000:notificationrule/r"
                    .to_string(),
                Expected::Served,
            ),
            (
                "an empty rule id, which the expression admits",
                "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/"
                    .to_string(),
                Expected::Served,
            ),
            (
                "an id holding the field separator, which the expression admits",
                "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/a:b"
                    .to_string(),
                Expected::Served,
            ),
        ];

        for (case, value, expected) in rows {
            let stated = rule_arn_refusal(&value);
            let wanted = refusal_for(&expected, &value);
            assert_eq!(
                stated, wanted,
                "case {case:?} ({expected:?}): expected {wanted:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the 403 message is fixed text either side of the submitted `Arn`, and carries
    /// nothing else of the request or of this service's state.
    ///
    /// The rows differ in the value the slot holds, including one that is no ARN at all, so
    /// the template cannot be keyed to one recorded value.
    #[test]
    fn the_permissions_message_states_the_submitted_arn_and_nothing_else() {
        for arn in [
            "arn:aws:codestar-notifications:us-east-1:000000000000:wrongsegment/r1",
            "arn:aws:codepipeline:eu-west-1:123456789012:notificationrule/r2",
            "",
        ] {
            let stated = insufficient_permissions(arn);
            let expected = format!(
                "You don't have sufficient permissions to perform operations on the following \
                 resource: {arn}. For more information, see the notifications feature \
                 documentation in the user guide for the Developer Tools console."
            );
            assert_eq!(
                stated, expected,
                "case {arn:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
