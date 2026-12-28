// SPDX-License-Identifier: CC0-1.0

//! What a CREATE's `@idempotencyToken` is BOUND to: the request it was first used with.
//!
//! One index for every create of this service, beside [`super::build_workflow_requests`],
//! which states the same rule for the one operation that already kept its own: a token makes
//! a request "complete no more than one time"
//! (`smithy_query(query="doc",shape="IdempotencyToken")`), which is a statement about ONE
//! request. So a token answers for the request it was first bound to, and a later create
//! carrying that token with ANY other content asks for something else: it is told its token
//! is already bound rather than answered with the resource the first request minted, because
//! answering would silently drop the work the second request asked for.
//!
//! The comparison is over the request's own members — each named as the API names it, with
//! the token itself left out, since that is what the two requests have in common — so two
//! spellings of one request compare alike and any change to any member is a change. The
//! members that DIFFER are what the refusal reports ([`token_bound_to_another_request_message`]),
//! so the index holds the members themselves rather than one digest of them.
//!
//! Scoped like the per-family token index beside it: per OPERATION (a token replayed against
//! another operation is an independent request) and per the scope that operation's own index
//! is keyed by — the Region the request addressed, or the policy a test case belongs to.

/// The most request bindings this index holds at once.
///
/// This index is written by every ADMITTED create, and — unlike the per-family token indexes,
/// whose entries are dropped with the resource they name — it is not keyed by a resource, so
/// it is bounded HERE instead: a binding that would take the index past this many evicts the
/// OLDEST one ([`CreateRequestBindings::bind`]), so no sequence of creates can grow it. A
/// token whose binding was evicted is compared against nothing and is answered exactly as the
/// family's own token index answers it.
///
/// Larger than every per-account resource quota this service enforces, so a caller working
/// inside those quotas never loses a live token's binding.
pub const MAX_CREATE_REQUEST_BINDINGS: usize = 10_000;

/// One create request's members as this index compares them: `(member, value)` pairs in the
/// order the operation states them, each value rendered from the typed request
/// ([`token_member`]).
pub type BoundCreateMembers = Vec<(String, String)>;

/// What one `@idempotencyToken` of one create is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BoundCreateRequest {
    /// The request's members, as [`token_member`] renders them.
    members: BoundCreateMembers,
    /// When this binding was made, counted in bindings: the order
    /// [`MAX_CREATE_REQUEST_BINDINGS`] evicts by.
    ordinal: u64,
}

/// Every create request an `@idempotencyToken` of this service is bound to, keyed by
/// `(operation, scope, token)`.
#[derive(Debug, Default)]
pub struct CreateRequestBindings {
    bindings: ::std::collections::HashMap<(&'static str, String, String), BoundCreateRequest>,
    /// How many bindings this index has made; the order it evicts by.
    bound: u64,
}

impl CreateRequestBindings {
    /// The members of `members` that DIFFER from the request `token` is already bound to, or
    /// `None` when the token is bound to nothing, carries nothing, or carries exactly this
    /// request.
    ///
    /// A member the bound request did not carry at all, and one this request does not, are
    /// both differences: a create that adds or drops a member asks for another resource.
    #[must_use]
    pub fn changed_members(
        &self,
        operation: &'static str,
        scope: &str,
        token: Option<&str>,
        members: &[(String, String)],
    ) -> Option<Vec<String>> {
        let bound = self
            .bindings
            .get(&(operation, scope.to_string(), token?.to_string()))?;
        let changed = changed_members(&bound.members, members);
        (!changed.is_empty()).then_some(changed)
    }

    /// Bind `token` to the request `members` state, so a later create carrying it is compared
    /// against this one. A create carrying no token binds nothing: there is nothing for a
    /// later request to be compared against.
    pub fn bind(
        &mut self,
        operation: &'static str,
        scope: &str,
        token: Option<&str>,
        members: BoundCreateMembers,
    ) {
        let Some(token) = token else {
            return;
        };
        let key = (operation, scope.to_string(), token.to_string());
        self.bound = self.bound.saturating_add(1);
        if !self.bindings.contains_key(&key) {
            self.evict_until_there_is_room();
        }
        self.bindings.insert(
            key,
            BoundCreateRequest {
                members,
                ordinal: self.bound,
            },
        );
    }

    /// Drop the oldest bindings until one more fits inside [`MAX_CREATE_REQUEST_BINDINGS`].
    fn evict_until_there_is_room(&mut self) {
        while self.bindings.len() >= MAX_CREATE_REQUEST_BINDINGS {
            let Some(oldest) = self
                .bindings
                .iter()
                .min_by_key(|(_, bound)| bound.ordinal)
                .map(|(key, _)| key.clone())
            else {
                return;
            };
            self.bindings.remove(&oldest);
        }
    }
}

/// The members `submitted` states differently from `bound`, in `submitted`'s own order,
/// followed by the ones `bound` carried and `submitted` does not.
fn changed_members(bound: &[(String, String)], submitted: &[(String, String)]) -> Vec<String> {
    let mut changed: Vec<String> = submitted
        .iter()
        .filter(|(member, value)| {
            bound
                .iter()
                .find(|(bound_member, _)| bound_member == member)
                .is_none_or(|(_, bound_value)| bound_value != value)
        })
        .map(|(member, _)| member.clone())
        .collect();
    for (member, _) in bound {
        let missing = !submitted
            .iter()
            .any(|(submitted_member, _)| submitted_member == member);
        if missing && !changed.contains(member) {
            changed.push(member.clone());
        }
    }
    changed
}

/// One member of a create request as this index compares it: the name the API states the
/// member under, and the value the typed request carries, rendered from the request's own
/// shape.
///
/// Taken over the DESERIALIZED request rather than over the request bytes, so two spellings of
/// one request — members in another order, a different JSON formatting — compare alike, while
/// any change to a member's value is a change. The value is read through
/// [`::std::fmt::Debug`], which every request shape of this service derives, so a nested
/// structure, a list and an absent optional member each render as themselves and an absent
/// member never renders as an empty one.
#[must_use]
pub fn token_member(member: &str, value: &dyn ::std::fmt::Debug) -> (String, String) {
    (member.to_string(), format!("{value:?}"))
}

/// What a create answers when its `@idempotencyToken` is already bound to ANOTHER request:
/// the token is in use for a request that is not this one.
///
/// RECORDED behaviour, resolved PER API for the reason [`super::pagination_tokens`] resolves
/// its sentence per API: a client that classifies token errors by message reads the one its own
/// API states, so the wording cannot be normalised across them. Amazon Bedrock's own default is
/// [`CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS`] — the sentence this service answers where the
/// API that answered states no other — while the APIs in
/// [`PER_API_TOKEN_BOUND_TO_ANOTHER_REQUEST`] word it their own way, one of them around the
/// members that differ ([`changed_members_sentence`]).
#[must_use]
pub fn token_bound_to_another_request_message(operation: &str, changed: &[String]) -> String {
    match PER_API_TOKEN_BOUND_TO_ANOTHER_REQUEST
        .iter()
        .find(|(name, _)| *name == operation)
        .map(|(_, sentence)| *sentence)
    {
        Some(CHANGED_MEMBERS) => changed_members_sentence(changed),
        Some(sentence) => sentence.to_string(),
        None => CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS.to_string(),
    }
}

/// The sentence this service answers for a token already bound to another request, where the
/// API that answered states no other.
///
/// RECORDED behaviour, and wholly FIXED text: it states that the request differs from the one
/// the token was used for and what a caller can do about it, and carries no part of the
/// request — neither the token nor a member — so the wording is the whole requirement.
pub const CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS: &str =
    "Your request contains different parameters from a previous request with the same client \
     token. Retry the request with a different client token or with the same request parameters \
     as the request that originally sent this client token.";

/// The marker [`PER_API_TOKEN_BOUND_TO_ANOTHER_REQUEST`] carries for an API whose sentence is
/// built from the members that DIFFER rather than fixed ([`changed_members_sentence`]).
const CHANGED_MEMBERS: &str = "{changed members}";

/// The APIs whose own answer for a token bound to another request is NOT
/// [`CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS`], each keyed by the operation name —
/// `Operation::NAME`, the operation's own identity, so an entry reaches exactly the API it was
/// recorded from.
const PER_API_TOKEN_BOUND_TO_ANOTHER_REQUEST: &[(&str, &str)] = &[
    // Worded around the members that differ, taken from the request.
    ("CreateEvaluationJob", CHANGED_MEMBERS),
    // Worded about the token alone.
    (
        "CreateAdvancedPromptOptimizationJob",
        "Client token already exists",
    ),
];

/// The sentence an API that words this refusal around the members that DIFFER answers: the
/// fixed text is `The request with same token already exist. You can't submit same request
/// with [`, `] fields changed.`; the variable part is that list, taken from the request.
#[must_use]
pub fn changed_members_sentence(changed: &[String]) -> String {
    format!(
        "The request with same token already exist. You can't submit same request with [{}] \
         fields changed.",
        changed.join(", ")
    )
}

/// What `CreatePromptRouter` answers for the same refusal.
///
/// RECORDED behaviour, and wholly FIXED text: that API words the refusal about the token
/// rather than about the members that differ, and names neither the token nor a member, so the
/// wording is the whole requirement. Held beside
/// [`token_bound_to_another_request_message`] for the reason
/// [`super::pagination_tokens`] holds a sentence per API: a client that classifies token
/// errors by message reads the one its own API states, so the wording cannot be normalised
/// across them.
pub const CLIENT_TOKEN_USED_WITH_OTHER_PARAMETERS: &str =
    "The client token was already used with different parameters.";

/// How the key a job encrypts its output under is rendered in a token binding where the
/// request named NONE.
///
/// A create that names no key still encrypts: "If not specified, the output is encrypted with
/// an Amazon-owned KMS key"
/// (`smithy_query(query="doc",shape="CreateAdvancedPromptOptimizationJobRequest",member="encryptionKeyArn")`).
/// So the key the token is bound to is the key the job USES, which for such a request is the
/// service's own — a key no request can name, which is why a second use of that token is
/// refused naming the key member however the replay spells it. Compared, never published, so
/// no modelled shape constrains it.
pub const SERVICE_OWNED_ENCRYPTION_KEY: &str = "the service's own key";

#[cfg(test)]
mod tests {
    use super::*;

    /// The members a create of some resource carries, for the tests below.
    fn members(name: &str, size: usize) -> BoundCreateMembers {
        vec![
            token_member("jobName", &name.to_string()),
            token_member("size", &size),
        ]
    }

    /// RULE: a token answers for the ONE request it was bound to — an identical replay reports
    /// no change, and a replay differing in any member reports exactly the members that
    /// differ.
    #[test]
    fn a_token_is_bound_to_the_request_it_was_first_used_with() {
        let mut index = CreateRequestBindings::default();
        index.bind("CreateThing", "us-west-2", Some("t1"), members("alpha", 1));

        // (case, the replay's members, the members the refusal must name)
        let rows: Vec<(&str, BoundCreateMembers, Vec<&str>)> = vec![
            ("an identical replay", members("alpha", 1), vec![]),
            ("another name", members("beta", 1), vec!["jobName"]),
            ("another size", members("alpha", 2), vec!["size"]),
            ("both changed", members("beta", 2), vec!["jobName", "size"]),
            (
                "a member dropped",
                vec![token_member("jobName", &"alpha".to_string())],
                vec!["size"],
            ),
            (
                "a member added",
                vec![
                    token_member("jobName", &"alpha".to_string()),
                    token_member("size", &1_usize),
                    token_member("tags", &vec!["a"]),
                ],
                vec!["tags"],
            ),
        ];
        for (case, submitted, expected) in rows {
            let changed = index.changed_members("CreateThing", "us-west-2", Some("t1"), &submitted);
            let expected: Option<Vec<String>> = (!expected.is_empty())
                .then(|| expected.iter().map(|member| (*member).to_string()).collect());
            assert_eq!(
                changed, expected,
                "case {case:?}: expected {expected:?}, got {changed:?}"
            );
        }
    }

    /// RULE, the scope half: a token is bound per operation and per scope, so the same token
    /// used by another operation, in another scope, or not used at all is bound to nothing.
    #[test]
    fn a_binding_belongs_to_one_operation_and_one_scope() {
        let mut index = CreateRequestBindings::default();
        index.bind("CreateThing", "us-west-2", Some("t1"), members("alpha", 1));

        // (case, operation, scope, token)
        let rows = [
            ("another operation", "CreateOther", "us-west-2", Some("t1")),
            ("another scope", "CreateThing", "eu-central-1", Some("t1")),
            ("another token", "CreateThing", "us-west-2", Some("t2")),
            ("no token at all", "CreateThing", "us-west-2", None),
        ];
        for (case, operation, scope, token) in rows {
            let changed = index.changed_members(operation, scope, token, &members("beta", 9));
            assert_eq!(
                changed, None,
                "case {case:?}: a token bound to nothing must report no change, got {changed:?}"
            );
        }
    }

    /// RULE, the bound: the index never holds more than
    /// [`MAX_CREATE_REQUEST_BINDINGS`] entries, however many creates bind one.
    #[test]
    fn the_index_is_bounded_by_its_own_cap() {
        let mut index = CreateRequestBindings::default();
        for ordinal in 0..(MAX_CREATE_REQUEST_BINDINGS + 64) {
            index.bind(
                "CreateThing",
                "us-west-2",
                Some(&format!("token-{ordinal}")),
                members("alpha", ordinal),
            );
            assert!(
                index.bindings.len() <= MAX_CREATE_REQUEST_BINDINGS,
                "case binding {ordinal}: the index holds at most \
                 {MAX_CREATE_REQUEST_BINDINGS} entries, it holds {}",
                index.bindings.len()
            );
        }
        // The newest binding survived the eviction, and the oldest did not.
        let newest = format!("token-{}", MAX_CREATE_REQUEST_BINDINGS + 63);
        assert_eq!(
            index.changed_members(
                "CreateThing",
                "us-west-2",
                Some(&newest),
                &members("beta", 0)
            ),
            Some(vec!["jobName".to_string(), "size".to_string()]),
            "case the newest binding: it must still answer for its own request"
        );
        assert_eq!(
            index.changed_members(
                "CreateThing",
                "us-west-2",
                Some("token-0"),
                &members("beta", 0)
            ),
            None,
            "case the oldest binding: it was evicted, so it is bound to nothing"
        );
    }

    /// RULE: the refusal names the members that differ where the API words it that way, and
    /// states this service's own sentence where it does not.
    #[test]
    fn the_refusal_is_worded_per_api() {
        let rows = [
            (
                "CreateEvaluationJob",
                vec!["KmsKeyId".to_string()],
                "The request with same token already exist. You can't submit same request with \
                 [KmsKeyId] fields changed.",
            ),
            (
                "CreateEvaluationJob",
                vec!["jobName".to_string(), "roleArn".to_string()],
                "The request with same token already exist. You can't submit same request with \
                 [jobName, roleArn] fields changed.",
            ),
            (
                "CreateAdvancedPromptOptimizationJob",
                vec!["jobName".to_string()],
                "Client token already exists",
            ),
            (
                "CreateGuardrail",
                vec!["description".to_string()],
                CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS,
            ),
            (
                "CreateModelImportJob",
                vec!["jobName".to_string()],
                CLIENT_TOKEN_CARRIES_DIFFERENT_PARAMETERS,
            ),
        ];
        for (operation, changed, expected) in rows {
            let stated = token_bound_to_another_request_message(operation, &changed);
            assert_eq!(
                stated, expected,
                "case {operation} {changed:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
