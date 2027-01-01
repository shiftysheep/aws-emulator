// SPDX-License-Identifier: CC0-1.0

//! The TAG directory the Amazon Chime SDK family shares: which tags are on which Chime
//! resource.
//!
//! Five of the six Chime services bind the SAME three generic tagging routes
//! (`GET /tags?arn=…`, `POST /tags?operation=tag-resource`,
//! `POST /tags?operation=untag-resource`) over resources of their own, and the only thing
//! in a tagging request that says which service's resource it is about is the resource ARN
//! — which travels in the request BODY for the write operations, where a claim predicate
//! reading [`http::request::Parts`] cannot see it. So a request that names no family
//! endpoint host has to be served by ONE member whichever resource it names
//! ([`crate::chime_family::claims_shared_tagging_space`]), and that is answerable only
//! because the tags themselves live HERE, keyed by resource ARN, instead of inside one
//! service's own state struct:
//!
//! * the engine keys state by TYPE, so one directory under one shared type is visible to
//!   every member; a copy inside a service's own state would be invisible to the member
//!   that serves the call, which would then report "no tags" for a resource that has them;
//! * a tag written through whichever member serves the write is read back by whichever
//!   member serves the read, so the three routes are one consistent read-write set.
//!
//! Nothing here names a wire shape: the directory holds resource ARNs and their key/value
//! pairs, and each reader projects them onto the `Tag` shape ITS model declares.
//!
//! The directory is a record of what this emulator TAGGED, so it is partial by
//! construction: a resource it holds no entry for simply has no tags. Every member that
//! binds the generic tagging routes writes the tags its CREATE operations were given here
//! too, so the tags of a resource are one piece of state whichever route wrote them.
//!
//! It also records, for the same reason, the ARNs whose owning member has DELETED the
//! resource ([`ChimeTagDirectory::withdraw`]): the member serving a tagging call cannot
//! read a sibling's store, so without that record it would report a deleted resource as a
//! live, untagged one.
//!
//! That record is what the owning member TOLD the directory, so like the tags themselves it
//! is partial in two ways, and a member whose own store can answer should ask its own store
//! first (as each member's `taggable`-style check does) and read this only for an ARN it
//! cannot resolve:
//!
//! * an ARN of a resource kind a member owns that it never created \u2014 or that carries
//!   another Region \u2014 was never withdrawn, so a sibling serving the call takes it at its
//!   word unless that member also PUBLISHES the KIND
//!   ([`ChimeTagDirectory::publish_resource_kind`], which an owner states as it is mounted)
//!   and the resources of it that it holds
//!   ([`ChimeTagDirectory::publish_live_resource`], which is what an owner's create does). A
//!   member that publishes from its create alone speaks for an absent ARN of its kind only
//!   once some OTHER resource of that kind exists, which is why the kind is published on its
//!   own;
//! * past [`MAX_WITHDRAWN_RESOURCES`] the oldest withdrawal is forgotten, after which that
//!   ARN reads as un-withdrawn again \u2014 and is answered from the publication of its kind,
//!   where its owner published one.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The ARN namespace (`aws.api#service$arnNamespace`) every resource of the Chime family
/// carries, and so the vendor field a tagging call's `ResourceARN` has to name: source
/// `smithy_query(query="service_info")` on any of the six models, `awsService.arnNamespace`.
pub const CHIME_ARN_NAMESPACE: &str = "chime";

/// The resource TYPES of the Chime family whose resources carry tags — the `<type>` of
/// `arn:<partition>:chime:<region>:<account>:<type>/<id>`, which is what says whether an
/// ARN names something the family can tag at all.
///
/// Source: the ARN each member MINTS for a resource whose create carries a `Tags` member,
/// taken from that member's own derivation rather than written out a second time here —
/// `app-instance` for the Chime SDK Identity app instance and its children (the Chime SDK
/// Messaging channel and channel flow hang off the same type), `meeting` for the Chime SDK
/// Meetings meeting, the three Chime SDK Media Pipelines types, and `vc` for the Chime SDK
/// Voice Connector. A Chime resource type NOT in this list is one no member tags (a Voice
/// Connector group, whose create declares no `Tags` member at all), and a value that is no
/// ARN of this namespace names nothing of the family.
pub const CHIME_TAGGABLE_RESOURCE_TYPES: &[&str] = &[
    "app-instance",
    "media-insights-pipeline-configuration",
    "media-pipeline",
    "media-pipeline-kinesis-video-stream-pool",
    "meeting",
    "vc",
];

/// The sentence a tagging call naming an ARN that addresses no taggable resource of this
/// family is refused with, beside the family's `BadRequest` code and HTTP 400.
///
/// Fixed text, with no variable part: the refusal says the request's resource is not one
/// this API can tag, and names no value of the request.
pub const INVALID_TAGGED_RESOURCE: &str = "Invalid resource";

/// The tag-key PREFIX reserved for the tags the platform itself sets on a resource, which
/// no end user writes or removes: a key carrying it names a SYSTEM tag.
///
/// Not a constraint of any Chime model — every family model declares `TagKey` as a plain
/// bounded string — but the account-wide tagging rule every AWS service enforces on the keys
/// a caller supplies, so it is stated once for the family here rather than per member.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence a tagging call that would mutate a tag in the reserved namespace is refused
/// with, beside the family's `BadRequest` code and HTTP 400.
///
/// Fixed text with no variable part: the refusal says the request's KEY is in the namespace
/// the platform reserves, and names neither the key it refused, nor the resource, nor the
/// caller. It states what is wrong with the request rather than anything about the caller's
/// authority, which is a different error class.
///
/// One sentence for the whole family, for the reason this module's header gives: the generic
/// tagging routes are served by ONE member for every member's resource, so a refusal worded
/// per member would answer one resource two ways depending on which endpoint the client
/// reached.
pub const SYSTEM_TAG_MUTATION_REFUSED: &str =
    "Tag keys cannot contain system tags starting with aws:";

/// The sentence a tag WRITE is refused with when the pairs it asks for would leave the
/// resource holding more than `max_tags` tags, beside the family's `BadRequest` code and
/// HTTP 400.
///
/// Fixed text apart from the CEILING it names, which is the limit the write would have
/// exceeded and the only number a client can act on — the tag count the serving member's own
/// `TagList` bounds a resource by ([`MAX_TAGS_PER_RESOURCE`] for four of the five members,
/// 200 for the Chime SDK Media Pipelines one). It names neither the resource nor how many
/// tags the merged set would have held: what is reported is that the RESULTANT set would be
/// over the ceiling, which is the same fact however far over it the request would have gone
/// and whichever resource it named.
///
/// One sentence, and the family's `BadRequestException` (HTTP 400) to carry it, for the
/// reason the module header gives: the generic tagging routes are served by ONE member for
/// every member's resource, so the member that answers a tagging call is not the one the
/// client addressed — a refusal worded or classed per member answers one resource two ways
/// depending on which endpoint the client reached, and a shape only the serving member's model
/// declares is a code the client's own model never names. `BadRequestException` is the one
/// client-error shape every member declares for all three routes
/// (`smithy_query(query="operation",operation="TagResource")` on each of the five models).
#[must_use]
pub fn resultant_tag_set_message(max_tags: usize) -> String {
    format!("The resultant tag set must not have more than {max_tags} user tags.")
}

/// Whether `key` names a SYSTEM tag — one in the namespace [`RESERVED_TAG_KEY_PREFIX`]
/// reserves.
///
/// The prefix is matched WITHOUT regard to ASCII case: what is reserved is the namespace,
/// not one casing of it, so no spelling of it reaches the directory. A key that merely
/// CARRIES the prefix further along (`team:aws:owner`) is an ordinary key — the namespace is
/// where a key BEGINS.
#[must_use]
pub fn names_system_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is
/// refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written.
///
/// ANY key in the reserved namespace refuses the request as a WHOLE: a tagging call is
/// all-or-nothing, so an ordinary key sent beside a reserved one is not applied either, which
/// is why this is asked of the whole list before the directory is touched.
#[must_use]
pub fn mutates_a_system_tag<'a, I>(keys: I) -> bool
where
    I: IntoIterator<Item = &'a str>,
{
    keys.into_iter().any(names_system_tag_key)
}

/// Whether `resource_arn` NAMES a taggable resource of this family: an ARN of the family's
/// namespace whose resource field is a type the family tags
/// ([`CHIME_TAGGABLE_RESOURCE_TYPES`]) carrying an id under it.
///
/// The ARN-FORM half of a tagging call's decision, and the half that is settled before any
/// store is read: a value that is no ARN, one of another vendor, one whose resource type no
/// member of the family tags, and one that spells a taggable type with NO id — which is the
/// id of no resource, however it is spelled — all address nothing taggable, whichever member
/// serves the call. So each is a malformed REQUEST ([`INVALID_TAGGED_RESOURCE`]) rather than
/// a resource that happens to be missing. Whether a resource an ARN does name still EXISTS is
/// the other half, which only the member owning that resource type can answer
/// ([`addresses_taggable_resource`]).
///
/// The vendor, the resource type and the id are read through the workspace's one ARN parse
/// ([`crate::arn`]), so both separators AWS writes a resource id with (`<type>/<id>`,
/// `<type>:<id>`) reach the same answer, and so do a type with no separator at all and one
/// with an empty id after it.
#[must_use]
pub fn names_taggable_family_resource(resource_arn: &str) -> bool {
    let Some(arn) = crate::arn::parse_of(resource_arn, CHIME_ARN_NAMESPACE) else {
        return false;
    };
    let resource_type = arn.resource_type();
    CHIME_TAGGABLE_RESOURCE_TYPES.contains(&resource_type)
        && crate::arn::resource_id_of_type(resource_arn, resource_type)
            .is_some_and(|id| !id.is_empty())
}

/// How many tags one resource carries at once, for a member whose model does not say
/// otherwise.
///
/// From the models themselves: the Chime SDK Identity, Messaging, Meetings and Voice
/// `TagList` is bounded at 50 members
/// (`smithy_query(query="operation",operation="TagResource")` on each), so a resource of
/// one of those services cannot hold more than 50 tags and a request that would take it
/// past that is refused with the limit error that model declares. The Chime SDK Media
/// Pipelines model bounds its own `TagList` at 200 instead, and that member passes its own
/// bound to [`ChimeTagDirectory::tag_within`].
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// How many distinct resources the directory holds tags for at once.
///
/// An EMULATOR ceiling, not an AWS quota: the directory lives in memory for the lifetime
/// of the process, so without a bound a caller tagging fresh ARNs in a loop would grow it
/// without end. Past it the OLDEST tagged resource is dropped — never a newer one — so the
/// resources a running workflow just tagged still report their tags.
pub const MAX_TAGGED_RESOURCES: usize = 10_000;

/// How many WITHDRAWN resources the directory remembers
/// ([`ChimeTagDirectory::withdraw`]).
///
/// Bounded for the same reason and in the same way as [`MAX_TAGGED_RESOURCES`]: the record
/// grows by one ARN per delete and is released by no client call, so past the bound the
/// OLDEST withdrawal is forgotten and that ARN reads as one no member ever published
/// again. Each publishing member bounds its own resources far below this, so a workflow
/// that deletes everything it created still sees every one of those ARNs refused.
pub const MAX_WITHDRAWN_RESOURCES: usize = MAX_TAGGED_RESOURCES;

/// How many LIVE resources of ONE published resource kind the directory tracks
/// ([`ChimeTagDirectory::publish_live_resource`]).
///
/// An EMULATOR ceiling, for the reason [`MAX_TAGGED_RESOURCES`] gives, and far above what any
/// publishing member's own store holds. Past it the whole publication is FORGOTTEN rather than
/// trimmed, so an ARN of that kind reads as one no member published — which is what the
/// directory answered before any member published at all — because dropping entries from the
/// set instead would make a resource that is live read as an absent one.
pub const MAX_PUBLISHED_LIVE_RESOURCES: usize = MAX_TAGGED_RESOURCES;

/// How many resource KINDS the directory holds a publication for at once
/// ([`ChimeTagDirectory::publish_live_resource`]).
///
/// An EMULATOR ceiling on the publication map itself, beside the one above on each
/// publication's own set. A kind is structural — a resource type and the segments a child
/// nests under, with no part of any id in it ([`resource_kind`]) — so the kinds of this family
/// are a handful and this bound is far above them. It is stated all the same, so that the one
/// map nothing else bounds cannot grow with the calls a caller makes: past it a kind NO member
/// has published yet is not recorded, and an ARN of it keeps being taken at its word, which is
/// what the directory answered before any member published at all. A kind already published
/// goes on being published, so no resource that is live reads as an absent one.
pub const MAX_PUBLISHED_RESOURCE_KINDS: usize = 64;

/// What [`ChimeTagDirectory::tag`] did, so the caller maps it to the outcome its model
/// declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tagged {
    /// The pairs were stored on the resource.
    Stored,
    /// Storing them would take the resource past [`MAX_TAGS_PER_RESOURCE`]; nothing was
    /// written. Carries how many tags the resource would have ended up with.
    TooManyTags(usize),
}

/// The CLASS of refusal the member owning a withdrawn resource serves for a tagging call
/// naming it, as [`ChimeTagDirectory::withdraw`] records it.
///
/// The class, not a shape: every member of the family declares its own error shapes, so
/// the member that SERVES the call maps this onto the shape its own model declares. The
/// owner chooses the class because which one is right is a fact about the owner's
/// resource, not about which endpoint the client happened to address. It picks the SHAPE
/// and so the status; the `Code` inside that shape is published beside it
/// ([`Withdrawal`]), because one class covers more than one code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WithdrawnClass {
    /// The request named an identifier the owner no longer holds, so the input is invalid:
    /// the family's `BadRequestException` (HTTP 400).
    InvalidRequest,
    /// Access to the resource is revoked for good: the family's `ForbiddenException`
    /// (HTTP 403).
    Forbidden,
    /// The ARN is well formed and names nothing the owner holds, and the owner answers that
    /// as a resource that is not there rather than as a malformed request: the family's
    /// not-found shape (HTTP 404), which four of the six models declare as
    /// `NotFoundException` and the Chime SDK Meetings model as `ResourceNotFoundException`
    /// (`smithy_query(query="operation",operation="TagResource")` on each).
    ///
    /// A class of its own because the STATUS is part of what the owner answers: a member that
    /// mapped it onto the one above would serve a client-error status for a claim the owner
    /// makes in the not-found one, and a client branching on the status would read the two
    /// apart.
    NotFound,
}

/// The refusal recorded for one withdrawn ARN: the class the owner chose, the `Code` it
/// puts in that shape, and the wording it serves.
///
/// All THREE are published, and the member serving the call re-derives none of them: a
/// client branches on the `Code`, and one class carries more than one of them — a member
/// whose shape for an absent resource is the family's `BadRequestException` identifies that
/// absence by its own code — so a serving member that chose a code from the class alone
/// would answer a code the owner itself never serves for that ARN. Every family model
/// admits the codes the members publish: four declare `Code` as the same `ErrorCode` enum
/// and the fifth as a free string (`smithy_query(query="shape",shape="ErrorCode")`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withdrawal {
    /// Which error class — and so which status — the serving member must answer with.
    pub class: WithdrawnClass,
    /// The `Code` member of that refusal, as the OWNER serves it.
    pub code: String,
    /// The `Message` member of that refusal, as the OWNER words it.
    pub message: String,
}

impl Withdrawal {
    /// The refusal a member publishes for an ARN it has stopped holding: the class, the
    /// `Code` and the wording it would itself answer a tagging call naming that ARN with.
    #[must_use]
    pub fn new(
        class: WithdrawnClass,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            class,
            code: code.into(),
            message: message.into(),
        }
    }
}

/// How the member owning a resource kind WORDS the refusal for an ARN of that kind which
/// names none of the resources it holds: the class, the `Code` and the sentence it would
/// itself answer a tagging call naming THAT ARN with.
///
/// A function of the ARN rather than one sentence, because a publication speaks for every
/// absent ARN of a kind at once ([`ChimeTagDirectory::publish_live_resource`]) while a
/// member's sentence for an absent resource may NAME the ARN it refuses — which one
/// recorded sentence cannot do for the next ARN. A member whose sentence names no value of
/// the request ignores the argument and answers its one refusal.
///
/// It is a plain function so the directory can hold it: nothing it needs is in the owner's
/// store, since the only ARNs it is asked about are ones that store holds nothing under.
pub type AbsentResourceRefusal = fn(&str) -> Withdrawal;

/// What the member owning one resource KIND publishes about it
/// ([`ChimeTagDirectory::publish_live_resource`]): the ARNs of the resources of that kind it
/// currently holds, and how it words the refusal for an ARN of the kind that names none of
/// them.
///
/// The ARNs rather than the ids: a resource is addressed in a tagging call by its whole ARN,
/// and the owner is the only component that knows which ARN it minted — so an ARN carrying a
/// live resource's id under another Region, account or partition names no resource of the
/// family, and the member serving the call can say so without reading the owner's store.
#[derive(Debug, Clone)]
struct PublishedResourceKind {
    /// How the OWNER words the refusal a tagging call earns for an ARN of this kind that is
    /// not among `live` — published for the reason [`Withdrawal`] gives.
    refusal: AbsentResourceRefusal,
    /// The ARNs of the live resources of this kind.
    live: BTreeSet<String>,
    /// Set once `live` reached [`MAX_PUBLISHED_LIVE_RESOURCES`], after which this kind is no
    /// longer published at all and its ARNs are taken at their word again. Bounding the set
    /// by FORGETTING the publication rather than by dropping entries from it is what keeps a
    /// live resource from reading as an absent one: a member that publishes past the ceiling
    /// loses the refusal, never gains a wrong one.
    abandoned: bool,
}

/// The KIND of resource `resource_arn` names: the segments of its resource field that say
/// WHAT the resource is, with the ids that say WHICH one left out — `app-instance` for
/// `app-instance/<id>`, `app-instance/user` for `app-instance/<id>/user/<id>`, and `vc` for
/// both `vc/<id>` and `vc:<id>`.
///
/// The key a publication is recorded under, rather than the leading resource TYPE alone,
/// because members of this family SHARE a resource type: a Chime SDK Messaging channel hangs
/// off a Chime SDK Identity app instance as `app-instance/<id>/channel/<id>`, so a publication
/// keyed by `app-instance` would have the identity member's live set answer for a channel its
/// own owner holds and report a live resource as an absent one. A KIND belongs to one member,
/// and only the member that mints a kind publishes it.
///
/// Read through the workspace's one ARN parse ([`crate::arn`]): the TYPE is the token the
/// parse reads before the resource field's first separator, so the two spellings of one
/// resource (`vc/<id>`, `vc:<id>`) name one kind, and the path UNDER it is split on `/` alone,
/// because that is the separator AWS nests a child resource's `<segment>/<id>` pair under. So
/// no part of an id reaches the kind even when the id itself carries a colon, which several
/// members' caller-chosen identifiers admit. `None` for a value that is no resource ARN, and
/// for one whose resource field begins with a separator and so names no type: neither names a
/// resource, so neither names a kind.
fn resource_kind(resource_arn: &str) -> Option<String> {
    let resource_type = crate::arn::resource_type(resource_arn)?;
    let mut kind = resource_type.to_string();
    // What the resource field carries UNDER the type: this resource's own id, and then the
    // `<segment>/<id>` pair of each child nested inside its parent. `None` is the resource
    // field that is the type alone, which names the type with no id and so that bare kind.
    let Some(under_type) = crate::arn::resource_id_of_type(resource_arn, resource_type) else {
        return Some(kind);
    };
    // The id comes first, so the segments that NAME a kind are every second one after it.
    for segment in under_type.split('/').skip(1).step_by(2) {
        // A path that ends in a separator names no deeper kind, so the kind is the one above
        // it — the same kind the id-carrying form of that path names.
        if segment.is_empty() {
            break;
        }
        kind.push('/');
        kind.push_str(segment);
    }
    Some(kind)
}

/// The directory itself: the tags of every tagged resource, keyed by resource ARN.
///
/// `BTreeMap` (not `HashMap`) for the tags of one resource, so a listing walks them in a
/// stable key order rather than a per-process random one.
#[derive(Debug, Default)]
pub struct ChimeTagDirectory {
    tags: BTreeMap<String, BTreeMap<String, String>>,
    /// The order resources were first tagged in, so the oldest can be dropped first.
    order: VecDeque<String>,
    /// The ARNs whose OWNING member has deleted the resource, each with the refusal that
    /// member serves for a tagging call naming it ([`ChimeTagDirectory::withdraw`]).
    withdrawn: BTreeMap<String, Withdrawal>,
    /// The order those ARNs were withdrawn in, so the oldest can be dropped first.
    withdrawn_order: VecDeque<String>,
    /// What each member publishes about a resource KIND it owns, keyed by that kind, at most
    /// [`MAX_PUBLISHED_RESOURCE_KINDS`] of them
    /// ([`ChimeTagDirectory::publish_live_resource`]).
    published: BTreeMap<String, PublishedResourceKind>,
}

impl ChimeTagDirectory {
    /// Apply `pairs` to `resource_arn`: a key the resource does not carry is added, and a
    /// key it already carries is RE-VALUED — tagging is a merge, not a replacement, so
    /// tags a previous call set are kept.
    ///
    /// Nothing is written when the merged set would exceed [`MAX_TAGS_PER_RESOURCE`], so a
    /// refused call leaves the resource's tags exactly as they were.
    pub fn tag<I>(&mut self, resource_arn: &str, pairs: I) -> Tagged
    where
        I: IntoIterator<Item = (String, String)>,
    {
        self.tag_within(resource_arn, pairs, MAX_TAGS_PER_RESOURCE)
    }

    /// [`tag`](Self::tag) under the tag count the CALLER's model bounds a resource by,
    /// for a member whose `TagList` is not the family's usual 50 members.
    pub fn tag_within<I>(&mut self, resource_arn: &str, pairs: I, max_tags: usize) -> Tagged
    where
        I: IntoIterator<Item = (String, String)>,
    {
        let mut merged = self.tags.get(resource_arn).cloned().unwrap_or_default();
        for (key, value) in pairs {
            merged.insert(key, value);
        }
        if merged.len() > max_tags {
            return Tagged::TooManyTags(merged.len());
        }
        if self.tags.insert(resource_arn.to_string(), merged).is_none() {
            self.order.push_back(resource_arn.to_string());
            while self.order.len() > MAX_TAGGED_RESOURCES {
                if let Some(oldest) = self.order.pop_front() {
                    self.tags.remove(&oldest);
                }
            }
        }
        Tagged::Stored
    }

    /// Remove the tags `keys` names from `resource_arn`, and answer how many were
    /// actually removed.
    ///
    /// A key the resource does not carry is not an error: untagging is stated as the
    /// absence of those keys afterwards, so repeating one call answers the same as making
    /// it once.
    pub fn untag(&mut self, resource_arn: &str, keys: &[String]) -> usize {
        let Some(tags) = self.tags.get_mut(resource_arn) else {
            return 0;
        };
        let before = tags.len();
        tags.retain(|key, _| !keys.iter().any(|dropped| dropped == key));
        let removed = before - tags.len();
        if tags.is_empty() {
            self.forget(resource_arn);
        }
        removed
    }

    /// The tags of `resource_arn`, in key order; empty for a resource the directory holds
    /// no entry for.
    pub fn tags_of(&self, resource_arn: &str) -> Vec<(String, String)> {
        self.tags
            .get(resource_arn)
            .map(|tags| {
                tags.iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Drop every tag of `resource_arn` — what the service that owns the resource calls
    /// when the resource itself is deleted, so a deleted resource leaves no tags behind.
    /// Answers whether the directory held an entry for it.
    pub fn forget(&mut self, resource_arn: &str) -> bool {
        self.order.retain(|held| held != resource_arn);
        self.tags.remove(resource_arn).is_some()
    }

    /// Drop every tag of `resource_arn` AND record that the member owning the resource has
    /// deleted it, so a later tagging call naming that ARN is refused instead of served.
    ///
    /// The owning member calls this from its own delete; `refusal` is the class, the `Code`
    /// and the wording IT serves for a tagging call naming an id it no longer holds, so the
    /// member that happens to serve that call answers the owner's refusal rather than one of
    /// its own. The record has to live here rather than in that member's own store because
    /// the family's three generic tagging routes are served by ONE member for every member's
    /// resource (see this module's header): the member serving the call cannot read a
    /// sibling's store, so without this it would report a deleted resource as a live,
    /// untagged one.
    ///
    /// A withdrawal also RELEASES the ARN from the live set published for its kind
    /// ([`Self::release_live_resource`]), the counterpart of the readmission a publication
    /// makes: the owner has stopped holding the resource, so once this bounded record is
    /// forgotten the publication of its kind is what goes on answering that the ARN names
    /// nothing.
    pub fn withdraw(&mut self, resource_arn: &str, refusal: Withdrawal) {
        self.forget(resource_arn);
        self.release_live_resource(resource_arn);
        if self
            .withdrawn
            .insert(resource_arn.to_string(), refusal)
            .is_none()
        {
            self.withdrawn_order.push_back(resource_arn.to_string());
            while self.withdrawn_order.len() > MAX_WITHDRAWN_RESOURCES {
                if let Some(oldest) = self.withdrawn_order.pop_front() {
                    self.withdrawn.remove(&oldest);
                }
            }
        }
    }

    /// The refusal a tagging call naming `resource_arn` gets because the member owning that
    /// resource says the ARN names none of its live resources, or `None` when no member says
    /// so.
    ///
    /// Two records answer it, and both are the OWNER's:
    ///
    /// * the ARN was WITHDRAWN — the owner deleted the resource it named ([`Self::withdraw`]);
    /// * the ARN's resource KIND is PUBLISHED and the ARN is not among its live ones
    ///   ([`Self::publish_live_resource`]) — which is the only way a member serving the call
    ///   can tell an ARN of a kind it does not own and never held from one of a kind whose
    ///   owner holds nothing under it.
    ///
    /// Every member that serves a tagging call reads this, so whichever one the request
    /// reached answers an ARN that names no live resource the same way — with the OWNER's
    /// class, `Code` and wording, the class mapped onto the error shape the SERVING member's
    /// own model declares and the other two carried through unchanged. The wording of a
    /// published refusal is the owner's for THIS ARN ([`AbsentResourceRefusal`]), because a
    /// member that names the absent ARN in its sentence serves one sentence per ARN.
    #[must_use]
    pub fn withdrawn_refusal(&self, resource_arn: &str) -> Option<Withdrawal> {
        if let Some(withdrawn) = self.withdrawn.get(resource_arn) {
            return Some(withdrawn.clone());
        }
        let published = self.published.get(&resource_kind(resource_arn)?)?;
        (!published.abandoned && !published.live.contains(resource_arn))
            .then(|| (published.refusal)(resource_arn))
    }

    /// Publish `resource_arn` as a LIVE resource of its KIND ([`resource_kind`]), with the way
    /// a tagging call naming an ARN of that kind which is not live is refused.
    ///
    /// What the member OWNING a resource kind calls from its create, the counterpart of
    /// [`Self::release_live_resource`] on its delete. The family's three generic tagging
    /// routes are served by whichever member a request reached, and that member cannot read a
    /// sibling's store, so without this it takes every ARN of a sibling's kind at its word and
    /// reports a resource nothing holds as a live, untagged one. Publishing the kind is what
    /// turns that silence into the owner's own refusal
    /// ([`Self::withdrawn_refusal`]): an ARN of a published kind is answered from the
    /// published set, while an ARN of a kind nobody publishes keeps being taken at its word.
    ///
    /// `refusal` words the class, the `Code` and the sentence the owner itself serves for such
    /// an ARN, for the reason [`Withdrawal`] gives. It is recorded per KIND, so every absent
    /// ARN of one kind is refused the one way its owner refuses it; the last publication's
    /// wording wins, which is the same function every call from one owner passes.
    ///
    /// A publish also READMITS the ARN ([`Self::readmit`]): an owner that mints an ARN from
    /// identifiers the caller chose hands the same ARN out again after a delete and a
    /// re-create, and the resource it names then exists.
    ///
    /// A value that is no ARN publishes nothing: it names no resource kind to publish under.
    /// Neither does a kind past [`MAX_PUBLISHED_RESOURCE_KINDS`] that no member has published
    /// yet, which is what bounds the map this records into.
    pub fn publish_live_resource(&mut self, resource_arn: &str, refusal: AbsentResourceRefusal) {
        let Some(kind) = resource_kind(resource_arn) else {
            return;
        };
        self.readmit(resource_arn);
        let Some(published) = self.published_kind(&kind, refusal) else {
            return;
        };
        published.live.insert(resource_arn.to_string());
        if published.live.len() > MAX_PUBLISHED_LIVE_RESOURCES {
            published.abandoned = true;
            published.live = BTreeSet::new();
        }
    }

    /// Publish the resource KIND `kind` as one this member OWNS, with no live resource of it
    /// yet — the half of [`Self::publish_live_resource`] that does not depend on a resource
    /// having been created.
    ///
    /// What the owning member states as it is MOUNTED, because which kinds it mints is a fact
    /// about the member and not about what a caller has done with it: a publication made only
    /// by a create speaks for an absent ARN of its kind only once some OTHER resource of that
    /// kind exists, so until the first create every ARN of the kind is still taken at its word
    /// and a sibling serving the family's shared tagging routes reports a resource nothing was
    /// ever created at as a live, untagged one — which is exactly the state a client that
    /// created nothing is in.
    ///
    /// `kind` is a kind as [`resource_kind`] reads one off an ARN: the resource TYPE, with the
    /// `/<segment>` of each child nested under it and no part of any id. `refusal` is the
    /// owner's, for the reason [`Self::publish_live_resource`] gives, and a kind already
    /// published keeps the live resources it holds — this states who owns the kind, it does not
    /// empty it.
    pub fn publish_resource_kind(&mut self, kind: &str, refusal: AbsentResourceRefusal) {
        self.published_kind(kind, refusal);
    }

    /// The publication of `kind`, made or re-worded with `refusal`, or `None` when the kind is
    /// past [`MAX_PUBLISHED_RESOURCE_KINDS`] or its publication was abandoned.
    ///
    /// The one place a publication is entered, so the ceiling on the map and the abandonment of
    /// one kind's set are read the same way whether the owner published a live resource or the
    /// kind alone.
    fn published_kind(
        &mut self,
        kind: &str,
        refusal: AbsentResourceRefusal,
    ) -> Option<&mut PublishedResourceKind> {
        // The ceiling is read BEFORE the entry is made, so the map never holds more than it:
        // a kind already published is always admitted, and a new one only while there is room
        // for it.
        if !self.published.contains_key(kind) && self.published.len() >= MAX_PUBLISHED_RESOURCE_KINDS
        {
            return None;
        }
        let published = self
            .published
            .entry(kind.to_string())
            .or_insert_with(|| PublishedResourceKind {
                refusal,
                live: BTreeSet::new(),
                abandoned: false,
            });
        if published.abandoned {
            return None;
        }
        published.refusal = refusal;
        Some(published)
    }

    /// Drop `resource_arn` from the live resources published for its KIND, so a tagging call
    /// naming it earns the refusal that kind's owner published.
    ///
    /// What the owning member calls from its delete, beside [`Self::forget`] — and what
    /// [`Self::withdraw`] does for it: the resource is gone, so every member serving a tagging
    /// call has to refuse its ARN rather than report it as a live, untagged resource. Answers
    /// whether the ARN was published as live.
    pub fn release_live_resource(&mut self, resource_arn: &str) -> bool {
        resource_kind(resource_arn)
            .and_then(|kind| self.published.get_mut(&kind))
            .is_some_and(|published| published.live.remove(resource_arn))
    }

    /// Drop any withdrawal recorded for `resource_arn`, so the ARN reads as a live one
    /// again. Answers whether a withdrawal was held.
    ///
    /// The counterpart of [`withdraw`](Self::withdraw), called by the owning member when it
    /// CREATES a resource under an ARN: a member that mints an ARN from identifiers the
    /// caller chose hands the same ARN out again after a delete and a re-create, and the
    /// resource that ARN names then exists, so the record of the earlier deletion must not
    /// outlive it and have a sibling refuse a tagging call for a live resource.
    pub fn readmit(&mut self, resource_arn: &str) -> bool {
        self.withdrawn_order.retain(|held| held != resource_arn);
        self.withdrawn.remove(resource_arn).is_some()
    }

    /// The withdrawn ARNs that are `prefix` itself or hang UNDER it — `<prefix>/…`, the way
    /// an AWS ARN nests a child resource inside its parent's resource field.
    ///
    /// What a member deleting a resource that OWNS others reads: the refusal it serves for a
    /// child it withdrew EARLIER changes when the parent goes too (the child is now gone
    /// because its parent is), so the owner restates those records
    /// ([`withdraw`](Self::withdraw)) instead of leaving a sibling answering the refusal the
    /// child earned while its parent was live.
    #[must_use]
    pub fn withdrawn_at_or_under(&self, prefix: &str) -> Vec<String> {
        self.withdrawn
            .keys()
            .filter(|held| {
                held.as_str() == prefix
                    || held
                        .strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .cloned()
            .collect()
    }

    /// How many resources the directory currently holds tags for.
    pub fn tagged_resources(&self) -> usize {
        self.tags.len()
    }
}

/// Whether a tagging call of a family member may address `resource_arn` at all.
///
/// The ARN has to name a resource of this family — one in the family's ARN namespace
/// ([`CHIME_ARN_NAMESPACE`]), read through the one parse this workspace states for a
/// caller-supplied ARN ([`crate::arn`]) — so a value that is no ARN, or another vendor's,
/// names nothing to tag.
///
/// `own_resource_exists` is what the CALLING member's own store says about it:
/// `Some(true)` / `Some(false)` when the ARN names a resource type that member mints and
/// its store does or does not hold it, and `None` when the ARN names another member's
/// resource. A sibling's resource is taken at its word rather than refused as absent: the
/// member serving the family's shared tagging routes cannot read a sibling's store, and
/// the tags themselves are keyed by ARN here rather than held by either store.
///
/// Every member reads THIS predicate, so the five cannot disagree about which ARNs the
/// shared routes serve.
#[must_use]
pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
    crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
        && own_resource_exists.unwrap_or(true)
}

#[cfg(test)]
mod tests {
    //! The directory over what the tagging rule generalises over: how many pairs one call
    //! carries, a key written twice, keys removed one by one, a key that was never there,
    //! and the two bounds.

    use super::*;

    fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a tag key BEGINNING with the reserved prefix, however it is cased, names a
    /// system tag no caller may mutate, and a list carrying one anywhere refuses the whole
    /// request; a key that merely carries the prefix further along is ordinary.
    ///
    /// The rows span what the rule generalises over: the casing of the prefix, the prefix
    /// alone, where in the key the prefix sits, a key shorter than the prefix, and the
    /// position of a reserved key in a list beside ordinary ones.
    #[test]
    fn the_reserved_namespace_is_the_prefix_a_key_begins_with() {
        // (case, the key, whether it names a system tag)
        let rows: &[(&str, &str, bool)] = &[
            ("the prefix alone", "aws:", true),
            ("a reserved key", "aws:costcenter", true),
            ("the prefix upper-cased", "AWS:costcenter", true),
            ("the prefix mixed-cased", "aWs:costcenter", true),
            ("the prefix without its colon", "aws", false),
            ("a key shorter than the prefix", "aw", false),
            ("the empty key", "", false),
            ("the prefix inside the key", "team:aws:owner", false),
            ("the prefix after one character", "_aws:owner", false),
            ("an ordinary key opening with the letters", "awsome", false),
            ("an ordinary key", "team", false),
        ];
        for (case, key, expected) in rows {
            let actual = names_system_tag_key(key);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // And the list-level question, which is what a tagging call asks: any reserved key
        // among the keys refuses the whole call, wherever in the list it sits.
        let lists: &[(&str, Vec<&str>, bool)] = &[
            ("no keys at all", vec![], false),
            ("ordinary keys only", vec!["team", "env"], false),
            ("a reserved key alone", vec!["aws:costcenter"], true),
            (
                "a reserved key after an ordinary one",
                vec!["team", "aws:costcenter"],
                true,
            ),
            (
                "a reserved key before an ordinary one",
                vec!["AWS:costcenter", "team"],
                true,
            ),
            (
                "an ordinary key carrying the prefix further along",
                vec!["team:aws:owner"],
                false,
            ),
        ];
        for (case, keys, expected) in lists {
            let actual = mutates_a_system_tag(keys.iter().copied());
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn tagging_merges_and_untagging_removes_only_the_keys_it_names() {
        let mut directory = ChimeTagDirectory::default();
        let arn = "arn:aws:chime:us-east-1:000000000000:app-instance/ai1";

        assert_eq!(
            directory.tag(arn, pairs(&[("env", "dev"), ("team", "core")])),
            Tagged::Stored,
            "case a first tagging call: expected it stored"
        );
        assert_eq!(
            directory.tags_of(arn),
            pairs(&[("env", "dev"), ("team", "core")]),
            "case a first tagging call: expected both pairs in key order"
        );

        // A second call merges: the repeated key is re-valued, the new one added, and the
        // untouched one kept.
        directory.tag(arn, pairs(&[("env", "prod"), ("tier", "gold")]));
        assert_eq!(
            directory.tags_of(arn),
            pairs(&[("env", "prod"), ("team", "core"), ("tier", "gold")]),
            "case a merging call: expected the re-valued, kept and added pairs"
        );

        // Untagging removes exactly the keys it names; a key the resource never carried
        // removes nothing and is not an error.
        assert_eq!(
            directory.untag(arn, &["team".to_string(), "absent".to_string()]),
            1,
            "case untagging one present and one absent key: expected one removal"
        );
        assert_eq!(
            directory.tags_of(arn),
            pairs(&[("env", "prod"), ("tier", "gold")]),
            "case untagging: expected only the named key gone"
        );

        // Removing the rest leaves the resource with no tags at all.
        directory.untag(arn, &["env".to_string(), "tier".to_string()]);
        assert!(
            directory.tags_of(arn).is_empty() && directory.tagged_resources() == 0,
            "case untagging every key: expected no tags and no entry, got {:?}",
            directory.tags_of(arn)
        );
    }

    #[test]
    fn the_directory_is_bounded_by_the_models_tag_count_and_its_own_capacity() {
        let mut directory = ChimeTagDirectory::default();
        let arn = "arn:aws:chime:us-east-1:000000000000:app-instance/ai2";

        // Rows: a resource filled to the modelled maximum, one more past it, and a
        // re-value of an existing key AT the maximum (which adds nothing, so it fits).
        let full: Vec<(String, String)> = (0..MAX_TAGS_PER_RESOURCE)
            .map(|index| (format!("k{index:02}"), "v".to_string()))
            .collect();
        assert_eq!(
            directory.tag(arn, full),
            Tagged::Stored,
            "case exactly MAX_TAGS_PER_RESOURCE tags: expected them stored"
        );
        assert_eq!(
            directory.tag(arn, pairs(&[("one-too-many", "v")])),
            Tagged::TooManyTags(MAX_TAGS_PER_RESOURCE + 1),
            "case one tag past the maximum: expected the refusal"
        );
        assert_eq!(
            directory.tags_of(arn).len(),
            MAX_TAGS_PER_RESOURCE,
            "case one tag past the maximum: expected the refused call to write nothing"
        );
        assert_eq!(
            directory.tag(arn, pairs(&[("k00", "re-valued")])),
            Tagged::Stored,
            "case re-valuing a key at the maximum: expected it stored"
        );

        // The capacity bound drops the OLDEST tagged resource, never a newer one.
        let mut directory = ChimeTagDirectory::default();
        for index in 0..=MAX_TAGGED_RESOURCES {
            directory.tag(&format!("arn:aws:chime:::app-instance/{index}"), pairs(&[("k", "v")]));
        }
        assert_eq!(
            directory.tagged_resources(),
            MAX_TAGGED_RESOURCES,
            "case one resource past capacity: expected the directory to stay at its bound"
        );
        assert!(
            directory
                .tags_of("arn:aws:chime:::app-instance/0")
                .is_empty(),
            "case one resource past capacity: expected the oldest resource dropped"
        );
        assert_eq!(
            directory
                .tags_of(&format!("arn:aws:chime:::app-instance/{MAX_TAGGED_RESOURCES}"))
                .len(),
            1,
            "case one resource past capacity: expected the newest resource kept"
        );
    }

    #[test]
    fn a_members_own_tag_count_bound_is_the_one_its_model_declares() {
        // The Chime SDK Media Pipelines model bounds its `TagList` at 200 rather than 50,
        // so a resource of that member holds up to 200 tags through the same directory.
        let mut directory = ChimeTagDirectory::default();
        let arn = "arn:aws:chime:us-east-1:000000000000:media-pipeline/mp1";
        let wide: Vec<(String, String)> = (0..200)
            .map(|index| (format!("k{index:03}"), "v".to_string()))
            .collect();

        assert_eq!(
            directory.tag_within(arn, wide, 200),
            Tagged::Stored,
            "case 200 tags under a 200-tag bound: expected them stored"
        );
        assert_eq!(
            directory.tag_within(arn, pairs(&[("one-too-many", "v")]), 200),
            Tagged::TooManyTags(201),
            "case one tag past a 200-tag bound: expected the refusal"
        );
        assert_eq!(
            directory.tags_of(arn).len(),
            200,
            "case one tag past a 200-tag bound: expected the refused call to write nothing"
        );
    }

    #[test]
    fn one_sentence_refuses_every_tag_write_the_ceiling_turns_away() {
        // Rows: the two tag ceilings the family's models declare (50 for four of the five
        // members, 200 for the Chime SDK Media Pipelines one), and the bound either side of
        // the usual one — the sentence names the CEILING, never how far past it a request
        // went.
        let rows: [(&str, usize); 4] = [
            ("the family's usual ceiling", MAX_TAGS_PER_RESOURCE),
            ("the media-pipelines ceiling", 200),
            ("one below the usual ceiling", MAX_TAGS_PER_RESOURCE - 1),
            ("one above the usual ceiling", MAX_TAGS_PER_RESOURCE + 1),
        ];
        for (case, ceiling) in rows {
            let actual = resultant_tag_set_message(ceiling);
            assert_eq!(
                actual,
                format!("The resultant tag set must not have more than {ceiling} user tags."),
                "case {case:?}: expected the one sentence naming the ceiling, got {actual:?}"
            );
            assert!(
                !actual.contains("arn:"),
                "case {case:?}: the sentence names no resource, got {actual:?}"
            );
        }
    }

    #[test]
    fn withdrawing_a_resource_drops_its_tags_and_answers_the_owners_refusal() {
        let mut directory = ChimeTagDirectory::default();
        /// One row: the case, the ARN, the tags it carried, and the refusal its owner
        /// serves for it.
        struct Row {
            case: &'static str,
            arn: &'static str,
            tagged: Vec<(&'static str, &'static str)>,
            class: WithdrawnClass,
            code: &'static str,
            message: &'static str,
        }
        // Rows span what the rule generalises over: which member's resource type the ARN
        // names, whether the resource carried tags, and which class, code and wording its
        // owner serves — including TWO codes under the one invalid-request class, because
        // the members word an absent resource's code differently — so a member serving the
        // call cannot re-dress one owner's refusal as another's.
        let rows = [
            Row {
                case: "a tagged resource of one member",
                arn: "arn:aws:chime:us-east-1:000000000000:meeting/m1",
                tagged: vec![("env", "dev"), ("team", "core")],
                class: WithdrawnClass::InvalidRequest,
                code: "BadRequest",
                message: "Invalid meeting id",
            },
            Row {
                case: "an untagged resource of the same member",
                arn: "arn:aws:chime:eu-west-1:000000000000:meeting/m2",
                tagged: Vec::new(),
                class: WithdrawnClass::InvalidRequest,
                code: "BadRequest",
                message: "Invalid meeting id",
            },
            Row {
                case: "a resource of a member that codes an absent one as not found",
                arn: "arn:aws:chime:us-east-1:000000000000:app-instance/ai1/user/u1",
                tagged: vec![("env", "prod")],
                class: WithdrawnClass::InvalidRequest,
                code: "NotFound",
                message: "AppInstanceUser \
                          arn:aws:chime:us-east-1:000000000000:app-instance/ai1/user/u1 \
                          does not exist",
            },
            Row {
                case: "a resource of another member, refused as a revoked one",
                arn: "arn:aws:chime:us-east-1:000000000000:app-instance/ai1",
                tagged: vec![("k", "v")],
                class: WithdrawnClass::Forbidden,
                code: "Forbidden",
                message: "You are not allowed to make this request.",
            },
        ];

        for Row {
            case,
            arn,
            tagged,
            class,
            code,
            message,
        } in rows
        {
            let published = Withdrawal::new(class, code, message);
            directory.tag(arn, pairs(&tagged));
            assert_eq!(
                directory.withdrawn_refusal(arn),
                None,
                "case {case:?}: a live resource is not withdrawn"
            );

            directory.withdraw(arn, published.clone());
            assert_eq!(
                directory.withdrawn_refusal(arn),
                Some(published.clone()),
                "case {case:?}: expected the owner's class, code and wording, got {:?}",
                directory.withdrawn_refusal(arn)
            );
            assert!(
                directory.tags_of(arn).is_empty(),
                "case {case:?}: expected the withdrawal to drop the tags, got {:?}",
                directory.tags_of(arn)
            );
            // Repeating the withdrawal answers the same, and an ARN no member withdrew is
            // untouched by it.
            directory.withdraw(arn, published.clone());
            assert_eq!(
                directory.withdrawn_refusal(arn),
                Some(published.clone()),
                "case {case:?}: a repeated withdrawal changed the refusal"
            );
            assert_eq!(
                directory.withdrawn_refusal(&format!("{arn}x")),
                None,
                "case {case:?}: an ARN no member withdrew must not be refused"
            );
        }
    }

    #[test]
    fn creating_a_resource_again_under_a_withdrawn_arn_readmits_it() {
        // A member whose ARNs carry identifiers the caller chose hands the SAME ARN out
        // again after a delete and a re-create, so the record of the earlier deletion has to
        // be released by the create: otherwise a sibling serving a tagging call would refuse
        // a resource that exists.
        let mut directory = ChimeTagDirectory::default();
        // Rows: whether the re-created resource carries tags, and which class and code the
        // earlier delete recorded.
        let rows = [
            (
                "a resource re-created with tags after a revoking delete",
                "arn:aws:chime:us-east-1:000000000000:app-instance/ai1/user/u1",
                vec![("env", "prod")],
                WithdrawnClass::Forbidden,
                "Forbidden",
            ),
            (
                "a resource re-created with no tags after an invalid-request delete",
                "arn:aws:chime:eu-west-1:000000000000:app-instance/ai2/bot/b1",
                Vec::new(),
                WithdrawnClass::InvalidRequest,
                "NotFound",
            ),
        ];

        for (case, arn, tagged, class, code) in rows {
            directory.withdraw(arn, Withdrawal::new(class, code, "gone"));
            assert!(
                directory.readmit(arn),
                "case {case:?}: expected the readmission to report the withdrawal it released"
            );
            directory.tag(arn, pairs(&tagged));
            assert_eq!(
                directory.withdrawn_refusal(arn),
                None,
                "case {case:?}: expected a re-created resource to read as live, got {:?}",
                directory.withdrawn_refusal(arn)
            );
            assert_eq!(
                directory.tags_of(arn),
                pairs(&tagged),
                "case {case:?}: expected the tags the re-create was given"
            );
            assert!(
                !directory.readmit(arn),
                "case {case:?}: expected a second readmission to release nothing"
            );
        }
    }

    /// How an owner whose sentence for an absent resource NAMES that resource words its
    /// published refusal — the Chime SDK Identity form.
    fn absent_identity_resource(resource_arn: &str) -> Withdrawal {
        Withdrawal::new(
            WithdrawnClass::InvalidRequest,
            "NotFound",
            format!("resource {resource_arn} does not exist"),
        )
    }

    /// How an owner whose sentence names no value of the request words its published refusal
    /// — the Chime SDK Voice form, which answers one sentence for every absent ARN of its
    /// kind.
    fn absent_connector(_resource_arn: &str) -> Withdrawal {
        Withdrawal::new(
            WithdrawnClass::InvalidRequest,
            "BadRequest",
            INVALID_TAGGED_RESOURCE,
        )
    }

    #[test]
    fn a_published_kind_answers_its_absent_arns_and_leaves_every_other_kind_at_its_word() {
        // Two owners publishing from their creates: one whose resources are an app instance
        // and the identities under it, wording an absent one by NAMING it, and one whose
        // resource is a Voice Connector, wording every absent one the same way. A third
        // member's resource hangs off the same app instance under a segment of its own and is
        // published by nobody.
        let instance = "arn:aws:chime:us-east-1:000000000000:app-instance/ai1";
        let user = format!("{instance}/user/alice");
        // An identity id of the form several members' caller-chosen identifiers admit: the
        // Chime SDK Identity `AppInstanceUserId` pattern allows `:` inside the id
        // (`smithy_query(query="shape",shape="UserId")`), so an id is not part of the kind its
        // ARN is published under and cannot reach the key this directory records under.
        let colon_user = format!("{instance}/user/a:b");
        let connector = "arn:aws:chime:us-east-1:000000000000:vc/abcdefghijklmnopqrstu";

        let mut directory = ChimeTagDirectory::default();
        directory.publish_live_resource(instance, absent_identity_resource);
        directory.publish_live_resource(&user, absent_identity_resource);
        directory.publish_live_resource(&colon_user, absent_identity_resource);
        directory.publish_live_resource(connector, absent_connector);

        /// One row: the ARN a tagging call names and the refusal the member serving that call
        /// reads for it, or `None` when no owner says it names nothing.
        struct Row {
            case: &'static str,
            arn: String,
            refusal: Option<Withdrawal>,
        }
        let absent_identity = |arn: &str| Some(absent_identity_resource(arn));
        let absent_vc = Some(absent_connector(""));
        // Rows span what the rule generalises over: whether the ARN is one of the live ones,
        // which published kind it belongs to, how it fails to be live (another id, another
        // Region, the other id separator, a kind segment with no id), which owner's wording it
        // earns, and the kinds NOBODY published — a sibling's child under the same resource
        // type, a path deeper than a published kind, another member's type, and a value that
        // is no ARN.
        let rows = vec![
            Row {
                case: "the live app instance's own ARN",
                arn: instance.to_string(),
                refusal: None,
            },
            Row {
                case: "the live user's own ARN",
                arn: user.clone(),
                refusal: None,
            },
            Row {
                case: "the live user whose id carries a colon",
                arn: colon_user.clone(),
                refusal: None,
            },
            Row {
                case: "a user whose id carries a colon that nothing published",
                arn: format!("{instance}/user/c:d"),
                refusal: absent_identity(&format!("{instance}/user/c:d")),
            },
            Row {
                case: "the live connector's own ARN",
                arn: connector.to_string(),
                refusal: None,
            },
            Row {
                case: "another app instance of the published kind",
                arn: "arn:aws:chime:us-east-1:000000000000:app-instance/ai2".to_string(),
                refusal: absent_identity("arn:aws:chime:us-east-1:000000000000:app-instance/ai2"),
            },
            Row {
                case: "the live app instance's id under another Region",
                arn: "arn:aws:chime:eu-west-1:000000000000:app-instance/ai1".to_string(),
                refusal: absent_identity("arn:aws:chime:eu-west-1:000000000000:app-instance/ai1"),
            },
            Row {
                case: "the live app instance's id after the colon separator",
                arn: "arn:aws:chime:us-east-1:000000000000:app-instance:ai1".to_string(),
                refusal: absent_identity("arn:aws:chime:us-east-1:000000000000:app-instance:ai1"),
            },
            Row {
                case: "a user of the live app instance that nothing published",
                arn: format!("{instance}/user/bob"),
                refusal: absent_identity(&format!("{instance}/user/bob")),
            },
            Row {
                case: "the user segment with no id under the live app instance",
                arn: format!("{instance}/user"),
                refusal: absent_identity(&format!("{instance}/user")),
            },
            Row {
                case: "a connector of the published kind that nothing published",
                arn: "arn:aws:chime:us-east-1:000000000000:vc/00000000000000000000x".to_string(),
                refusal: absent_vc.clone(),
            },
            Row {
                case: "a sibling member's channel under the same app instance",
                arn: format!("{instance}/channel/c1"),
                refusal: None,
            },
            Row {
                case: "a path deeper than the published identity kind",
                arn: format!("{user}/endpoint/e1"),
                refusal: None,
            },
            Row {
                case: "another member's resource type, published by nobody",
                arn: "arn:aws:chime:us-east-1:000000000000:meeting/m1".to_string(),
                refusal: None,
            },
            Row {
                case: "a value that is no ARN, which names no kind",
                arn: "app-instance/ai1".to_string(),
                refusal: None,
            },
        ];

        for Row { case, arn, refusal } in rows {
            assert_eq!(
                directory.withdrawn_refusal(&arn),
                refusal,
                "case {case:?} ({arn}): expected the owner's own refusal for this very ARN, got \
                 {:?}",
                directory.withdrawn_refusal(&arn)
            );
        }

        // The two halves of the publication agree: an ARN the owner RELEASES earns the same
        // refusal as one it never published, and a withdrawal releases it too — so an ARN
        // whose withdrawal is later forgotten does not read as live again.
        assert!(
            directory.release_live_resource(instance),
            "expected the release to report the ARN it took out of the live set"
        );
        assert_eq!(
            directory.withdrawn_refusal(instance),
            absent_identity(instance),
            "case a released app instance: expected the owner's refusal, got {:?}",
            directory.withdrawn_refusal(instance)
        );
        let withdrawal = Withdrawal::new(WithdrawnClass::Forbidden, "Forbidden", "gone");
        directory.withdraw(&user, withdrawal.clone());
        assert_eq!(
            directory.withdrawn_refusal(&user),
            Some(withdrawal),
            "case a withdrawn user: expected the withdrawal's own refusal, got {:?}",
            directory.withdrawn_refusal(&user)
        );
        assert!(
            directory.readmit(&user) && !directory.release_live_resource(&user),
            "expected the withdrawal to have released the user from the live set, so only its \
             withdrawal record was left to release"
        );
        assert_eq!(
            directory.withdrawn_refusal(&user),
            absent_identity(&user),
            "case a withdrawn user whose record is forgotten: expected the publication of its \
             kind to go on refusing it, got {:?}",
            directory.withdrawn_refusal(&user)
        );
    }

    #[test]
    fn the_publication_map_is_bounded_by_the_kinds_it_may_hold() {
        // A kind carries no part of an id, so the kinds of this family are a handful; the map
        // is bounded all the same, and the bound is read before an entry is made. Past it a
        // kind no member has published yet is not recorded — its ARNs keep being taken at
        // their word, which is what the directory answered before any member published at all
        // — while a kind already published goes on answering for its own, so no resource that
        // is live reads as an absent one.
        let mut directory = ChimeTagDirectory::default();
        let held = "arn:aws:chime:us-east-1:000000000000:app-instance/ai1";
        directory.publish_live_resource(held, absent_identity_resource);

        // Every further kind, up to the ceiling and one past it. The ARNs are synthetic: what
        // the row varies is the KIND, which is the key the bound is about.
        for index in 0..MAX_PUBLISHED_RESOURCE_KINDS {
            directory.publish_live_resource(
                &format!("arn:aws:chime:us-east-1:000000000000:kind{index}/r1"),
                absent_connector,
            );
        }
        let last = format!(
            "arn:aws:chime:us-east-1:000000000000:kind{}/r1",
            MAX_PUBLISHED_RESOURCE_KINDS - 1
        );
        assert_eq!(
            directory.withdrawn_refusal(&format!(
                "arn:aws:chime:us-east-1:000000000000:kind{}/r2",
                MAX_PUBLISHED_RESOURCE_KINDS - 1
            )),
            None,
            "case one kind past the ceiling: expected it not to be published, so an ARN of it \
             is taken at its word"
        );
        assert_eq!(
            directory.withdrawn_refusal(&last),
            None,
            "case the ARN of a kind the ceiling turned away: expected it taken at its word too"
        );

        // The kinds published BEFORE the ceiling was reached are untouched by it, each still
        // answering for the ARNs of its own kind.
        assert_eq!(
            directory.withdrawn_refusal("arn:aws:chime:us-east-1:000000000000:app-instance/ai2"),
            Some(absent_identity_resource(
                "arn:aws:chime:us-east-1:000000000000:app-instance/ai2"
            )),
            "case a kind published before the ceiling: expected its owner's refusal for an ARN \
             it does not hold"
        );
        assert_eq!(
            directory.withdrawn_refusal(held),
            None,
            "case the live resource of that kind: expected it still read as live"
        );
    }

    #[test]
    fn a_kind_published_on_its_own_refuses_every_arn_of_it_until_one_is_published_live() {
        // The half of the owner-side protocol that does not wait for a create: a member states
        // the kinds it mints as it is mounted, so a client that created NOTHING still earns the
        // owner's refusal for an ARN of those kinds instead of a success for a resource nothing
        // holds. The rows span what the rule generalises over: a kind with no live resource at
        // all, the same kind once one of its resources is live, and a kind nobody published.
        let mut directory = ChimeTagDirectory::default();
        let kind = "app-instance";
        directory.publish_resource_kind(kind, absent_identity_resource);

        let absent = "arn:aws:chime:us-east-1:000000000000:app-instance/never-created";
        assert_eq!(
            directory.withdrawn_refusal(absent),
            Some(absent_identity_resource(absent)),
            "case a kind published with no live resource: expected its owner's refusal for \
             every ARN of it, got {:?}",
            directory.withdrawn_refusal(absent)
        );
        assert_eq!(
            directory.withdrawn_refusal("arn:aws:chime:us-east-1:000000000000:meeting/m1"),
            None,
            "case a kind nobody published: expected it taken at its word"
        );

        // Publishing a live resource of the kind leaves the kind published and answers for THAT
        // ARN alone.
        let held = "arn:aws:chime:us-east-1:000000000000:app-instance/ai1";
        directory.publish_live_resource(held, absent_identity_resource);
        assert_eq!(
            (
                directory.withdrawn_refusal(held),
                directory.withdrawn_refusal(absent)
            ),
            (None, Some(absent_identity_resource(absent))),
            "case a live resource of a published kind: expected it served while every other ARN \
             of its kind is refused"
        );

        // And stating the kind again — a second mount of the same member — keeps the live
        // resources it already holds, because it says who owns the kind and not what is in it.
        directory.publish_resource_kind(kind, absent_identity_resource);
        assert_eq!(
            directory.withdrawn_refusal(held),
            None,
            "case the kind stated again: expected the live resource still read as live"
        );
    }

    #[test]
    fn the_withdrawn_arns_at_or_under_a_parent_are_the_ones_its_deletion_speaks_for() {
        let mut directory = ChimeTagDirectory::default();
        let parent = "arn:aws:chime:us-east-1:000000000000:app-instance/ai1";
        // Rows span what the reading has to separate: the parent's own ARN, children nested
        // under it under different resource segments, a DIFFERENT parent whose ARN merely
        // starts with the same text, and another member's resource altogether.
        let held = [
            parent.to_string(),
            format!("{parent}/user/u1"),
            format!("{parent}/bot/b1"),
            format!("{parent}-other/user/u2"),
            "arn:aws:chime:us-east-1:000000000000:meeting/m1".to_string(),
        ];
        for arn in &held {
            directory.withdraw(
                arn,
                Withdrawal::new(WithdrawnClass::InvalidRequest, "NotFound", "gone"),
            );
        }

        let mut under = directory.withdrawn_at_or_under(parent);
        under.sort();
        assert_eq!(
            under,
            vec![
                parent.to_string(),
                format!("{parent}/bot/b1"),
                format!("{parent}/user/u1"),
            ],
            "case the withdrawn ARNs of one parent: expected the parent and its nested \
             children only, got {under:?}"
        );
        assert!(
            directory
                .withdrawn_at_or_under("arn:aws:chime:us-east-1:000000000000:app-instance/ai9")
                .is_empty(),
            "case a parent nothing was withdrawn under: expected none, got {:?}",
            directory
                .withdrawn_at_or_under("arn:aws:chime:us-east-1:000000000000:app-instance/ai9")
        );
    }

    #[test]
    fn a_tagging_call_addresses_a_family_arn_its_own_store_does_not_contradict() {
        // (case, ARN, what the calling member's own store says, may be addressed)
        let rows: [(&str, &str, Option<bool>, bool); 7] = [
            (
                "a resource of the calling member that exists",
                "arn:aws:chime:us-east-1:000000000000:app-instance/ai1",
                Some(true),
                true,
            ),
            (
                "a resource of the calling member that does not",
                "arn:aws:chime:us-east-1:000000000000:app-instance/gone",
                Some(false),
                false,
            ),
            (
                "a sibling member's resource, which this store cannot check",
                "arn:aws:chime:us-east-1:000000000000:meeting/m1",
                None,
                true,
            ),
            (
                "an account-less, region-less family ARN",
                "arn:aws:chime:::media-pipeline/mp1",
                None,
                true,
            ),
            (
                "another vendor's resource ARN",
                "arn:aws:sqs:us-east-1:000000000000:queue/q1",
                None,
                false,
            ),
            ("a value that is no ARN at all", "app-instance/ai1", None, false),
            ("an ARN with no resource field", "arn:aws:chime:us-east-1:000000000000", None, false),
        ];

        for (case, arn, own, expected) in rows {
            let actual = addresses_taggable_resource(arn, own);
            assert_eq!(
                actual, expected,
                "case {case:?} ({arn}, own {own:?}): expected {expected}, got {actual}"
            );
        }
    }

    #[test]
    fn only_an_arn_naming_a_resource_type_the_family_tags_addresses_something_taggable() {
        // Rows spanning what the ARN-form rule generalises over: the family type an ARN
        // names (every entry of the catalog, including the ones no case above cites), the
        // separator its id hangs off, a type with no id at all, a type no member tags, a
        // type that is a PREFIX of one it does, another vendor, and values that are no ARN.
        let mut rows: Vec<(String, String, bool)> = Vec::new();
        for resource_type in CHIME_TAGGABLE_RESOURCE_TYPES {
            rows.push((
                format!("a {resource_type} ARN"),
                format!("arn:aws:chime:us-east-1:000000000000:{resource_type}/r1"),
                true,
            ));
        }
        rows.extend(
            [
                ("the colon id separator", "arn:aws:chime:us-east-1:000000000000:meeting:m1", true),
                ("a child under a taggable type", "arn:aws:chime:::app-instance/ai1/channel/c1", true),
                ("a taggable type with no id segment", "arn:aws:chime:::vc", false),
                ("a taggable type with an empty id", "arn:aws:chime:::vc/", false),
                ("a type no member tags", "arn:aws:chime:us-east-1:000000000000:vcg/g1", false),
                ("a prefix of a taggable type", "arn:aws:chime:us-east-1:000000000000:v/c1", false),
                ("a taggable type as a suffix", "arn:aws:chime:us-east-1:000000000000:xvc/c1", false),
                ("another vendor's ARN", "arn:aws:sqs:us-east-1:000000000000:queue/q1", false),
                ("a value that is no ARN", "vc/c1", false),
                ("an ARN with no resource field", "arn:aws:chime:us-east-1:000000000000", false),
            ]
            .into_iter()
            .map(|(case, arn, expected)| (case.to_string(), arn.to_string(), expected)),
        );

        for (case, arn, expected) in rows {
            let actual = names_taggable_family_resource(&arn);
            assert_eq!(
                actual, expected,
                "case {case:?} ({arn}): expected {expected}, got {actual}"
            );
        }
    }
}
