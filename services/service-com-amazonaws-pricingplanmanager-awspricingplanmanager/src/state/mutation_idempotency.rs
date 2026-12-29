// SPDX-License-Identifier: CC0-1.0

//! What the `clientToken` of a call that CHANGES a stored subscription stands for: the
//! request it was given to, and the answer that request was served.
//!
//! `clientToken` is "a unique, case-sensitive identifier that you provide to ensure the
//! request is handled only once"
//! (`smithy_query(query="doc",shape="ApprovePaidSubscriptionInput",member="clientToken")`,
//! the same sentence on every input of this service that carries the member). Handling a
//! request only once is a promise about a RETRY: a caller that loses the answer sends the
//! same request again under the same token, and the service has to answer it with what the
//! first call produced instead of weighing it a second time — the change has already been
//! made, so weighing it again can only refuse it, over the entity tag the first call moved
//! or over the state the first call left the record in.
//!
//! So a token is remembered WITH the request it was given to and WITH the answer that
//! request earned, and a later call carrying it is one of two things:
//!
//! * the same request — answered with the recorded answer, writing nothing;
//! * a different request — a caller mistake, because the token promised to stand for the
//!   first one, so it is the modelled `ConflictException` (HTTP 409), stated in the words
//!   this service already states it in
//!   ([`super::subscription_identity::client_token_parameters_differ`]).
//!
//! WHICH request a call made is its operation, the subscription it is addressed at, the
//! version of that subscription it was weighed against, and the operation's own remaining
//! input members ([`MutationRequest`]). The token is remembered per operation, because the
//! member belongs to one operation's input: a token given to one operation says nothing
//! about a call to another.
//!
//! A replayed change is answered with the record as the call that made it ANSWERED: the
//! answer of a change reports the change that call made, so re-reading the record would
//! report some other writer's change instead — and a change that ended the subscription has
//! no record left to read. It is the same reading a replayed `CreateSubscription` is given
//! ([`super::subscription_identity`]), which answers with the response its own minting call
//! served.

use std::collections::{HashMap, VecDeque};

use super::resource_set;
use super::subscription_identity::client_token_parameters_differ;
use super::SubscriptionRecord;
use crate::ops::types::ConflictException;

/// How many answered calls this store remembers a `clientToken` for.
///
/// AWS publishes no retention for an idempotency token, so this bound is the emulator's
/// own. It is what keeps [`MutationTokens`] finite: the oldest entry is dropped once the
/// map is full, so no volume of caller traffic can grow the store without limit, while a
/// retry arriving as retries do — right behind the call it retries — still finds its token.
pub const MAX_REMEMBERED_MUTATIONS: usize = 1_000;

/// A member of a request, as the identity of that request holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestedMember {
    /// A member the request did not state: a request that leaves it out asks for something
    /// else than one that states a value, so the two are told apart.
    Absent,
    /// A member's value, as the request stated it.
    Stated(String),
    /// A `resourceArns` member, as the SET it is: its entries each once, in a stable order.
    /// The member names "the resources" a change is made over, and a change covers each
    /// named resource once however the list was ordered or repeated, so the same resources
    /// named another way are the same request — the rule a `CreateSubscription` replay is
    /// weighed by too, stated once for both ([`super::resource_set`]).
    ///
    /// A list this form normalises is one the rules about the member have already admitted:
    /// an operation that refuses a list naming one resource more than once states that rule
    /// before it compares a token, so no list the rule refuses is ever compared as the set
    /// it is not ([`super::requested_resources`]).
    ResourceSet(Vec<String>),
}

/// Which parts of a call say WHICH request it is, so a retry of it can be told from a
/// different request carrying the same `clientToken`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationRequest {
    /// The operation the call was addressed to.
    pub operation: &'static str,
    /// `arn`: the subscription the call changes.
    pub arn: String,
    /// `ifMatch`: the version of that subscription the call was weighed against. Part of
    /// the request like every other member — a retry carries the tag it carried the first
    /// time, which is exactly the tag the first call's own write has since moved on from.
    pub if_match: String,
    /// The operation's own remaining input members, in the order the operation names them.
    pub members: Vec<(&'static str, RequestedMember)>,
}

impl MutationRequest {
    /// The request a call to `operation`, addressed at `arn` and weighed against
    /// `if_match`, makes — before any member of its own is added.
    ///
    /// WHICH subscription the call is addressed at is the store's own reading of the ARN
    /// ([`super::subscription_key`]), so a retry that writes the ARN with the other
    /// separator AWS admits is still a retry of the same request rather than a different
    /// one: the two spellings name one subscription everywhere else in this crate.
    pub fn new(operation: &'static str, arn: &str, if_match: &str) -> Self {
        Self {
            operation,
            arn: super::subscription_key(arn).into_owned(),
            if_match: if_match.to_string(),
            members: Vec::new(),
        }
    }

    /// This request, with the operation's own `member` as the request stated it.
    pub fn with_member(mut self, member: &'static str, value: Option<&str>) -> Self {
        let held = match value {
            Some(value) => RequestedMember::Stated(value.to_string()),
            None => RequestedMember::Absent,
        };
        self.members.push((member, held));
        self
    }

    /// This request, with a `resourceArns`-shaped `member` as the SET of resources it names
    /// ([`RequestedMember::ResourceSet`]).
    pub fn with_resource_set(mut self, member: &'static str, resources: &[String]) -> Self {
        self.members.push((
            member,
            RequestedMember::ResourceSet(resource_set::owned(resources)),
        ));
        self
    }
}

/// What a `clientToken` an answered call carried stands for.
#[derive(Debug, Clone)]
pub struct AnsweredMutation {
    /// The request the token was given to.
    pub request: MutationRequest,
    /// The subscription as that call answered it — the answer a retry earns.
    pub answered: SubscriptionRecord,
}

/// How a call carrying a `clientToken` this store already holds an answer under is served.
#[derive(Debug)]
pub enum MutationReplay<'store> {
    /// The token stands for THIS request, so the call is a retry of it and is answered with
    /// the answer the first call produced. Nothing is written.
    Original(&'store SubscriptionRecord),
    /// The token stands for a different request, so answering with the recorded answer would
    /// report a change this caller did not ask for: the modelled conflict. Nothing is
    /// written.
    OtherRequest(ConflictException),
}

/// The `clientToken`s of the changing calls this store has already answered, each held with
/// the request it was given to and the answer it earned.
///
/// Bounded by [`MAX_REMEMBERED_MUTATIONS`], oldest first, so the map is finite whatever a
/// caller sends.
#[derive(Debug, Default)]
pub struct MutationTokens {
    /// (operation, token) -> what that token stands for.
    answered: HashMap<TokenKey, AnsweredMutation>,
    /// The keys in the order they were recorded, oldest first: what eviction drops.
    order: VecDeque<TokenKey>,
}

impl MutationTokens {
    /// How a call to `requested.operation` carrying `client_token` is answered out of the
    /// tokens this store already holds, or `None` when the token is new to it — or absent,
    /// which is a call that asked for no idempotency at all.
    pub fn replay(
        &self,
        client_token: Option<&str>,
        requested: &MutationRequest,
    ) -> Option<MutationReplay<'_>> {
        let held = self.answered.get(&TokenKey::new(
            requested.operation,
            client_token?.to_string(),
        ))?;
        if held.request == *requested {
            Some(MutationReplay::Original(&held.answered))
        } else {
            Some(MutationReplay::OtherRequest(client_token_parameters_differ(
                &held.request.arn,
            )))
        }
    }

    /// Remember that `requested` was answered with `answered`, under `client_token`.
    ///
    /// A call carrying no token asked for no idempotency, so nothing is remembered for it.
    pub fn remember(
        &mut self,
        client_token: Option<String>,
        requested: MutationRequest,
        answered: SubscriptionRecord,
    ) {
        let Some(token) = client_token else {
            return;
        };
        let key = TokenKey::new(requested.operation, token);
        let replaced = self.answered.insert(
            key.clone(),
            AnsweredMutation {
                request: requested,
                answered,
            },
        );
        if replaced.is_some() {
            // The key keeps ONE place in the eviction order, the one its newest answer put
            // it in, so the queue never holds a key the map no longer has.
            self.order.retain(|held| *held != key);
        }
        self.order.push_back(key);
        while self.order.len() > MAX_REMEMBERED_MUTATIONS {
            if let Some(oldest) = self.order.pop_front() {
                self.answered.remove(&oldest);
            }
        }
    }

    /// How many tokens this store currently answers for. Never on the wire: it is the
    /// bound [`MAX_REMEMBERED_MUTATIONS`] holds.
    pub fn len(&self) -> usize {
        self.answered.len()
    }

    /// Whether this store answers for no token yet.
    pub fn is_empty(&self) -> bool {
        self.answered.is_empty()
    }
}

/// What an answered call's `clientToken` is held under: the operation whose input carried
/// it, and the token itself.
///
/// The `clientToken` member belongs to ONE operation's input, so a token given to one
/// operation answers only for calls to that operation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TokenKey {
    /// The operation the token was given to.
    operation: &'static str,
    /// The token, as the caller wrote it: "case-sensitive", so it is compared verbatim.
    token: String,
}

impl TokenKey {
    /// The key `token` is held under for `operation`.
    fn new(operation: &'static str, token: String) -> Self {
        Self { operation, token }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::DateTime;

    use super::super::{ApprovalMode, Status};

    /// The subscription the rows below are answered with.
    const ARN: &str = "arn:aws:pricingplanmanager::000000000000:subscription:sub_1";

    /// A resource ARN form an owning service mints.
    const DISTRIBUTION: &str = "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE";

    /// Another one.
    const WEB_ACL: &str =
        "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/11111111-2222-3333-4444-555555555555";

    /// A stored subscription at `revision`, which is what an answer's entity tag is.
    fn record(revision: u64) -> SubscriptionRecord {
        SubscriptionRecord {
            arn: ARN.to_string(),
            plan_family: "CloudFront".to_string(),
            plan_tier: "PRO".to_string(),
            usage_level: None,
            status: Status::Active,
            status_reason: None,
            resource_arns: vec![DISTRIBUTION.to_string(), WEB_ACL.to_string()],
            scheduled_change: None,
            created_at: DateTime::from_secs(1_800_000_000),
            updated_at: DateTime::from_secs(1_800_000_000),
            client_token: None,
            approval_mode: ApprovalMode::Manual,
            revision,
            sync_completes_at: None,
        }
    }

    /// The request an approval of [`ARN`] weighed against `if_match` makes.
    fn approval(if_match: &str) -> MutationRequest {
        MutationRequest::new("ApprovePaidSubscription", ARN, if_match)
    }

    /// What a later call carrying a token this store has an answer under earns.
    #[derive(Debug, PartialEq, Eq)]
    enum Expected {
        /// The recorded answer: the later call is the request the token was given to.
        Retry,
        /// The modelled conflict: the token was given to a different request of the same
        /// operation.
        Conflict,
        /// Nothing at all: the store holds no answer for that token under that operation,
        /// so the call is weighed as the request it is.
        NotHeld,
    }

    /// RULE: a token answers the request it was given to, and only that request — the rows
    /// differ along which part of the request differs (the subscription, the version, a
    /// member's value, a member's presence, the resource set) and along the orderings and
    /// repetitions of a resource list, which name one set; a token given to one operation
    /// is held for that operation alone.
    #[test]
    fn a_token_answers_only_the_request_it_was_given_to() {
        let update = MutationRequest::new("UpdateSubscription", ARN, "2")
            .with_member("planTier", Some("PREMIUM"))
            .with_member("usageLevel", Some("LEVEL_2"));
        let associate = MutationRequest::new("AssociateResourcesToSubscription", ARN, "2")
            .with_resource_set(
                "resourceArns",
                &[DISTRIBUTION.to_string(), WEB_ACL.to_string()],
            );

        // (case, the request the token was given to, the later request, what it earns)
        let rows: Vec<(&str, MutationRequest, MutationRequest, Expected)> = vec![
            (
                "the identical approval",
                approval("1"),
                approval("1"),
                Expected::Retry,
            ),
            (
                "another version of the same subscription",
                approval("1"),
                approval("2"),
                Expected::Conflict,
            ),
            (
                "another subscription",
                approval("1"),
                MutationRequest::new(
                    "ApprovePaidSubscription",
                    "arn:aws:pricingplanmanager::000000000000:subscription:sub_2",
                    "1",
                ),
                Expected::Conflict,
            ),
            (
                "another operation",
                approval("1"),
                MutationRequest::new("CancelSubscription", ARN, "1"),
                Expected::NotHeld,
            ),
            (
                "the identical update",
                update.clone(),
                update.clone(),
                Expected::Retry,
            ),
            (
                "another tier",
                update.clone(),
                MutationRequest::new("UpdateSubscription", ARN, "2")
                    .with_member("planTier", Some("BUSINESS"))
                    .with_member("usageLevel", Some("LEVEL_2")),
                Expected::Conflict,
            ),
            (
                "the usage level left out",
                update.clone(),
                MutationRequest::new("UpdateSubscription", ARN, "2")
                    .with_member("planTier", Some("PREMIUM"))
                    .with_member("usageLevel", None),
                Expected::Conflict,
            ),
            (
                "the same resources, reordered and repeated",
                associate.clone(),
                MutationRequest::new("AssociateResourcesToSubscription", ARN, "2")
                    .with_resource_set(
                        "resourceArns",
                        &[
                            WEB_ACL.to_string(),
                            DISTRIBUTION.to_string(),
                            WEB_ACL.to_string(),
                        ],
                    ),
                Expected::Retry,
            ),
            (
                "one resource fewer",
                associate.clone(),
                MutationRequest::new("AssociateResourcesToSubscription", ARN, "2")
                    .with_resource_set("resourceArns", &[DISTRIBUTION.to_string()]),
                Expected::Conflict,
            ),
        ];

        for (case, given_to, later, expected) in rows {
            let mut tokens = MutationTokens::default();
            tokens.remember(Some("t-1".to_string()), given_to.clone(), record(2));
            let replay = tokens.replay(Some("t-1"), &later);
            match (replay, &expected) {
                (Some(MutationReplay::Original(answered)), Expected::Retry) => assert_eq!(
                    answered.etag(),
                    "2",
                    "case {case:?}: a retry must be answered with the recorded answer"
                ),
                (Some(MutationReplay::OtherRequest(refusal)), Expected::Conflict) => assert_eq!(
                    refusal.resource_id, ARN,
                    "case {case:?}: the conflict must name the subscription the token \
                     stands for, got {refusal:?}"
                ),
                (None, Expected::NotHeld) => {}
                (actual, _) => panic!(
                    "case {case:?}: expected {expected:?}, got {actual:?} for \
                     {later:?} against {given_to:?}"
                ),
            }
        }
    }

    /// RULE: a token nothing was remembered under, and a call that carries none at all,
    /// have no recorded answer — so the call is weighed as the request it is.
    #[test]
    fn a_token_with_no_recorded_answer_is_not_a_retry() {
        let mut tokens = MutationTokens::default();
        assert!(
            tokens.is_empty(),
            "a fresh store answers for no token, got {}",
            tokens.len()
        );
        tokens.remember(Some("t-1".to_string()), approval("1"), record(2));
        tokens.remember(None, MutationRequest::new("CancelSubscription", ARN, "2"), record(3));

        // (case, the token the later call carries)
        let rows: &[(&str, Option<&str>)] = &[
            ("no token at all", None),
            ("a token this store never answered", Some("t-2")),
            ("the token with one more character", Some("t-11")),
            // "case-sensitive identifier": another case is another token.
            ("the token in another case", Some("T-1")),
        ];
        for (case, token) in rows {
            assert!(
                tokens.replay(*token, &approval("1")).is_none(),
                "case {case:?}: must not be read as a retry"
            );
        }
        assert_eq!(
            tokens.len(),
            1,
            "a call carrying no token is remembered under none"
        );
    }

    /// RULE: the store is bounded — it remembers at most [`MAX_REMEMBERED_MUTATIONS`]
    /// tokens, dropping the oldest, so the newest answers are the ones a retry finds and no
    /// volume of calls grows the map.
    #[test]
    fn the_remembered_tokens_are_bounded_oldest_first() {
        let mut tokens = MutationTokens::default();
        let total = MAX_REMEMBERED_MUTATIONS + 50;
        for index in 0..total {
            tokens.remember(
                Some(format!("t-{index}")),
                approval(&index.to_string()),
                record(2),
            );
        }
        assert_eq!(
            tokens.len(),
            MAX_REMEMBERED_MUTATIONS,
            "the map must be bounded by {MAX_REMEMBERED_MUTATIONS}"
        );

        // (case, the token, whether the store still answers for it)
        let rows: &[(&str, usize, bool)] = &[
            ("the oldest", 0, false),
            ("the last one evicted", 49, false),
            ("the oldest one kept", 50, true),
            ("the newest", total - 1, true),
        ];
        for (case, index, expected) in rows {
            let token = format!("t-{index}");
            let actual = tokens
                .replay(Some(&token), &approval(&index.to_string()))
                .is_some();
            assert_eq!(
                actual, *expected,
                "case {case:?}: token {token} answered == {actual}, expected {expected}"
            );
        }
    }

    /// RULE: a token keeps one place in the eviction order, so re-recording it neither
    /// duplicates it nor leaves a key behind the map no longer holds.
    #[test]
    fn re_recording_a_token_keeps_one_entry() {
        let mut tokens = MutationTokens::default();
        tokens.remember(Some("t-1".to_string()), approval("1"), record(2));
        tokens.remember(Some("t-1".to_string()), approval("2"), record(3));
        assert_eq!(tokens.len(), 1, "one token is one entry");
        assert!(
            matches!(
                tokens.replay(Some("t-1"), &approval("1")),
                Some(MutationReplay::OtherRequest(_))
            ),
            "the superseded request is no longer the one the token stands for, got {:?}",
            tokens.replay(Some("t-1"), &approval("1"))
        );
        match tokens.replay(Some("t-1"), &approval("2")) {
            Some(MutationReplay::Original(answered)) => assert_eq!(
                answered.etag(),
                "3",
                "the newest answer is the one a retry earns"
            ),
            actual => panic!("expected the newest answer, got {actual:?}"),
        }
    }
}
