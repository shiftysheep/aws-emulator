// SPDX-License-Identifier: CC0-1.0

//! The condition context ONE authorization decision of this service publishes: the keys a
//! `Condition` clause of the caller's policies is decided from, and the keys the request
//! MODELS whether or not it carries a value for each.
//!
//! Both faces of this service ask one evaluator about one principal — a signed API call
//! ([`super::identity_authorization`]) and the git transport
//! ([`super::git_authorization`]) — so the context each of them publishes is built here
//! once: a clause both faces can decide must not be decided differently by them.
//!
//! What a decision of this service publishes:
//!
//! * **the tags of the repository the request addresses**, as
//!   [`RESOURCE_TAG_PREFIX`]`<key>` — "compares the tag key-value pair that you specify in
//!   the policy with the key-value pair attached to the resource". One entry per tag the
//!   repository carries AT REQUEST TIME, and the FAMILY itself as a published name, so a
//!   key of it the context does not carry is a tag the repository does not have rather
//!   than a key this emulator does not model: that is what lets `Null`, `IfExists` and the
//!   set qualifiers over a tag key be decided here at all. Nothing is cached — every
//!   request reads the tags as they stand — which is what makes removing a tag revoke the
//!   grant conditioned on it and putting it back restore it.
//!
//!   A request whose repository this service holds no record of publishes NEITHER the
//!   values nor the family: that tag set is not known, which is not the same as known to
//!   be empty, so a clause over the family is left undecided and the fail-closed reading
//!   applies — an `Allow` that may not hold grants nothing, a `Deny` that may hold still
//!   refuses.
//! * **the reference a step is about**, the service's own
//!   [`super::git_authorization::REFERENCES_KEY`], declared by both faces and carrying a
//!   value only for the git transport's per-reference steps; an API call answers it with
//!   nothing, whichever branch the request names (the reasoning is in
//!   [`super::identity_authorization`]).
//!
//! Every other condition key stays undeclared, so a clause over one of those leaves its
//! statement undecided rather than being guessed at.

use ::service_common::iam_authorization::{self as iam};
use ::std::collections::BTreeMap;

/// The GLOBAL condition key naming ONE tag of the resource a request addresses, written up
/// to and including the separator its members are named after it by: "`aws:ResourceTag/`
/// `tag-key` — compares the tag key-value pair that you specify in the policy with the
/// key-value pair attached to the resource".
///
/// CodeCommit's own IAM surface names no second spelling of it — a repository's tags are
/// reached through the global key alone — so this is the one prefix a decision of this
/// service answers a tag clause under.
pub const RESOURCE_TAG_PREFIX: &str = "aws:ResourceTag/";

/// The condition keys one decision of this service reads: the values it knows, and the
/// keys it models whether or not it carries a value for each (see the module docs).
#[derive(Debug, Clone, Default)]
pub struct ConditionContext {
    /// The `(key, value)` pairs this request knows.
    context: Vec<(String, String)>,
    /// The keys it models, families included (a trailing separator names the whole
    /// family).
    published: Vec<&'static str>,
}

impl ConditionContext {
    /// The context of one decision: the `tags` of the repository it is taken on, where
    /// this service knows that tag set, and the `reference` the step is about, where the
    /// step is about one.
    #[must_use]
    pub fn new(tags: Option<&BTreeMap<String, String>>, reference: Option<&str>) -> Self {
        // The reference key is DECLARED by every decision of this service, whether or not
        // this step carries a value for it: absence means the step is about no reference,
        // not that the key is unknown here.
        let mut published = vec![super::git_authorization::REFERENCES_KEY];
        let mut context: Vec<(String, String)> = Vec::new();
        if let Some(reference) = reference {
            context.push((
                super::git_authorization::REFERENCES_KEY.to_string(),
                reference.to_string(),
            ));
        }
        if let Some(tags) = tags {
            context.extend(
                tags.iter()
                    .map(|(key, value)| (format!("{RESOURCE_TAG_PREFIX}{key}"), value.clone())),
            );
            published.push(RESOURCE_TAG_PREFIX);
        }
        Self { context, published }
    }

    /// The access request a decision about `action` on `resource` is taken from, carrying
    /// this context.
    ///
    /// An identity-based document states no `Principal` element, so the decision rests on
    /// the action, the resource and the condition context; this service publishes no
    /// resource-based policy of its own (its model declares no policy operation and no
    /// policy member), so the identity-based decision is the whole decision.
    #[must_use]
    pub fn request<'a>(&'a self, action: &'a str, resource: &'a str) -> iam::Request<'a> {
        iam::Request::new(action, resource, &[])
            .with_context(&self.context)
            .with_published_keys(&self.published)
    }
}

#[cfg(test)]
mod tests {
    use ::service_common::iam_authorization::Decision;

    use super::*;

    /// The tags a repository of these rows carries.
    fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a clause over a tag of the addressed resource is decided from the tags that
    /// resource carries at request time — the family is published, so a key the resource
    /// does not carry is a key with no value rather than an unknown key — while a resource
    /// whose tag set is not known leaves such a clause undecided.
    ///
    /// The rows span what the rule generalises over: the operator families a tag clause is
    /// written with (equality, negated equality, pattern, presence), a key the resource
    /// carries and one it does not, a value that differs, and a tag set that is known
    /// empty against one that is not known at all.
    #[test]
    fn a_tag_clause_is_decided_from_the_tags_the_resource_carries() {
        let carried = tags(&[("access-team", "platform"), ("tier", "gold")]);
        let empty: BTreeMap<String, String> = BTreeMap::new();
        /// One row: the clause, the tags the resource carries (`None` where its tag set is
        /// not known) and the decision the clause then reaches.
        struct Row<'tags> {
            case: &'static str,
            clause: ::serde_json::Value,
            carried: Option<&'tags BTreeMap<String, String>>,
            expected: Decision,
        }
        let rows: Vec<Row<'_>> = vec![
            Row {
                case: "the pair the resource carries",
                clause: ::serde_json::json!({"StringEquals": {"aws:ResourceTag/access-team": "platform"}}),
                carried: Some(&carried),
                expected: Decision::Allowed,
            },
            Row {
                case: "another value of a key the resource carries",
                clause: ::serde_json::json!({"StringEquals": {"aws:ResourceTag/access-team": "payments"}}),
                carried: Some(&carried),
                expected: Decision::NotStated,
            },
            Row {
                case: "a key the resource does not carry",
                clause: ::serde_json::json!({"StringEquals": {"aws:ResourceTag/owner": "platform"}}),
                carried: Some(&carried),
                expected: Decision::NotStated,
            },
            Row {
                case: "a pattern over a key the resource carries",
                clause: ::serde_json::json!({"StringLike": {"aws:ResourceTag/tier": "go*"}}),
                carried: Some(&carried),
                expected: Decision::Allowed,
            },
            Row {
                case: "a negated comparison over a key the resource does not carry",
                clause: ::serde_json::json!({"StringNotEquals": {"aws:ResourceTag/owner": "platform"}}),
                carried: Some(&carried),
                expected: Decision::Allowed,
            },
            Row {
                case: "a presence test over a key the resource carries",
                clause: ::serde_json::json!({"Null": {"aws:ResourceTag/access-team": "false"}}),
                carried: Some(&carried),
                expected: Decision::Allowed,
            },
            Row {
                case: "a presence test over a resource carrying no tag at all",
                clause: ::serde_json::json!({"Null": {"aws:ResourceTag/access-team": "true"}}),
                carried: Some(&empty),
                expected: Decision::Allowed,
            },
            Row {
                case: "the same pair on a resource carrying no tag at all",
                clause: ::serde_json::json!({"StringEquals": {"aws:ResourceTag/access-team": "platform"}}),
                carried: Some(&empty),
                expected: Decision::NotStated,
            },
            Row {
                case: "the same pair on a resource whose tag set is not known",
                clause: ::serde_json::json!({"StringEquals": {"aws:ResourceTag/access-team": "platform"}}),
                carried: None,
                expected: Decision::NotStated,
            },
            Row {
                case: "a presence test on a resource whose tag set is not known",
                clause: ::serde_json::json!({"Null": {"aws:ResourceTag/access-team": "true"}}),
                carried: None,
                expected: Decision::NotStated,
            },
        ];
        let resource = "arn:aws:codecommit:eu-west-1:000000000000:ledger";
        for row in rows {
            let Row {
                case,
                clause,
                carried,
                expected,
            } = row;
            let document = ::serde_json::json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": "codecommit:GetFile",
                    "Resource": "*",
                    "Condition": clause,
                }],
            })
            .to_string();
            let context = ConditionContext::new(carried, None);
            let reached = iam::identity_decision(
                ::std::slice::from_ref(&document),
                &context.request("codecommit:GetFile", resource),
            );
            assert_eq!(
                reached, expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }

    /// RULE: a `Deny` conditioned on a tag of the addressed resource refuses exactly while
    /// that resource carries the pair — the same reading as a grant, which is what keeps
    /// one tag set deciding both effects.
    #[test]
    fn a_deny_conditioned_on_a_tag_refuses_while_the_resource_carries_it() {
        let document = ::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [
                { "Effect": "Allow", "Action": "codecommit:*", "Resource": "*" },
                {
                    "Effect": "Deny",
                    "Action": "codecommit:GetFile",
                    "Resource": "*",
                    "Condition": {"StringEquals": {"aws:ResourceTag/stage": "locked"}},
                },
            ],
        })
        .to_string();
        let resource = "arn:aws:codecommit:eu-west-1:000000000000:ledger";
        // (case, the tags the resource carries, the decision)
        let locked = tags(&[("stage", "locked")]);
        let open = tags(&[("stage", "open")]);
        let rows: Vec<(&str, &BTreeMap<String, String>, Decision)> = vec![
            ("the resource the deny names", &locked, Decision::Denied),
            ("another value of that key", &open, Decision::Allowed),
        ];
        for (case, carried, expected) in rows {
            let context = ConditionContext::new(Some(carried), None);
            let reached = iam::identity_decision(
                ::std::slice::from_ref(&document),
                &context.request("codecommit:GetFile", resource),
            );
            assert_eq!(
                reached, expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }
}
