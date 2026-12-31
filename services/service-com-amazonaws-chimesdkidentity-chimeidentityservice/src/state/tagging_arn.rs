// SPDX-License-Identifier: CC0-1.0

//! The ONE rule that decides whether a tagging call may address a `ResourceARN`.
//!
//! `TagResource`, `UntagResource` and `ListTagsForResource` serve the family's three generic
//! tagging routes, and the question they each have to answer first is the same one: may a
//! tagging call address this ARN, and if not, which error class and which sentence does the
//! refusal carry. What those handlers cannot share is the error ENUM — each operation's
//! generated enum is its own type — so the decision is stated here once and each handler
//! only wraps it in the variant of its own enum. A change to the rule is then made in one
//! place and the three answers cannot drift apart.
//!
//! Two stores answer it, LOCKED TOGETHER in the lock order [`super::chime_tags`] documents
//! — this service's own store first, the family's shared tag directory second
//! ([`lock_store_and_tag_directory`]) — and both held by the caller from the verdict through
//! the directory read or write that verdict admits. The verdict and that access are one
//! call's view of ONE resource: a delete landing between them would have a handler write
//! tags under an ARN whose resource is already gone, which no later delete withdraws, or
//! report the tags of a resource that no longer exists.
//!
//! * This service's store knows whether an ARN of its own still names a live resource, and
//!   whether the `AppInstance` behind it has been deleted
//!   ([`super::UnresolvedArn`]).
//! * The shared directory carries the class and the wording the member that OWNS a
//!   withdrawn resource serves for a tagging call naming it, because this service serves the
//!   tagging routes for every member's resource and cannot read a sibling's store.
//!
//! What a tag WRITE APPLIES is stated here once for the same reason ([`persisted_tag_pairs`]):
//! the tagging call and every create that carries `Tags` hand the pairs to the one shared
//! directory, whose write is a merge over the order it is given, so a route that re-ordered
//! the list first would resolve a key the request repeats to a different value than the others
//! do. The create-time half of that rule is stated here too — the pairs a create's `Tags`
//! member persists ([`create_time_tag_pairs`]) and the request fingerprint taken over them
//! ([`tagged_request_fingerprint`]) — because all three creates that carry the member resolve
//! them identically: a copy that folded the pairs into its fingerprint in another order would
//! refuse a retry the other two replay.
//!
//! The WRITE itself is made in one place as well ([`write_tags`]), so the one refusal it can
//! earn is reported where the outcome is read rather than at each route that asks for the
//! write. A CREATE's write is made through one more statement on top of it
//! ([`publish_created_resource`]), which holds the shared directory for that write and the
//! create's PUBLICATION alone and releases it before the rollback a refused create owes: that
//! rollback reaches other stores, and every shared directory of this family states that no
//! caller holds one of them while taking another store.
//!
//! The wording of the other refusal a tag WRITE earns — the pairs would take the resource
//! past the tag count the family's `TagList` bounds it by, so the shared directory stores
//! none of them ([`too_many_tags_message`]) — is stated here for the same reason: `TagResource`
//! and every create that carries `Tags` answer that one refusal, so they cannot word it
//! differently either.
//!
//! The same rule read the other way round is what this service PUBLISHES in that directory,
//! in the three directions that directory's owner-side protocol has — and all three read the
//! one refusal ([`unresolved_tagging_refusal`]), mapped onto the directory's vocabulary in one
//! place ([`published_withdrawal`]):
//!
//! * the service states, as it is MOUNTED, which resource KINDS it mints at all
//!   ([`publish_owned_resource_kinds`]) — a fact about the service rather than about what a
//!   caller has done with it, and the half without which an ARN of a kind nothing has been
//!   created at yet is still taken at its word;
//! * a CREATE publishes the resource as a live one of its KIND, with the way this service
//!   words the refusal for an ARN of that kind naming none of the resources it holds
//!   ([`absent_resource_refusal`]) — without which the member serving a tagging call, which
//!   cannot read this store, takes an ARN nothing here ever held at its word and reports a
//!   resource nobody created as a live, untagged one;
//! * a DELETE withdraws the one ARN it has just stopped holding, with the class, the `Code`
//!   and the wording a tagging call naming it earns here ([`withdrawal_for`]).
//!
//! All three read the class and the `Code` from the crate's single statement of that decision
//! ([`super::unresolved_arn::classify_unresolved_arn`], which every operation addressed by an
//! ARN of this service reads too, and whose own doc names these three directions as readers of
//! it) and supply only the sentence a tagging call words an absent resource with. So no
//! direction states a class, a code or a sentence of its
//! own: the refusal a sibling serves for one of this service's ARNs is the refusal
//! this service serves for it, and the refusal a tagging call earns for an unresolvable ARN
//! is the one a describe, an update or a delete earns for it — `Code` included, which is the
//! member a client branches on.

use ::std::sync::MutexGuard;

use ::service_common::chime_tags::{ChimeTagDirectory, Tagged, Withdrawal, WithdrawnClass};

use super::unresolved_arn::{classify_unresolved_arn, UnresolvedClass, UnresolvedDecision};
use super::{
    ComAmazonawsChimesdkidentityChimeidentityserviceState, UnresolvedArn,
    APP_INSTANCE_RESOURCE_TYPE, BOT_SEGMENT, USER_SEGMENT,
};
use crate::ops::types::Tag;

/// The `Code` the modelled `BadRequestException` (HTTP 400) carries — the `ErrorCode` value
/// this family states a malformed request by
/// (`smithy_query(query="shape",shape="ErrorCode")`).
pub const BAD_REQUEST_CODE: &str = "BadRequest";

/// The sentence a refusal of a tag WRITE carries when the pairs it asks for would take the
/// resource past the tag count the family's `TagList` bounds it by.
///
/// One function because the shared directory refuses such a write the same way wherever it
/// is made — it stores nothing — and every route of this service that writes tags has to
/// report that refusal: the tagging call itself and each create that carries `Tags`.
///
/// The family's one sentence for it
/// (`::service_common::chime_tags::resultant_tag_set_message`), read with the tag ceiling this
/// model's `TagList` declares: the generic tagging routes are served by whichever family member
/// a request reached, so a resource earns the same refusal whichever one answered it.
pub fn too_many_tags_message() -> String {
    ::service_common::chime_tags::resultant_tag_set_message(
        ::service_common::chime_tags::MAX_TAGS_PER_RESOURCE,
    )
}

/// The pairs a requested `Tags` list actually PERSISTS, in the form every route of this
/// service that writes tags hands the shared directory: one entry per tag key, carrying the
/// value the list names LAST for that key, in key order.
///
/// `TagList` is a plain list with no `@uniqueItems`
/// (`smithy_query(query="shape",shape="TagList")`), so one request may legally carry the same
/// key twice with different values, and the directory's write is a MERGE over the order it is
/// handed ([`ChimeTagDirectory::tag`]): the value a repeated key ends up with is the one that
/// arrives LAST. So the pairs a tag write applies are the pairs the request carries, in
/// request order — collapsed here, which is the same rule stated once: the value kept for a
/// key is the last one the caller sent, whichever route serves the write. One function
/// because this service writes tags from four places — the tagging call and each create that
/// carries `Tags` — and a route that re-ordered the list before the merge would store, for a
/// repeated key, a value the request never named last.
///
/// Collapsing the repeats rather than passing the list straight through is also what lets a
/// create's idempotency FINGERPRINT be taken over the result: it is in key order, so the same
/// pairs sent in another order are the same request, while a list that repeats a key keeps the
/// value it actually persists and so is not read as a request that persists another.
pub fn persisted_tag_pairs<I>(pairs: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut persisted: ::std::collections::BTreeMap<String, String> =
        ::std::collections::BTreeMap::new();
    for (key, value) in pairs {
        persisted.insert(key, value);
    }
    persisted.into_iter().collect()
}

/// The pairs a CREATE's `Tags` member persists, for the three creates of this service that
/// carry one (`smithy_query(query="digest")`: `CreateAppInstance`, `CreateAppInstanceUser`
/// and `CreateAppInstanceBot`).
///
/// `Tags` is `TagList, len 1..50`, so the member is either absent or non-empty, and the list
/// it carries is resolved by the one rule every tag write of this service applies
/// ([`persisted_tag_pairs`]): a repeated key keeps the value the request names LAST for it,
/// and the result is in key order. One function because a create that resolved its own list
/// could persist, for a repeated key, a value another route would not — and because the
/// result is also what the create's idempotency FINGERPRINT is taken over
/// ([`tagged_request_fingerprint`]), so a create that re-ordered it would read one request as
/// two.
pub fn create_time_tag_pairs(tags: Option<Vec<Tag>>) -> Vec<(String, String)> {
    persisted_tag_pairs(
        tags.unwrap_or_default()
            .into_iter()
            .map(|tag| (tag.key, tag.value)),
    )
}

/// The fingerprint of a create request that carries `Tags`: the members the create persists,
/// in the one fixed order the caller of this function states them in, followed by the pairs
/// it applies.
///
/// `pairs` is the list as [`create_time_tag_pairs`] resolved it — in KEY order — which is
/// what makes a tag set unordered to the fingerprint: the same pairs sent in another order
/// are the same request and REPLAY, while a list that persists other tags is a different
/// request. Each pair goes in as two fields, which [`super::request_fingerprint`] length-
/// prefixes, so no key and value can run together into the same bytes as another pair's.
///
/// One function because all three creates that carry `Tags` fold the same pairs into their
/// own field list: a copy that folded them differently — or not in key order — would answer
/// the modelled conflict for a retry the other two replay.
pub fn tagged_request_fingerprint(fields: &[Option<&str>], pairs: &[(String, String)]) -> String {
    let mut fields: Vec<Option<&str>> = fields.to_vec();
    for (key, value) in pairs {
        fields.push(Some(key.as_str()));
        fields.push(Some(value.as_str()));
    }
    super::request_fingerprint(&fields)
}

/// The modelled `BadRequestException` (HTTP 400) a tag WRITE earns, as the two
/// members it carries.
///
/// The `Code` and the `Message` rather than an error value: each operation's generated error
/// enum is its own type, so the handler that made the write wraps these in the
/// bad-request variant of its OWN enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooManyTagsRefusal {
    /// The refusal's `Code` member, which is what a client branches on.
    pub code: String,
    /// The refusal's `Message` member.
    pub message: String,
}

/// Apply `pairs` to `resource_arn` in the family's shared tag directory, or the ONE refusal
/// that write can earn.
///
/// The directory's write is a merge that stores NOTHING when the merged set would take the
/// resource past the tag count the family's `TagList` bounds it by, and that is the
/// bad-request refusal every route of this service that writes tags declares — so the
/// outcome is read and reported here rather than at each of those routes: the tagging call
/// itself and each create that carries `Tags`. A refused write leaves the directory exactly
/// as it was, so a create that earns this refusal has only its own just-stored resource to
/// take back out, which is the caller's one line.
///
/// No pairs is no write: a create whose `Tags` member is absent carries none, and the
/// directory holds a bounded number of RESOURCES, so an entry with no tags would take a place
/// a tagged resource needs and evict the oldest one that has some.
pub fn write_tags(
    directory: &mut ChimeTagDirectory,
    resource_arn: &str,
    pairs: Vec<(String, String)>,
) -> Result<(), TooManyTagsRefusal> {
    if pairs.is_empty() {
        return Ok(());
    }
    match directory.tag(resource_arn, pairs) {
        Tagged::Stored => Ok(()),
        Tagged::TooManyTags(_) => Err(TooManyTagsRefusal {
            code: BAD_REQUEST_CODE.to_string(),
            message: too_many_tags_message(),
        }),
    }
}

/// What a CREATE of this service publishes in the family's shared tag directory about the
/// resources of the KIND it just minted one of: how this service words the refusal for an ARN
/// of that kind which names none of the resources it holds.
///
/// A publication speaks for every absent ARN of one kind at once, and the sentence this
/// service words an absent resource with NAMES that resource, so the refusal is worded for the
/// ARN the serving member is asking about — which is what
/// [`::service_common::chime_tags::AbsentResourceRefusal`] is.
///
/// The class, the `Code` and the sentence are the ones the own-store half of
/// [`tagging_arn_refusal`] answers that very ARN with when nothing here ever held it, read
/// through this module's one statement of that refusal ([`unresolved_tagging_refusal`], which
/// reads the class and the `Code` from the crate's one statement of the rule) exactly as
/// [`withdrawal_for`] reads it for a delete — so what a sibling serves off the published record
/// and what this service serves out of its own store are one value, down to the `Code` a client
/// branches on.
///
/// The ARNs whose `AppInstance` this service DELETED earn the permanent refusal instead, and
/// those are the ARNs each delete WITHDRAWS one by one ([`withdrawal_for`]): a publication is
/// read without this store, so it answers the one case it can — an ARN of this service's own
/// kinds that nothing here ever held.
pub fn absent_resource_refusal(resource_arn: &str) -> Withdrawal {
    published_withdrawal(unresolved_tagging_refusal(
        UnresolvedArn::NeverExisted,
        resource_arn,
    ))
}

/// One refusal of this service, as the family's shared directory records it: the CLASS it
/// belongs to, with the `Code` and the sentence carried through unchanged.
///
/// One function because every direction of the owner-side protocol publishes the same refusals
/// — the mount's and the create's publication of a kind ([`absent_resource_refusal`]) and the
/// delete's withdrawal of one ARN ([`withdrawal_for`]) — so none can map a class its own way.
fn published_withdrawal(refusal: TaggingArnRefusal) -> Withdrawal {
    match refusal {
        TaggingArnRefusal::BadRequest { code, message } => {
            Withdrawal::new(WithdrawnClass::InvalidRequest, code, message)
        }
        TaggingArnRefusal::Forbidden { code, message } => {
            Withdrawal::new(WithdrawnClass::Forbidden, code, message)
        }
        // This service's own refusals never take this arm: an ARN its store holds nothing under
        // is the `BadRequest` above. It exists because the refusal a SIBLING published may be
        // read back through this one mapping, and a class it then dropped would publish a
        // verdict the owner never serves.
        TaggingArnRefusal::NotFound { code, message } => {
            Withdrawal::new(WithdrawnClass::NotFound, code, message)
        }
    }
}

/// A create's two writes in the family's shared tag directory — the resource is PUBLISHED as a
/// live one of its kind and the create's `Tags` are stored — and the ROLLBACK a refused create
/// owes, made in the order the family's shared directories document: the directory's guard is
/// taken for those writes ALONE and RELEASED before `roll_back` runs.
///
/// The publication is the create half of the owner-side protocol of that directory: the
/// family's three generic tagging routes are served by whichever member a request reached, and
/// that member cannot read this store, so without the record it takes every ARN of one of this
/// service's kinds at its word and reports a resource nothing ever created as a live, untagged
/// one — while this service refuses the very same ARN. It is made beside the tag write, under
/// the one guard, because the two state one fact about one resource: it exists and carries
/// these tags. A publication also READMITS the ARN, which is what a create minting an ARN from
/// identifiers the caller chose owes an earlier delete's withdrawal of it: the resource that
/// ARN names exists again. Its counterpart on a delete is the withdrawal
/// ([`withdrawal_for`]), which releases the ARN from the published set as it records it.
///
/// Every shared directory of this family states that a writer takes this service's own store
/// first and the directory second, and that no caller holds one of them while taking another
/// store — which is what makes the order between any two of them un-invertible. A refused
/// create has to reach other stores to undo itself: its own record out of this service's
/// store, and, for a create that also PUBLISHED its resource in another shared directory,
/// that directory too. So the rollback must run with this directory released, and the writes
/// are made here, under a guard that cannot outlive the call, rather than under one a handler
/// holds across its rollback — a handler that held it would establish an order between two
/// shared directories that nothing at its call site states, and a later writer taking those
/// two the other way round would deadlock.
///
/// One function because all three creates of this service make the same two writes and owe
/// the same discipline (`smithy_query(query="digest")`: `CreateAppInstance`,
/// `CreateAppInstanceUser` and `CreateAppInstanceBot`), and a copy that nested its rollback
/// under the guard would be invisible at the call site that has to be audited for it.
///
/// A REFUSED tag write publishes nothing and releases nothing: the create does not stand.
pub fn publish_created_resource<R: FnOnce()>(
    directory: &::engine::ServiceState<ChimeTagDirectory>,
    resource_arn: &str,
    pairs: Vec<(String, String)>,
    roll_back: R,
) -> Result<(), TooManyTagsRefusal> {
    // The guard lives in this block and nowhere else: whatever the caller's `roll_back` has
    // to lock, it cannot be nested under this directory.
    let refusal = {
        let mut directory = directory.lock();
        match write_tags(&mut directory, resource_arn, pairs) {
            Ok(()) => {
                directory.publish_live_resource(resource_arn, absent_resource_refusal);
                return Ok(());
            }
            Err(refusal) => refusal,
        }
    };
    roll_back();
    Err(refusal)
}

/// The resource KINDS this service MINTS, as the family's shared directory keys a publication
/// by: the resource TYPE each of this service's ARNs carries, with the child SEGMENT an
/// identity hangs off its app instance under, and no part of any id.
///
/// Read off the crate's own statements of that space
/// ([`super::names_identity_resource`] reads the same three tokens), so a kind published here
/// and an ARN this service mints cannot spell the space differently: the app instance itself
/// (`app-instance/<id>`) and its two identity children (`…/user/<id>`, `…/bot/<id>`). Nothing
/// deeper is a kind of this service's — an `AppInstanceUserEndpoint` carries no ARN of its own
/// and an administrator IS one of the two identities — and a child under any other segment
/// belongs to a sibling member, which publishes its own kinds.
pub fn owned_resource_kinds() -> [String; 3] {
    [
        APP_INSTANCE_RESOURCE_TYPE.to_string(),
        format!("{APP_INSTANCE_RESOURCE_TYPE}/{USER_SEGMENT}"),
        format!("{APP_INSTANCE_RESOURCE_TYPE}/{BOT_SEGMENT}"),
    ]
}

/// State in `directory` that this service MINTS each of those kinds, with the refusal it
/// serves for an ARN of one of them it holds no resource under ([`absent_resource_refusal`]) —
/// the half of the owner-side protocol the service states as it is MOUNTED.
///
/// Which kinds this service mints is a fact about the SERVICE and not about what a caller has
/// done with it, so it cannot be left to the first create: a publication made only by a create
/// speaks for an absent ARN of its kind only once some other resource of that kind exists, so
/// until then a family member serving the shared tagging routes — which cannot read this store
/// — takes every ARN of the kind at its word and reports a resource nothing was ever created
/// at as a live, untagged one, while this service's own endpoint refuses the very same ARN.
/// Stating the kinds here is what makes "this service holds nothing under that ARN" an answer
/// the serving member can give from the first call onwards, per kind: an emulator holding an
/// `AppInstance` and no identities answers for an absent user and an absent bot too.
///
/// Stating a kind neither empties it nor publishes any ARN as live, so this is idempotent and
/// orders freely against the creates and deletes that publish and withdraw the ARNs themselves
/// ([`publish_created_resource`], [`withdrawal_for`]).
pub fn publish_owned_resource_kinds(directory: &::engine::ServiceState<ChimeTagDirectory>) {
    let mut directory = directory.lock();
    for kind in owned_resource_kinds() {
        directory.publish_resource_kind(&kind, absent_resource_refusal);
    }
}

/// Which of the two client-error shapes every tagging operation of this model declares the
/// refusal belongs to, with the `Code` and `Message` it carries.
///
/// The CLASS rather than an error value: the handler that serves the call wraps this in the
/// matching variant of its own generated error enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaggingArnRefusal {
    /// The modelled `BadRequestException` (HTTP 400).
    BadRequest {
        /// The refusal's `Code` member, which is what a client branches on.
        code: String,
        /// The refusal's `Message` member.
        message: String,
    },
    /// The modelled `ForbiddenException` (HTTP 403).
    Forbidden {
        /// The refusal's `Code` member.
        code: String,
        /// The refusal's `Message` member.
        message: String,
    },
    /// The `NotFoundException` (HTTP 404) this SERVICE models for a resource that is not
    /// there, which the three tagging operations do not list and which they therefore widen in
    /// (`smithy_query(query="shape",shape="NotFoundException")` — `Code` and `Message`,
    /// `@httpError 404`).
    ///
    /// Never this service's verdict about one of its OWN resources: an ARN its store holds
    /// nothing under is the `BadRequest` above, which is what this service's own operations
    /// answer ([`super::unresolved_arn::classify_unresolved_arn`]). It is the refusal published
    /// by the family member that OWNS the kind an ARN names, for a kind whose owner answers an
    /// absent resource in the not-found status: this service serves the family's shared tagging
    /// routes for every member's resource and cannot read a sibling's store, so what it answers
    /// there is the owner's refusal — its status included, since a client branches on that too.
    NotFound {
        /// The refusal's `Code` member, as the OWNER serves it.
        code: String,
        /// The refusal's `Message` member, as the OWNER words it.
        message: String,
    },
}

/// The sentence a refusal of an ARN this service holds no resource for carries.
///
/// One function because it is answered by every reader of this rule: the caller of a tagging
/// call this service serves ([`tagging_arn_refusal`]), and the family's shared directory in
/// each direction this service publishes the refusal in — the kinds it states as it is MOUNTED
/// and from each CREATE ([`absent_resource_refusal`]) and the ARN a DELETE withdraws
/// ([`withdrawal_for`]). It names no resource KIND because this service serves the
/// family's tagging routes for every member's resource, so the kind behind an ARN a tagging
/// call names is not this service's to state.
fn absent_resource_message(resource_arn: &str) -> String {
    format!("resource {resource_arn} does not exist")
}

impl From<UnresolvedDecision> for TaggingArnRefusal {
    /// The one unresolved-ARN decision, reported in the enum the three tagging routes answer
    /// with: those routes declare no 404 shape, so an absence is the modelled
    /// `BadRequestException`. Only the class picks the variant; the `Code` and the sentence
    /// are the decision's, carried through unchanged.
    fn from(decision: UnresolvedDecision) -> Self {
        let UnresolvedDecision {
            class,
            code,
            message,
        } = decision;
        let code = code.to_string();
        match class {
            UnresolvedClass::Absence => Self::BadRequest { code, message },
            UnresolvedClass::Forbidden => Self::Forbidden { code, message },
        }
    }
}

/// The refusal THIS service serves for a tagging call naming an ARN its own store holds no
/// resource under, for each reason it can hold none.
///
/// Reads the class and the `Code` from the ONE statement of that rule
/// ([`super::unresolved_arn::classify_unresolved_arn`]), which every operation addressed by
/// an ARN of this service reads too, and supplies only the sentence a tagging call words an
/// absent resource with; it states no class and no code of its own. Read in both directions:
/// forwards by the own-store half of [`tagging_arn_refusal`], and backwards by every direction
/// of the owner-side publication — [`withdrawal_for`] for the one ARN a delete has just
/// released, and [`absent_resource_refusal`] for the absent ARNs of the kinds this service
/// states as it is MOUNTED and from each CREATE — so the refusal served off the published
/// record and the refusal served out of this store are one value, down to the `Code` a client
/// branches on.
fn unresolved_tagging_refusal(
    unresolved: UnresolvedArn,
    resource_arn: &str,
) -> TaggingArnRefusal {
    classify_unresolved_arn(unresolved, || absent_resource_message(resource_arn)).into()
}

/// What a delete of `resource_arn` records in the family's shared directory: the class, the
/// `Code` and the wording THIS service answers a tagging call naming that ARN with, now that
/// it holds no resource under it.
///
/// A delete withdraws an ARN rather than only dropping its tags because the member that
/// serves the next tagging call naming it may be a sibling, which cannot read this store:
/// without the record it would take the ARN at its word and report a deleted resource as a
/// live, untagged one. The refusal published is the one [`unresolved_tagging_refusal`]
/// states, the same value the own-store half of [`tagging_arn_refusal`] answers with, so
/// what a sibling serves and what this service serves for one of its own deleted ARNs cannot
/// drift apart — the record carries the `Code` instead of leaving the serving member to
/// re-derive one from the class, which is what let the two disagree.
///
/// Call it with the store AFTER the removal, so the ARN already reads as one this service
/// does not hold.
pub fn withdrawal_for(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    resource_arn: &str,
) -> Withdrawal {
    published_withdrawal(unresolved_tagging_refusal(
        store.unresolved_arn(resource_arn),
        resource_arn,
    ))
}

/// This service's own store and the family's shared tag directory, LOCKED TOGETHER in the
/// order [`super::chime_tags`] documents — this service's store first, the shared directory
/// second.
///
/// A tagging call spans the two stores to serve ONE fact about one resource: that it exists
/// and carries these tags, or that it is gone and its ARN addresses nothing. So the verdict
/// ([`tagging_arn_refusal`]) and the directory read or write it admits are made under BOTH
/// guards, held across the pair: a delete of this service's own resource publishes its two
/// halves — the record removed from this store, the ARN withdrawn in the shared directory —
/// under the same two guards, so a handler that released the store between its verdict and
/// its write would let that delete land in between and store tags under an ARN no resource
/// is held under, which no later delete withdraws and no tagging route can read or remove.
///
/// Stating the order in ONE place is what keeps every call that spans the two taking the
/// guards the same way round, so the order cannot invert and no pair of them can deadlock.
pub fn lock_store_and_tag_directory<'stores>(
    state: &'stores ::engine::ServiceState<ComAmazonawsChimesdkidentityChimeidentityserviceState>,
    directory: &'stores ::engine::ServiceState<ChimeTagDirectory>,
) -> (
    MutexGuard<'stores, ComAmazonawsChimesdkidentityChimeidentityserviceState>,
    MutexGuard<'stores, ChimeTagDirectory>,
) {
    let store = state.lock();
    let tags = directory.lock();
    (store, tags)
}

/// Why a tagging call may not address `resource_arn`, or `None` when it may.
///
/// `store` is this service's own state and `directory` the family's shared ARN-keyed tag
/// directory, BOTH already locked by the caller ([`lock_store_and_tag_directory`]) and held
/// across the directory read or write this verdict admits, so no delete can land between the
/// two.
///
/// Reads only: whichever way it answers, neither store is changed.
#[must_use]
pub fn tagging_arn_refusal(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    directory: &ChimeTagDirectory,
    resource_arn: &str,
) -> Option<TaggingArnRefusal> {
    // `None` when the ARN names a resource a tagging call may address; otherwise WHY
    // it does not, which is what decides the refusal.
    let unresolved = (!store.taggable(resource_arn)).then(|| store.unresolved_arn(resource_arn));
    if let Some(unresolved) = unresolved {
        return Some(unresolved_tagging_refusal(unresolved, resource_arn));
    }

    // An ARN whose OWNING member has deleted the resource it named is refused with that
    // member's own refusal: this service serves the family's shared tagging routes for every
    // member's resource and cannot read a sibling's store, so the fact that the resource is
    // gone is read from the shared directory its owner recorded it in. Only the CLASS is
    // mapped, onto the shape THIS model declares for it; the `Code` and the sentence are the
    // owner's, carried through unchanged, because a code re-derived from the class here
    // would differ from the one the owner itself serves for that ARN.
    directory.withdrawn_refusal(resource_arn).map(
        |Withdrawal {
             class,
             code,
             message,
         }| match class {
            WithdrawnClass::InvalidRequest => TaggingArnRefusal::BadRequest { code, message },
            WithdrawnClass::Forbidden => TaggingArnRefusal::Forbidden { code, message },
            WithdrawnClass::NotFound => TaggingArnRefusal::NotFound { code, message },
        },
    )
}

#[cfg(test)]
mod tests {
    //! The create-time writes of this service in the family's shared tag directory, and the
    //! lock discipline their ROLLBACK owes.
    //!
    //! The RULE pinned here: a create holds the family's shared tag directory for its own two
    //! writes ALONE — the create's `Tags` and the PUBLICATION of the resource as a live one of
    //! its kind. The tag write is a merge the directory refuses — storing nothing — when it
    //! would take the resource past the tag count the family's `TagList` bounds it by, and the
    //! create that earns that refusal has to undo itself across OTHER stores, so the
    //! directory's guard is released before that rollback runs. Every shared directory of
    //! this family states that no caller holds one of them while taking another store, which
    //! is what makes the order between any two of them un-invertible; a create whose rollback
    //! ran under the tag guard would establish an order between two of them that nothing at
    //! its call site states. A create that STANDS publishes its ARN — which readmits it,
    //! whatever an earlier delete of the same ARN recorded — and a REFUSED one publishes
    //! nothing, because the resource does not exist.
    //!
    //! The rows span what the rule generalises over: how many pairs the write carries (none,
    //! one, the per-resource maximum, one key past it, far past it) and whether the pairs
    //! merge onto tags the ARN already carries.

    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    /// An ARN of this service's own app-instance space, which the rule does not read: the
    /// write and its rollback discipline are the same for every ARN a create mints.
    const ARN: &str = "arn:aws:chime:us-east-1:000000000000:app-instance/11111111-1111-1111-1111-111111111111";

    /// How long a row waits for another party to take the shared tag directory.
    ///
    /// Generous, and a bound on WAITING rather than a measurement: a directory nothing holds
    /// is taken at once, so only a guard still held reaches this deadline, and nothing here
    /// asserts on how long anything took.
    const TAKEN_DEADLINE: Duration = Duration::from_secs(30);

    /// Whether another party can take the shared tag directory while this call runs.
    ///
    /// A thread of its own and a channel, because a guard still held blocks the asking thread
    /// for good: that the directory cannot be taken is the answer the row reads, not a reason
    /// to leave the test hanging.
    fn another_party_can_take(directory: &::engine::ServiceState<ChimeTagDirectory>) -> bool {
        let handle = directory.clone();
        let (took, reports) = mpsc::channel();
        thread::spawn(move || {
            drop(handle.lock());
            let _ = took.send(());
        });
        reports.recv_timeout(TAKEN_DEADLINE).is_ok()
    }

    /// `count` pairs under `prefix`, so a row's own keys cannot collide with the keys another
    /// part of the same row wrote.
    fn pairs(prefix: &str, count: usize) -> Vec<(String, String)> {
        (0..count)
            .map(|index| (format!("{prefix}{index:03}"), "v".to_string()))
            .collect()
    }

    /// One row: the tags the ARN already carries, the pairs the create's `Tags` asks for, and
    /// the count a refused merge would have reached.
    struct WriteCase {
        case: &'static str,
        held: usize,
        requested: usize,
        /// `Some(count)` when the merge is past the per-resource maximum, which is the one
        /// refusal this write can earn; `None` when the directory takes it.
        refused: Option<usize>,
    }

    /// RULE: a create's writes hold the shared tag directory for themselves alone — the
    /// guard is released before the rollback a refused write owes runs — and a refused write
    /// stores nothing, publishes nothing, releases no withdrawal and reports the family's one
    /// over-ceiling refusal.
    #[test]
    fn a_create_time_tag_write_releases_the_shared_directory_before_its_rollback() {
        // The per-resource maximum the family's `TagList` bounds a resource by
        // (`::service_common::chime_tags::MAX_TAGS_PER_RESOURCE`).
        let max = ::service_common::chime_tags::MAX_TAGS_PER_RESOURCE;

        let rows = [
            WriteCase {
                case: "a create carrying no Tags at all",
                held: 0,
                requested: 0,
                refused: None,
            },
            WriteCase {
                case: "one pair, on an ARN carrying none",
                held: 0,
                requested: 1,
                refused: None,
            },
            WriteCase {
                case: "the whole TagList, which is the per-resource maximum",
                held: 0,
                requested: max,
                refused: None,
            },
            WriteCase {
                case: "one key past the maximum",
                held: 0,
                requested: max + 1,
                refused: Some(max + 1),
            },
            WriteCase {
                case: "twice the maximum",
                held: 0,
                requested: max * 2,
                refused: Some(max * 2),
            },
            WriteCase {
                case: "a merge one key past the maximum over tags the ARN already carries",
                held: max,
                requested: 1,
                refused: Some(max + 1),
            },
            WriteCase {
                case: "one pair on an ARN an earlier delete withdrew",
                held: 0,
                requested: 1,
                refused: None,
            },
            WriteCase {
                case: "a merge that stays at the maximum",
                held: max - 1,
                requested: 1,
                refused: None,
            },
        ];

        for row in rows {
            let WriteCase {
                case,
                held,
                requested,
                refused,
            } = row;
            let engine = ::engine::InMemoryEngine::new();
            let directory = engine.state::<ChimeTagDirectory>();

            // A withdrawal standing against the ARN, so whether the write RELEASES it is
            // observable: it is recorded first because recording one drops the tags held for
            // the ARN.
            directory.lock().withdraw(
                ARN,
                Withdrawal::new(WithdrawnClass::InvalidRequest, "NotFound", "gone"),
            );
            let already_held = pairs("held", held);
            if !already_held.is_empty() {
                assert_eq!(
                    directory.lock().tag(ARN, already_held.clone()),
                    Tagged::Stored,
                    "case {case:?}: expected the {held} tags the row starts from to be stored"
                );
            }

            let mut rollbacks = 0_usize;
            let mut free_during_rollback = None;
            let outcome = publish_created_resource(&directory, ARN, pairs("new", requested), || {
                rollbacks += 1;
                // The rollback of a real create takes a SECOND shared directory, so what
                // the rule requires here is that this directory is no longer held.
                free_during_rollback = Some(another_party_can_take(&directory));
            });

            let left = directory.lock().tags_of(ARN);
            let withdrawn = directory.lock().withdrawn_refusal(ARN).is_some();
            match refused {
                Some(count) => {
                    let expected = TooManyTagsRefusal {
                        code: BAD_REQUEST_CODE.to_string(),
                        message: too_many_tags_message(),
                    };
                    assert_eq!(
                        outcome.as_ref().err(),
                        Some(&expected),
                        "case {case:?}: expected the family's one over-ceiling refusal for a \
                         resultant set of {count} tags, got {outcome:?}"
                    );
                    assert_eq!(
                        rollbacks, 1,
                        "case {case:?}: expected a refused write to run the caller's rollback \
                         exactly once, got {rollbacks}"
                    );
                    assert_eq!(
                        free_during_rollback,
                        Some(true),
                        "case {case:?}: expected the shared tag directory to be free while the \
                         rollback ran, so the rollback's own second shared directory cannot \
                         nest under it"
                    );
                    assert_eq!(
                        left, already_held,
                        "case {case:?}: expected a refused write to leave the tags as they \
                         were, got {left:?}"
                    );
                    assert!(
                        withdrawn,
                        "case {case:?}: expected a refused write to leave the withdrawal \
                         standing and to publish nothing, because the create does not stand"
                    );
                }
                None => {
                    assert!(
                        outcome.is_ok(),
                        "case {case:?}: expected the directory to take the write, got {outcome:?}"
                    );
                    assert_eq!(
                        rollbacks, 0,
                        "case {case:?}: expected no rollback for a write the directory took, \
                         got {rollbacks}"
                    );
                    let mut expected = already_held.clone();
                    expected.extend(pairs("new", requested));
                    expected.sort();
                    assert_eq!(
                        left, expected,
                        "case {case:?}: expected the merged pairs, got {left:?}"
                    );
                    assert!(
                        !withdrawn,
                        "case {case:?}: expected a write that stands to publish the ARN as a \
                         live resource of its kind, which readmits it whatever an earlier \
                         delete of the same ARN recorded"
                    );
                    // And the publication speaks for the whole KIND: another ARN of it, which
                    // nothing here holds, earns this service's own refusal from the directory
                    // a sibling serving a tagging call reads.
                    let absent = format!("{ARN}-absent");
                    assert_eq!(
                        directory.lock().withdrawn_refusal(&absent),
                        Some(absent_resource_refusal(&absent)),
                        "case {case:?}: expected an unminted ARN of the published kind to earn \
                         this service's own refusal, got {:?}",
                        directory.lock().withdrawn_refusal(&absent)
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod published_refusal_tests {
    //! The ONE verdict every reader of the crate's unresolved-ARN rule answers an ARN of this
    //! service with on the tagging side.
    //!
    //! The RULE pinned here: for an ARN this service holds no live resource under, the refusal
    //! it PUBLISHES in the family's shared directory — in each of the three directions that
    //! directory's owner-side protocol has: the kinds it states as it is MOUNTED, the resource
    //! each CREATE publishes as a live one of its kind, and the ARN each DELETE withdraws — is
    //! the very refusal its own three tagging routes serve out of its store: the class the
    //! shared directory keys on, the `Code` a client branches on and the sentence, all read
    //! from the crate's single statement of that decision
    //! ([`super::super::unresolved_arn::classify_unresolved_arn`]). The two directions that
    //! speak for a whole KIND are read without this store, so they answer the one case they
    //! can — an ARN nothing here ever held — and the ARNs whose `AppInstance` this service
    //! deleted carry the permanent refusal through the withdrawal each delete records.
    //!
    //! The rows span what the rule generalises over: which of this service's three kinds the
    //! ARN names (the `AppInstance` and the `AppInstanceUser` and `AppInstanceBot` under it),
    //! how it fails to name a live resource (an id nothing ever minted, a kind segment carrying
    //! no id) and WHY it resolves to nothing (nothing here ever held it, or the `AppInstance`
    //! it hangs off has been deleted).

    use std::collections::BTreeMap;
    use std::time::SystemTime;

    use super::*;
    use crate::state::{
        AppInstanceRecord, FORBIDDEN_CODE, FORBIDDEN_REQUEST_MESSAGE, NOT_FOUND_CODE,
    };

    /// The `AppInstance` this store holds, whose absent children a row names.
    const LIVE_INSTANCE: &str =
        "arn:aws:chime:us-east-1:000000000000:app-instance/11111111-1111-1111-1111-111111111111";

    /// The `AppInstance` this store has DELETED, whose own ARN and whose children earn the
    /// permanent refusal out of this store.
    const DELETED_INSTANCE: &str =
        "arn:aws:chime:us-east-1:000000000000:app-instance/22222222-2222-2222-2222-222222222222";

    /// A bare `AppInstance` record: this rule reads nothing off an instance but whether it is
    /// gone.
    fn app_instance_record(arn: &str) -> AppInstanceRecord {
        AppInstanceRecord {
            arn: arn.to_string(),
            name: "pinned".to_string(),
            metadata: None,
            created_timestamp: SystemTime::UNIX_EPOCH,
            last_updated_timestamp: None,
            users: BTreeMap::new(),
            bots: BTreeMap::new(),
            retention_settings: None,
            retention_deletion_initiated_at: None,
        }
    }

    /// A store holding one live `AppInstance` and remembering one it deleted, so a row can name
    /// an ARN of either reason.
    fn store() -> ComAmazonawsChimesdkidentityChimeidentityserviceState {
        let mut store = ComAmazonawsChimesdkidentityChimeidentityserviceState::default();
        store.app_instances.insert(
            DELETED_INSTANCE.to_string(),
            app_instance_record(DELETED_INSTANCE),
        );
        assert!(
            store.remove_app_instance(DELETED_INSTANCE).is_some(),
            "the store has to have deleted the instance whose ARNs the deleted rows name"
        );
        store
            .app_instances
            .insert(LIVE_INSTANCE.to_string(), app_instance_record(LIVE_INSTANCE));
        store
    }

    /// One row: an ARN this store holds no live resource under, why it holds none, and an ARN
    /// of the SAME resource kind that a create of this service mints — which is what lets the
    /// row read the create's publication of that kind on its own.
    struct Row {
        case: &'static str,
        arn: String,
        live_of_kind: String,
        unresolved: UnresolvedArn,
    }

    /// The refusal this service owes a tagging call naming `arn`, stated from the crate's own
    /// constants and the one sentence a tagging call words an absent resource with rather than
    /// read back off the code under test.
    fn owed_refusal(arn: &str, unresolved: UnresolvedArn) -> TaggingArnRefusal {
        match unresolved {
            UnresolvedArn::NeverExisted => TaggingArnRefusal::BadRequest {
                code: NOT_FOUND_CODE.to_string(),
                message: format!("resource {arn} does not exist"),
            },
            UnresolvedArn::DeletedAppInstance => TaggingArnRefusal::Forbidden {
                code: FORBIDDEN_CODE.to_string(),
                message: FORBIDDEN_REQUEST_MESSAGE.to_string(),
            },
        }
    }

    /// The same refusal as the family's shared directory records it, which is what a SIBLING
    /// serving a tagging call for that ARN reads.
    fn owed_record(arn: &str, unresolved: UnresolvedArn) -> Withdrawal {
        match owed_refusal(arn, unresolved) {
            TaggingArnRefusal::BadRequest { code, message } => {
                Withdrawal::new(WithdrawnClass::InvalidRequest, code, message)
            }
            TaggingArnRefusal::Forbidden { code, message } => {
                Withdrawal::new(WithdrawnClass::Forbidden, code, message)
            }
            TaggingArnRefusal::NotFound { code, message } => {
                Withdrawal::new(WithdrawnClass::NotFound, code, message)
            }
        }
    }

    /// A directory of the family's shared kind, with nothing published in it yet.
    fn directory() -> ::engine::ServiceState<ChimeTagDirectory> {
        ::engine::InMemoryEngine::new().state::<ChimeTagDirectory>()
    }

    /// RULE: the refusal this service publishes for an unresolvable ARN of its own — from the
    /// MOUNT, from a CREATE and from a DELETE — is the refusal its three tagging routes serve
    /// for that ARN out of its store, down to the `Code` a client branches on.
    #[test]
    fn every_direction_publishes_the_refusal_this_services_routes_serve() {
        let store = store();
        let rows = [
            Row {
                case: "an app instance id nothing ever minted",
                arn: "arn:aws:chime:us-east-1:000000000000:app-instance/\
                      33333333-3333-3333-3333-333333333333"
                    .to_string(),
                live_of_kind: LIVE_INSTANCE.to_string(),
                unresolved: UnresolvedArn::NeverExisted,
            },
            Row {
                case: "the app-instance type with no id segment at all",
                arn: "arn:aws:chime:us-east-1:000000000000:app-instance".to_string(),
                live_of_kind: LIVE_INSTANCE.to_string(),
                unresolved: UnresolvedArn::NeverExisted,
            },
            Row {
                case: "an AppInstanceUser of the live instance that nothing minted",
                arn: format!("{LIVE_INSTANCE}/user/alice"),
                live_of_kind: format!("{LIVE_INSTANCE}/user/held"),
                unresolved: UnresolvedArn::NeverExisted,
            },
            Row {
                case: "the user segment of the live instance with no id",
                arn: format!("{LIVE_INSTANCE}/user"),
                live_of_kind: format!("{LIVE_INSTANCE}/user/held"),
                unresolved: UnresolvedArn::NeverExisted,
            },
            Row {
                case: "an AppInstanceBot of the live instance that nothing minted",
                arn: format!("{LIVE_INSTANCE}/bot/44444444-4444-4444-4444-444444444444"),
                live_of_kind: format!("{LIVE_INSTANCE}/bot/55555555-5555-5555-5555-555555555555"),
                unresolved: UnresolvedArn::NeverExisted,
            },
            Row {
                case: "the deleted AppInstance's own ARN",
                arn: DELETED_INSTANCE.to_string(),
                live_of_kind: LIVE_INSTANCE.to_string(),
                unresolved: UnresolvedArn::DeletedAppInstance,
            },
            Row {
                case: "an AppInstanceUser the delete cascaded away",
                arn: format!("{DELETED_INSTANCE}/user/alice"),
                live_of_kind: format!("{LIVE_INSTANCE}/user/held"),
                unresolved: UnresolvedArn::DeletedAppInstance,
            },
            Row {
                case: "an AppInstanceBot the delete cascaded away",
                arn: format!("{DELETED_INSTANCE}/bot/44444444-4444-4444-4444-444444444444"),
                live_of_kind: format!("{LIVE_INSTANCE}/bot/55555555-5555-5555-5555-555555555555"),
                unresolved: UnresolvedArn::DeletedAppInstance,
            },
        ];

        for row in &rows {
            let Row {
                case,
                arn,
                live_of_kind,
                unresolved,
            } = row;

            // The store's own verdict is the reason a row expects what it expects, so it is
            // checked first: the ARN names no live resource of this service, for this reason.
            let held = store.unresolved_arn(arn);
            assert_eq!(
                held, *unresolved,
                "case {case:?}: expected this store to hold no resource under {arn:?} for the \
                 row's reason, got {held:?}"
            );

            // What this service's three tagging routes answer for the ARN out of its own store.
            let served = {
                let directory = directory();
                let guard = directory.lock();
                tagging_arn_refusal(&store, &guard, arn)
            };
            assert_eq!(
                served,
                Some(owed_refusal(arn, *unresolved)),
                "case {case:?}: expected this service's own routes to refuse {arn:?} with the \
                 one rule's class, code and sentence, got {served:?}"
            );

            // The MOUNT's publication, in a directory no create has written in: the kinds this
            // service mints, each carrying the refusal it serves for an absent ARN of that kind.
            let mounted_directory = directory();
            publish_owned_resource_kinds(&mounted_directory);
            let mounted = mounted_directory.lock().withdrawn_refusal(arn);
            assert_eq!(
                mounted,
                Some(owed_record(arn, UnresolvedArn::NeverExisted)),
                "case {case:?}: expected the mount's publication to answer {arn:?} with this \
                 service's own refusal for an ARN of that kind it holds nothing under, got \
                 {mounted:?}"
            );

            // The CREATE's publication, in a directory nothing was mounted in, so what answers
            // the absent ARN is the create's own statement of its kind.
            let created_directory = directory();
            publish_created_resource(&created_directory, live_of_kind, Vec::new(), || {
                panic!("case {case:?}: a publication carrying no tags cannot be refused")
            })
            .unwrap_or_else(|refusal| {
                panic!("case {case:?}: expected the publication to stand, got {refusal:?}")
            });
            let created = created_directory.lock().withdrawn_refusal(arn);
            assert_eq!(
                created,
                Some(owed_record(arn, UnresolvedArn::NeverExisted)),
                "case {case:?}: expected the create's publication to answer {arn:?} with this \
                 service's own refusal for an ARN of that kind it holds nothing under, got \
                 {created:?}"
            );
            assert_eq!(
                created, mounted,
                "case {case:?}: expected the create's publication and the mount's to answer \
                 {arn:?} with one value, got {created:?} and {mounted:?}"
            );
            // And a publication refuses the absent ARNs of its kind, never the live resource it
            // was made for.
            let live = created_directory.lock().withdrawn_refusal(live_of_kind);
            assert_eq!(
                live, None,
                "case {case:?}: expected the live resource of the published kind to be served, \
                 got {live:?}"
            );

            // The DELETE's withdrawal, which is read WITH this store and so carries the reason
            // the two publications above cannot know: the permanent refusal for an ARN whose
            // `AppInstance` this service deleted.
            let deleted_directory = directory();
            publish_owned_resource_kinds(&deleted_directory);
            deleted_directory
                .lock()
                .withdraw(arn, withdrawal_for(&store, arn));
            let withdrawn = deleted_directory.lock().withdrawn_refusal(arn);
            assert_eq!(
                withdrawn,
                Some(owed_record(arn, *unresolved)),
                "case {case:?}: expected the delete's withdrawal of {arn:?} to carry the verdict \
                 this service's own routes serve for it, got {withdrawn:?}"
            );
        }
    }
}
