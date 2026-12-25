// SPDX-License-Identifier: CC0-1.0

//! The resource-based policy a bot or a bot alias of this control plane carries: what
//! `CreateResourcePolicy` records, what `UpdateResourcePolicy` replaces, what
//! `DescribeResourcePolicy` reads back and what `DeleteResourcePolicy` removes.
//!
//! A policy is attached to ONE resource — "the Amazon Resource Name (ARN) of the bot or
//! bot alias that the resource policy is attached to" — so the ARN a request carries is
//! read for WHICH resource of this store it names ([`policy_resource`]) and the policy is
//! held under that resource rather than under the ARN's text: the same bot addressed from
//! another Region's spelling of its ARN carries the same one policy.
//!
//! A resource has to exist before a policy can be attached to it, so `CreateResourcePolicy`
//! resolves the ARN against the stored bots and aliases first; an ARN naming neither is
//! reported as the resource that has to be created before a policy can be attached to it
//! ([`no_policy_resource`]), the same sentence the read of a policy states for that
//! condition.
//!
//! Every edit of a policy mints the next REVISION of it ([`ResourcePolicy::revision_id`]),
//! which is the token the operations that edit a policy take as `expectedRevisionId`: "the
//! identifier of the revision to edit. If this ID doesn't match the current revision
//! number, Amazon Lex returns an exception", and a request carrying none edits whatever
//! revision the store holds ([`ResourcePolicy::edited_at_revision`]).

use super::*;

/// The `aws.api#service$arnNamespace` of the Lex family, and so the vendor field of every
/// ARN this control plane's resources are named by
/// (`smithy_query(query="service_info")` reports `arnNamespace` `lex`).
pub const LEX_ARN_VENDOR: &str = "lex";

/// How a bot's ARN names it: `arn:aws:lex:<region>:<account>:bot/<botId>`.
pub const BOT_ARN_RESOURCE_TYPE: &str = "bot";

/// How a bot alias's ARN names it:
/// `arn:aws:lex:<region>:<account>:bot-alias/<botId>/<botAliasId>`.
pub const BOT_ALIAS_ARN_RESOURCE_TYPE: &str = "bot-alias";

/// The revision a policy carries the moment it is created: the modelled `RevisionId` is a
/// decimal number (`@pattern("^[0-9]+$")`, `@length(min:1,max:5)`), counted from one, and
/// every edit of the policy mints the next one.
pub const FIRST_POLICY_REVISION: u32 = 1;

/// The largest revision the modelled `RevisionId` can carry: the shape is at most five
/// characters of `[0-9]`, so the counter stops here rather than minting a value the
/// response member could not hold.
pub const LAST_POLICY_REVISION: u32 = 99_999;

/// Which resource of this control plane an `AmazonResourceName` a policy request carries
/// names: the two kinds of resource a Lex V2 resource policy can be attached to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyResource {
    /// A bot, named by the `botId` its create minted.
    Bot { bot_id: String },
    /// One alias of one bot, named by that bot and the `botAliasId` of the alias.
    BotAlias {
        bot_id: String,
        bot_alias_id: String,
    },
}

impl PolicyResource {
    /// The key the policy of this resource is held under: the resource field of its ARN,
    /// which names the resource and nothing about the account, the Region or the partition
    /// the ARN was spelled with.
    #[must_use]
    pub fn policy_key(&self) -> String {
        match self {
            Self::Bot { bot_id } => format!("{BOT_ARN_RESOURCE_TYPE}/{bot_id}"),
            Self::BotAlias {
                bot_id,
                bot_alias_id,
            } => format!("{BOT_ALIAS_ARN_RESOURCE_TYPE}/{bot_id}/{bot_alias_id}"),
        }
    }
}

/// The resource `resource_arn` names, or `None` when it names no resource a Lex V2
/// resource policy can be attached to.
///
/// The ARN is read through the one parse every service reads a caller-supplied ARN with
/// (`service_common::arn`): it has to be a well-formed ARN of the Lex vendor, and its
/// resource field has to be one of the two forms above, with every identifier present.
/// The Region and the account are deliberately not matched — this store serves one
/// account and the resources it holds are not per-Region — so what decides is the
/// resource the ARN addresses.
#[must_use]
pub fn policy_resource(resource_arn: &str) -> Option<PolicyResource> {
    let arn = ::service_common::arn::parse_of(resource_arn, LEX_ARN_VENDOR)?;
    let mut fields = arn.resource.split('/');
    let resource_type = fields.next()?;
    let resolved = match resource_type {
        BOT_ARN_RESOURCE_TYPE => PolicyResource::Bot {
            bot_id: non_empty(fields.next())?.to_string(),
        },
        BOT_ALIAS_ARN_RESOURCE_TYPE => PolicyResource::BotAlias {
            bot_id: non_empty(fields.next())?.to_string(),
            bot_alias_id: non_empty(fields.next())?.to_string(),
        },
        _ => return None,
    };
    // An ARN carrying more path than the form names addresses something else again.
    if fields.next().is_some() {
        return None;
    }
    Some(resolved)
}

/// `field` when it is there and not empty: an identifier an ARN leaves empty names
/// nothing.
fn non_empty(field: Option<&str>) -> Option<&str> {
    field.filter(|value| !value.is_empty())
}

/// What this control plane says when a request names a resource that has no resource
/// policy: the fixed head `There is no policy for resourceArn `, the ARN exactly as the
/// request spelled it, and the fixed tail that says what to do about it.
///
/// This is the sentence a read of a policy that is not there answers, which is the
/// recorded wording of the modelled `ResourceNotFoundException` for this slice ("You asked
/// to describe a resource that doesn't exist"), and the one every operation of the slice
/// that requires an attached policy — the read, the replace and the delete — states.
#[must_use]
pub fn no_policy_for_resource(resource_arn: &str) -> String {
    format!(
        "There is no policy for resourceArn {resource_arn}. Create a resource-based policy \
         and try your request again."
    )
}

/// What a READ of a policy says when the `resourceArn` names no resource of this control
/// plane at all: the fixed head `A resource policy can't be retrieved because resource `, the
/// ARN exactly as the request spelled it, and the fixed tail that says to create the resource
/// first.
///
/// `DescribeResourcePolicy` models ONE not-found error for two conditions that call for
/// different remediations, and tells them apart by the sentence it states: the resource the
/// ARN names may not exist — nothing a policy could be attached to, so the way forward is to
/// create it — or it may exist and carry no policy, which is [`no_policy_for_resource`] and
/// says to create a policy. The ARN from the request is the only variable part of either.
#[must_use]
pub fn no_policy_resource(resource_arn: &str) -> String {
    format!(
        "A resource policy can't be retrieved because resource {resource_arn} doesn't exist. \
         Create the resource before creating a policy for it."
    )
}

/// What it says when a CREATE is given a resource that already carries a policy.
///
/// `CreateResourcePolicy` "creates a NEW resource policy" and takes no
/// `expectedRevisionId`, while `UpdateResourcePolicy` is the operation that "replaces the
/// existing resource policy for a bot or bot alias with a new one" — so the precondition
/// the create's modelled `PreconditionFailedException` (HTTP 412) states is that the
/// resource carries no policy yet. The sentence states what could not be done, the
/// resource it could not be done for, and the two ways out of it — update the policy that
/// is there, or remove it first — with the ARN from the request as its only variable part.
#[must_use]
pub fn policy_already_exists(resource_arn: &str) -> String {
    format!(
        "Couldn't create policy because one exists for resourceArn {resource_arn}. To create \
         a new policy for the resource, either update the existing policy or remove the \
         existing policy before creating a new one."
    )
}

/// What it says when an edit names a revision that is not the policy's current one: the
/// `expectedRevisionId` the request carried and the ARN it named, and nothing else — the
/// revision the store actually holds is NOT part of the sentence, so the only way to learn
/// it is the read the sentence points the caller at.
///
/// `expectedRevisionId` is documented as "the identifier of the revision to edit. If this
/// ID doesn't match the current revision number, Amazon Lex returns an exception", and the
/// exception the operations that take it model for it is `PreconditionFailedException`
/// (HTTP 412). The sentence names the member whose value failed the precondition and the
/// resource whose policy it was checked against, then states the two ways out of it:
/// dropping the member, or re-reading the revision with `DescribeResourcePolicy`. It is
/// the one wording for every operation of this slice that takes `expectedRevisionId`.
#[must_use]
pub fn policy_revision_mismatch(expected: &str, resource_arn: &str) -> String {
    format!(
        "The request failed because the expectedRevisionId {expected} in the request for a \
         policy of resource {resource_arn} doesn't match the current revisionId. Remove the \
         expectedRevisionId field, or use the DescribeResourcePolicy operation to retrieve \
         the latest revisionId and try again."
    )
}

/// What it says when the `policy` a request carries is not a resource-based policy
/// document, whichever clause of the IAM JSON policy language the document broke.
///
/// The member is documented as "a JSON structure that contains one or more statements that
/// define the policy. The policy must follow the IAM syntax … If the policy isn't valid,
/// Amazon Lex returns a validation exception", and the modelled `Policy` shape bounds only
/// its length — so the grammar is read by this service, through the ONE reading of that
/// language (`service_common::iam_policy`), and a document outside it is refused rather
/// than stored as a policy no reader could evaluate.
///
/// The sentence is FIXED in its entirety: it names neither the clause that was broken nor
/// any part of the document, and points the caller at the format of what it sent — so a
/// client matching on it reads the same text for every document outside the language.
pub const INVALID_POLICY_DOCUMENT_MESSAGE: &str =
    "The resource policy isn't valid. Check the policy format and try your request again.";

/// The resource policy of one bot or bot alias, as the create recorded it and every later
/// read reports it.
#[derive(Debug, Clone)]
pub struct ResourcePolicy {
    /// The policy document, with the insignificant whitespace between its JSON tokens
    /// dropped: a document this service takes as an opaque string member is reported back
    /// in that one form, so a caller that diffs or hashes what a read gives it sees a
    /// difference only when the document itself differs
    /// (`service_common::json_document::minified`).
    pub policy: String,
    /// Which revision of this policy the store holds: counted from
    /// [`FIRST_POLICY_REVISION`] and advanced by every edit.
    pub revision: u32,
}

impl ResourcePolicy {
    /// The policy a create records: the document it carried, at the first revision.
    #[must_use]
    pub fn created(policy: &str) -> Self {
        Self {
            policy: ::service_common::json_document::minified(policy),
            revision: FIRST_POLICY_REVISION,
        }
    }

    /// Replace the document with `policy` and mint the next revision of it.
    pub fn replace(&mut self, policy: &str) {
        self.policy = ::service_common::json_document::minified(policy);
        self.revision = self.revision.saturating_add(1).min(LAST_POLICY_REVISION);
    }

    /// This revision as the modelled `RevisionId` carries it: the decimal number.
    #[must_use]
    pub fn revision_id(&self) -> String {
        self.revision.to_string()
    }

    /// Whether a request asking to edit revision `expected` is editing the revision the
    /// store holds. A request naming NO revision edits the current one, whatever it is:
    /// "if you don't specify a revision ID, Amazon Lex will delete the current policy".
    #[must_use]
    pub fn edited_at_revision(&self, expected: Option<&str>) -> bool {
        expected.is_none_or(|expected| expected == self.revision_id())
    }

    /// The sentence that refuses an edit of this policy naming revision `expected`, or
    /// `None` when that edit is of the revision the store holds
    /// ([`ResourcePolicy::edited_at_revision`]) and so is served. The one place the
    /// precondition every edit of a policy carries is decided and worded, so the two
    /// operations that take `expectedRevisionId` cannot come to differ about it.
    #[must_use]
    pub fn revision_refusal(&self, expected: Option<&str>, resource_arn: &str) -> Option<String> {
        let expected = expected.filter(|expected| !self.edited_at_revision(Some(expected)))?;
        Some(policy_revision_mismatch(expected, resource_arn))
    }
}

impl ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State {
    /// Whether this store holds the bot or bot alias `resource` names, with any due status
    /// transition of it applied first — so a resource whose create has settled by the
    /// clock is found exactly as a read of it would find it.
    pub fn holds_policy_resource(&mut self, resource: &PolicyResource) -> bool {
        match resource {
            PolicyResource::Bot { bot_id } => self.settled_bot(bot_id).is_some(),
            PolicyResource::BotAlias {
                bot_id,
                bot_alias_id,
            } => self.settled_bot_alias(bot_id, bot_alias_id).is_some(),
        }
    }

    /// The policy attached to `resource`, or `None` when it carries none.
    #[must_use]
    pub fn resource_policy(&self, resource: &PolicyResource) -> Option<&ResourcePolicy> {
        self.resource_policies.get(&resource.policy_key())
    }

    /// Attach `policy` to `resource` as its FIRST revision, and answer the record stored.
    pub fn create_resource_policy(
        &mut self,
        resource: &PolicyResource,
        policy: &str,
    ) -> ResourcePolicy {
        let created = ResourcePolicy::created(policy);
        self.resource_policies
            .insert(resource.policy_key(), created.clone());
        created
    }

    /// Replace the document of the policy attached to `resource` and answer the record as
    /// it now stands, or `None` when it carries no policy to replace.
    pub fn replace_resource_policy(
        &mut self,
        resource: &PolicyResource,
        policy: &str,
    ) -> Option<ResourcePolicy> {
        let stored = self.resource_policies.get_mut(&resource.policy_key())?;
        stored.replace(policy);
        Some(stored.clone())
    }

    /// Remove the policy attached to `resource` and answer the record that went, or `None`
    /// when it carries none.
    pub fn remove_resource_policy(&mut self, resource: &PolicyResource) -> Option<ResourcePolicy> {
        self.resource_policies.remove(&resource.policy_key())
    }

    /// Remove the policy attached to a bot AND the policy attached to each of its aliases, and
    /// answer how many policies went.
    ///
    /// A policy is attached to a resource, so it cannot outlive the resource it is attached
    /// to: deleting a bot deletes the bot's aliases with it, and the policies of all of them
    /// go the same way, which is why a delete of a bot performs the work of removing them.
    /// Call it BEFORE the aliases themselves are dropped, so the aliases whose policies go are
    /// the ones the bot still holds.
    pub fn remove_resource_policies_of_bot(&mut self, bot_id: &str) -> usize {
        let mut attached = vec![PolicyResource::Bot {
            bot_id: bot_id.to_string(),
        }];
        attached.extend(
            self.bot_aliases_of_bot(bot_id)
                .map(|alias| PolicyResource::BotAlias {
                    bot_id: bot_id.to_string(),
                    bot_alias_id: alias.bot_alias_id.clone(),
                }),
        );
        attached
            .iter()
            .filter(|resource| self.remove_resource_policy(resource).is_some())
            .count()
    }

    /// Add `statement` to the policy attached to `resource`, creating that policy when the
    /// resource carries none, and answer the record as it now stands.
    ///
    /// "If a resource policy exists, the statement is added to the current resource policy.
    /// If a policy doesn't exist, a new policy is created"
    /// (`CreateResourcePolicyStatement`), which is why this one call serves both: a caller
    /// builds a policy up statement by statement without ever naming the document.
    pub fn add_policy_statement(
        &mut self,
        resource: &PolicyResource,
        statement: ::serde_json::Value,
    ) -> ResourcePolicy {
        let stored = self
            .resource_policies
            .entry(resource.policy_key())
            .or_insert_with(ResourcePolicy::empty);
        stored.add_statement(statement);
        stored.clone()
    }

    /// Remove the statement `statement_id` names from the policy attached to `resource` and
    /// answer the record as it now stands, or `None` when the policy holds no statement
    /// under that name.
    ///
    /// Removing the LAST statement removes the policy itself: a resource policy is the
    /// statements it holds, so a document with none left is no policy at all and the reads
    /// that require one answer the resource that carries none
    /// ([`no_policy_for_resource`]). The record answered is the one the removal left, which
    /// for that last statement is a policy holding nothing — the revision the delete minted,
    /// which is what the call reports back.
    pub fn remove_policy_statement(
        &mut self,
        resource: &PolicyResource,
        statement_id: &str,
    ) -> Option<ResourcePolicy> {
        let key = resource.policy_key();
        let stored = self.resource_policies.get_mut(&key)?;
        if !stored.remove_statement(statement_id) {
            return None;
        }
        let left = stored.clone();
        if left.statement_ids().is_empty() {
            self.resource_policies.remove(&key);
        }
        Some(left)
    }
}

/// The policy-language version every document this service WRITES declares: the current one
/// of the two the language defines (`service_common::iam_policy::POLICY_VERSIONS`), which is
/// the version IAM documents every new policy should use.
pub const WRITTEN_POLICY_VERSION: &str = ::service_common::iam_policy::POLICY_VERSIONS[0];

/// The element one statement carries its NAME under: `statementId` "is the same as the Sid
/// IAM property" (`CreateResourcePolicyStatement`), which is how the IAM JSON policy
/// language spells it (`service_common::iam_policy::STATEMENT_ELEMENTS`).
pub const STATEMENT_ID_ELEMENT: &str = "Sid";

/// What this control plane says when a statement call names a statement the policy does not
/// hold: the `statementId` the request asked for and the resource it named, both from the
/// request, and a tail that says to check the name being deleted.
///
/// `statementId` is documented as "the name of the statement" and "must be unique within the
/// policy", so a name the policy carries no statement under addresses nothing for a delete
/// to remove — which is the modelled `ResourceNotFoundException` ("You asked to describe a
/// resource that doesn't exist"), stated as the member that did not resolve, the resource
/// whose policy was searched, and what to correct.
#[must_use]
pub fn no_policy_statement(statement_id: &str, resource_arn: &str) -> String {
    format!(
        "The statementId {statement_id} doesn't exist in the policy for resource \
         {resource_arn}. Check the statementId to delete and try your request again."
    )
}

/// What it says when a CREATE names a statement the policy already holds: "the statement
/// name must be unique within the policy", so a name already in it is the conflicting state
/// the modelled `ConflictException` (HTTP 409) reports.
#[must_use]
pub fn policy_statement_already_exists(statement_id: &str, resource_arn: &str) -> String {
    format!(
        "There is already a policy statement with the id {statement_id} for resourceArn \
         {resource_arn}. Use another statement id and try your request again."
    )
}

/// What it says when a statement names a principal that is neither one Amazon Web Services
/// service nor one IAM principal.
///
/// The modelled `Principal` carries a `service` and an `arn` and documents the rule its two
/// members are under — "You must provide a `service` or an `arn`, but not both in the same
/// statement" — which the shape itself cannot express, so a statement breaking it is refused
/// with the modelled `ValidationException` rather than stored as a statement naming nobody or
/// naming two principals at once.
#[must_use]
pub const fn invalid_policy_principal() -> &'static str {
    "Each principal of a policy statement must specify either a service or an arn, but not \
     both. Correct the principal and try your request again."
}

impl ResourcePolicy {
    /// The policy a statement call starts from when the resource carries none: a document
    /// declaring the current policy version and holding no statement yet, before the
    /// revision the first statement mints.
    ///
    /// It is never reported in this state — the call that creates it adds its statement
    /// before the store is unlocked, and the delete that empties it removes the record (see
    /// [`ComAmazonawsLexmodelsv2Lexmodelbuildingservicev2State::remove_policy_statement`]) —
    /// so a policy a read reports always holds at least one statement.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            policy: ::service_common::json_document::minified(
                &::serde_json::json!({
                    "Version": WRITTEN_POLICY_VERSION,
                    ::service_common::iam_policy::REQUIRED_POLICY_ELEMENT: [],
                })
                .to_string(),
            ),
            // The first statement mints revision [`FIRST_POLICY_REVISION`], the same way
            // every later edit mints the next one.
            revision: 0,
        }
    }

    /// The `Sid` of every statement this policy holds, in the order the document writes
    /// them: what a statement call checks a name against.
    #[must_use]
    pub fn statement_ids(&self) -> Vec<String> {
        self.statements()
            .iter()
            .filter_map(|statement| {
                statement
                    .get(STATEMENT_ID_ELEMENT)
                    .and_then(::serde_json::Value::as_str)
                    .map(str::to_string)
            })
            .collect()
    }

    /// Add `statement` to this policy's statements and mint the next revision of it.
    pub fn add_statement(&mut self, statement: ::serde_json::Value) {
        let mut statements = self.statements();
        statements.push(statement);
        self.write_statements(statements);
    }

    /// Remove the statement `statement_id` names and mint the next revision of this policy,
    /// or answer `false` when it holds no statement under that name — in which case the
    /// policy and its revision are left exactly as they were.
    pub fn remove_statement(&mut self, statement_id: &str) -> bool {
        let before = self.statements();
        let left: Vec<::serde_json::Value> = before
            .iter()
            .filter(|statement| {
                statement
                    .get(STATEMENT_ID_ELEMENT)
                    .and_then(::serde_json::Value::as_str)
                    != Some(statement_id)
            })
            .cloned()
            .collect();
        if left.len() == before.len() {
            return false;
        }
        self.write_statements(left);
        true
    }

    /// The statements this policy's document holds, read through the one reading of the IAM
    /// JSON policy language this tree has
    /// (`service_common::iam_policy::statements`) — so a document is read for its
    /// statements exactly as the evaluation of it reads them, whether it writes one
    /// statement or a list of them.
    fn statements(&self) -> Vec<::serde_json::Value> {
        let document: ::serde_json::Value = match ::serde_json::from_str(&self.policy) {
            Ok(document) => document,
            // Not a readable document at all: there is nothing in it to keep, and the
            // statement this call is about is what the policy comes to hold.
            Err(_) => return Vec::new(),
        };
        ::service_common::iam_policy::statements(&document)
            .into_iter()
            .cloned()
            .collect()
    }

    /// Replace this policy's statements with `statements` and mint the next revision of it.
    ///
    /// The document is rewritten rather than edited in place, so a policy a statement call
    /// built and one a caller supplied whole are reported in the same one layout every
    /// stored document is reported in ([`ResourcePolicy::replace`]).
    fn write_statements(&mut self, statements: Vec<::serde_json::Value>) {
        let document = ::serde_json::json!({
            "Version": WRITTEN_POLICY_VERSION,
            ::service_common::iam_policy::REQUIRED_POLICY_ELEMENT:
                ::serde_json::Value::Array(statements),
        });
        self.replace(&document.to_string());
    }
}
