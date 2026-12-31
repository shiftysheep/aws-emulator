// SPDX-License-Identifier: CC0-1.0

//! The tagging surface's shared rules: where one resource's tag set lives, how the tags a
//! request carries are normalised before they are stored, and the refusals a tagging
//! operation answers an ARN it cannot resolve with.
//!
//! One tag set per resource, held on the resource's own record in whichever registry owns
//! it, so `TagResource` writes and `ListTagsForResource` reads the SAME set the create
//! that minted the resource seeded. The resolution and the merge live here rather than in
//! a handler because both operations — and any further tagging operation — have to agree
//! on what a resource's tag set is; duplicating that across handlers is how they would
//! drift apart.

use crate::ops::types::{ResourceNotFoundException, ResourceTag};

use super::ComAmazonawsCostexplorerAwsinsightsindexserviceState;

/// How many tags a caller may hold on one resource.
///
/// From `TagResourceRequest$ResourceTags`: "Although the maximum number of array members
/// is 200, you can assign a maximum of 50 user-tags to one resource. The remaining are
/// reserved for Amazon Web Services use" — so the 200 the list's `@length` admits is the
/// wire bound and this is the per-resource one. A request past it is refused with
/// [`USER_TAG_MAXIMUM_REFUSAL`].
pub const MAX_USER_TAGS: usize = 50;

/// The tag-key prefix reserved for Amazon Web Services' own tags.
///
/// From `TagResourceRequest$ResourceTags`: "Don't use `aws:` as a prefix for your keys.
/// This prefix is reserved for Amazon Web Services use". The prefix satisfies the
/// modelled `ResourceTagKey` pattern, so the boundary validator admits such a key and the
/// rule is enforced here.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The sentence a caller-supplied tag in the reserved key namespace is refused with.
///
/// Wholly FIXED text for this refusal class — it names neither the key, nor the prefix,
/// nor the resource — and the wording Amazon Web Services' tagging surface answers a
/// request that tries to write a system tag with.
const SYSTEM_TAG_REFUSAL: &str = "System tags cannot be added/updated by requester";

/// The sentence a tagging operation refuses an unresolvable `ResourceArn` with.
///
/// Wholly FIXED text for this refusal class — it names neither the ARN, nor the resource
/// type, nor the account — and the wording Amazon Web Services' Cost Explorer tagging
/// surface answers an ARN it resolves to nothing with. It is deliberately NOT
/// `ResourceNotFoundException`'s documentation sentence ("The specified ARN in the request
/// doesn't exist."): a shape's doc string describes the error to a reader of the model, it
/// is not the message the service puts on the wire.
const RESOURCE_NOT_FOUND: &str = "Resource not found";

/// The sentence a request that would take a resource past [`MAX_USER_TAGS`] tags is
/// refused with.
///
/// Wholly FIXED text — it carries neither the resource, nor the number of tags the request
/// named, nor the maximum itself — and it is what the tagging surface answers a tag batch
/// it does not admit, through the 400 `ValidationException` channel every tagging
/// operation's ceiling refusal takes. `TooManyTagsException` is MODELLED by `TagResource`
/// and documented for this very condition ("a number of tags for a resource greater than
/// the maximum 50 user tags per resource"), but a shape's documentation describes the
/// error to a reader of the model: the ceiling is enforced where the request is weighed,
/// so the refusal is the validation one, and it reads the same whichever operation wrote
/// the tags.
pub const USER_TAG_MAXIMUM_REFUSAL: &str =
    "The request exceeds the maximum number of tags allowed per resource.";

/// The sentence a request that names NO tag key to act on is refused with.
///
/// Wholly FIXED text — it names neither the member, nor the resource, nor the bound — and it
/// is what Cost Explorer answers a tag-key list it will not act on, through the same 400
/// `ValidationException` channel the per-resource ceiling takes. The floor it states is the
/// SERVICE's and not the model's: `ResourceTagKeyList`'s own `@length` is
/// `(0, 200)` (`smithy_query(query="shape", shape="ResourceTagKeyList")`), so the boundary
/// admits the empty list and the rule is enforced where the request is weighed. A list the
/// MODEL floors at one member (`CostAllocationTagKeyList`, `@length(1, 100)`) is refused at
/// the boundary instead, with the constraint report that clause earns.
pub const EMPTY_TAG_KEY_LIST_REFUSAL: &str = "List of tag keys can't be empty";

/// Read the tag keys a request names to act on: `Ok` while the request names at least one,
/// and otherwise [`EMPTY_TAG_KEY_LIST_REFUSAL`].
///
/// A request naming no key asks for no change at all, which Cost Explorer refuses rather
/// than reporting as a change it made — so it is read BEFORE the resource's tag set is
/// reached, and a resource that holds tags keeps every one of them.
pub fn validate_tag_keys_to_remove(keys: &[String]) -> Result<(), String> {
    if keys.is_empty() {
        return Err(EMPTY_TAG_KEY_LIST_REFUSAL.to_string());
    }
    Ok(())
}

/// Normalise the tags a tagging or create request carries into the set to store.
///
/// Keys and values are TRIMMED of leading and trailing whitespace, and a key that repeats
/// within one request keeps the LAST value given for it, so the result holds each key
/// once — both rules are `TagResourceRequest$ResourceTags`': "Keys and values are trimmed
/// for any leading or trailing whitespaces" and "each key must be unique for the
/// resource".
///
/// `Err` carries the refusal message for a request this service does not admit: a key in
/// the reserved namespace, or one that is nothing but whitespace (trimming it leaves a key
/// shorter than the one character `ResourceTagKey`'s `@length` requires).
pub fn normalize_resource_tags(tags: &[ResourceTag]) -> Result<Vec<ResourceTag>, String> {
    let mut normalized: Vec<ResourceTag> = Vec::with_capacity(tags.len());
    for tag in tags {
        let key = tag.key.trim();
        let value = tag.value.trim();
        // Matched exactly as the member documents the prefix: tag keys are case sensitive
        // ("Keys and values are case sensitive"), so `aws:` is the reserved namespace and a
        // key differing from it in case is an ordinary user key.
        if key.starts_with(RESERVED_TAG_KEY_PREFIX) {
            return Err(SYSTEM_TAG_REFUSAL.to_string());
        }
        if key.is_empty() {
            return Err(
                "ResourceTags: a tag key must hold at least one character once its leading \
                 and trailing whitespace is trimmed"
                    .to_string(),
            );
        }
        let tag = ResourceTag {
            key: key.to_string(),
            value: value.to_string(),
        };
        match normalized.iter_mut().find(|held| held.key == tag.key) {
            Some(held) => *held = tag,
            None => normalized.push(tag),
        }
    }
    Ok(normalized)
}

/// Normalise the tags a CREATE seeds a resource's tag set with: the same rule as
/// [`normalize_resource_tags`], and the per-resource maximum as well.
///
/// A create reaches that maximum in ONE request, because `ResourceTagList`'s `@length`
/// admits 200 members while a resource holds at most [`MAX_USER_TAGS`] of them — so
/// without this a resource could be created already holding a tag set `TagResource` says
/// cannot exist. Both paths refuse it with [`USER_TAG_MAXIMUM_REFUSAL`] through the
/// validation channel, so the ceiling reads the same whichever operation wrote the tags.
pub fn normalize_created_resource_tags(tags: &[ResourceTag]) -> Result<Vec<ResourceTag>, String> {
    let normalized = normalize_resource_tags(tags)?;
    if normalized.len() > MAX_USER_TAGS {
        return Err(USER_TAG_MAXIMUM_REFUSAL.to_string());
    }
    Ok(normalized)
}

/// The tag set a resource carries after `incoming` is added to the `stored` one.
///
/// From `TagResource`'s own documentation: "If you specify a new tag key for the resource,
/// this tag is appended to the list of tags associated with the resource. If you specify a
/// tag key that is already associated with the resource, the new tag value you specify
/// replaces the previous value for that tag." So the merge keeps the stored order, writes
/// over the value of a key already held, and appends the keys that are new — it never
/// drops a key the request does not name.
pub fn merged_tags(stored: &[ResourceTag], incoming: &[ResourceTag]) -> Vec<ResourceTag> {
    let mut merged = stored.to_vec();
    for tag in incoming {
        match merged.iter_mut().find(|held| held.key == tag.key) {
            Some(held) => held.value = tag.value.clone(),
            None => merged.push(tag.clone()),
        }
    }
    merged
}

/// The tag set a resource carries once the keys `removed` names are dropped from the
/// `stored` one.
///
/// From `UntagResource`'s `ResourceTagKeys`: "If you specify a tag key that doesn't exist,
/// it's ignored" — so a key the resource does not hold removes nothing and the call is
/// still served. A key is matched after the same trimming a write applies, so the key a
/// caller removes is the key a caller can set.
pub fn tags_without_keys(stored: &[ResourceTag], removed: &[String]) -> Vec<ResourceTag> {
    stored
        .iter()
        .filter(|held| !removed.iter().any(|key| key.trim() == held.key))
        .cloned()
        .collect()
}

/// The refusal a tagging operation answers an ARN this account holds no resource under.
///
/// `ResourceName` is the modelled member for the ARN the request named, so the ARN is
/// reported there rather than interpolated into the sentence, which is fixed. Reached only
/// for an ARN of this service's namespace: a value of any other namespace names no resource
/// of this service at all and is refused before any registry is read
/// ([`super::validate_service_arn`]).
pub fn unknown_tagged_resource(resource_arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(RESOURCE_NOT_FOUND.to_string()),
        resource_name: Some(resource_arn.to_string()),
    }
}

impl ComAmazonawsCostexplorerAwsinsightsindexserviceState {
    /// The tag set stored on the resource `resource_arn` names, or `None` when this
    /// account holds no such resource.
    ///
    /// Resolved across EVERY registry the tagging surface covers, which `ResourceTag`
    /// documents as "Tagging is supported only for the following Cost Explorer resource
    /// types: `AnomalyMonitor`, `AnomalySubscription`, `CostCategory`" — so an ARN naming
    /// anything else resolves to nothing, exactly as one naming a resource that was never
    /// created does. An ENDED cost category definition (one the registry only retains as a
    /// tombstone so a read at a date inside its lifetime can still be answered) is not a
    /// resource the account holds either.
    pub fn resource_tags(&self, resource_arn: &str) -> Option<&Vec<ResourceTag>> {
        if let Some(monitor) = self.anomaly_monitors.get(resource_arn) {
            return Some(&monitor.resource_tags);
        }
        if let Some(subscription) = self.anomaly_subscriptions.get(resource_arn) {
            return Some(&subscription.resource_tags);
        }
        self.cost_categories
            .get(resource_arn)
            .filter(|definition| definition.effective_end.is_none())
            .map(|definition| &definition.resource_tags)
    }

    /// The same tag set, for a tagging operation that writes it. Resolves exactly as
    /// [`resource_tags`](Self::resource_tags) does, so a write and a read of one ARN can
    /// never reach different resources.
    pub fn resource_tags_mut(&mut self, resource_arn: &str) -> Option<&mut Vec<ResourceTag>> {
        if let Some(monitor) = self.anomaly_monitors.get_mut(resource_arn) {
            return Some(&mut monitor.resource_tags);
        }
        if let Some(subscription) = self.anomaly_subscriptions.get_mut(resource_arn) {
            return Some(&mut subscription.resource_tags);
        }
        self.cost_categories
            .get_mut(resource_arn)
            .filter(|definition| definition.effective_end.is_none())
            .map(|definition| &mut definition.resource_tags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a request naming the tag keys to act on is read exactly while it names at least
    /// one; the empty list the model admits is refused with the service's own sentence, and
    /// the keys themselves are not weighed here.
    ///
    /// The rows span the list sizes the rule divides — none, one, several, and the
    /// per-resource maximum — and a key that removes nothing, which is still a key the
    /// request named.
    #[test]
    fn a_request_must_name_at_least_one_tag_key_to_act_on() {
        let many: Vec<String> = (0..MAX_USER_TAGS).map(|n| format!("key-{n}")).collect();
        for named in [
            vec!["Owner".to_string()],
            vec!["Owner".to_string(), "Team".to_string()],
            // A key the resource does not hold is still a key the request named.
            vec!["NeverWritten".to_string()],
            many,
        ] {
            assert_eq!(
                validate_tag_keys_to_remove(&named),
                Ok(()),
                "case {named:?}: a request naming keys is read, not refused"
            );
        }
        let read = validate_tag_keys_to_remove(&[]);
        assert_eq!(
            read.clone().err(),
            Some(EMPTY_TAG_KEY_LIST_REFUSAL.to_string()),
            "case \"the empty list\": expected the service's own sentence, got {read:?}"
        );
    }
}
