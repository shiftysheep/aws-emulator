// SPDX-License-Identifier: CC0-1.0

//! The TAGS a Device Farm resource carries, and the ARN a caller names that resource by.
//!
//! Part of [`crate::state`]: the records themselves live there, and this module holds what
//! every tagging operation needs before it can read or write a tag set — WHICH resource a
//! caller-supplied `resourceARN` names, how many tags that resource may carry, and how a
//! value naming no taggable resource is refused. Resolving it in one place is what keeps
//! `TagResource`, `UntagResource` and `ListTagsForResource` from disagreeing about which
//! resource an ARN addresses, or about how a value that addresses none is refused.
//!
//! # The rules
//!
//! A tag set is keyed by the resource's own ARN rather than held on each record, because
//! the taggable resources of this service are not all records: a DEVICE belongs to the
//! fleet this service publishes ([`super::device_fleet`]), which no operation of the model
//! creates. One keyed set therefore serves every kind, and the resource a key names is
//! resolved against whichever store holds that kind.
//!
//! A tag key carries exactly one value on a resource (`smithy_query(query="shape",
//! shape="Tag")`), so the set is keyed by key: a second write of one key REPLACES its value
//! instead of adding a second entry, a write MERGES with the keys already held ("If
//! existing tags on a resource are not specified in the request parameters, they are not
//! changed", `TagResource`'s own documentation), and a removal takes only the keys it
//! names.
//!
//! "When a resource is deleted, the tags associated with that resource are also deleted"
//! (the same documentation), so the operation that releases a record releases its tag set
//! with it ([`ComAmazonawsDevicefarmDevicefarm20150623State::release_tags`]).

use std::collections::{BTreeMap, BTreeSet};

use super::{
    arn_not_found_message, device_fleet, invalid_arn_message, project_not_found_message,
    ComAmazonawsDevicefarmDevicefarm20150623State, DEVICE_POOL_RESOURCE_TYPE,
    NETWORK_PROFILE_RESOURCE_TYPE, PROJECT_RESOURCE_TYPE,
};
use crate::ops::types::Tag;

/// How many tags one Device Farm resource carries.
///
/// The bound `TooManyTagsException` itself documents — "The list of tags on the repository
/// is over the limit. The maximum number of tags that can be applied to a repository is 50"
/// (`smithy_query(query="shape",shape="TooManyTagsException")`) — so a write that would
/// leave a resource holding more than this many distinct keys is refused with that error.
///
/// The model's `TagList`/`TagKeyList` `@length` 0..150 bounds ONE request's list rather than
/// the set a resource holds, so it is the wider of the two and the boundary validator
/// refuses a list past it before a handler runs.
pub const TAG_QUOTA: usize = 50;

/// The kind of resource a `resourceARN` names, for the handful of Device Farm resource types
/// this emulator holds.
///
/// `TagResource$resourceARN` documents the types Device Farm tags — "PROJECT,
/// TESTGRID_PROJECT, RUN, NETWORK_PROFILE, INSTANCE_PROFILE, DEVICE_INSTANCE, SESSION,
/// DEVICE_POOL, DEVICE, and VPCE_CONFIGURATION" — and these are the ones this service mints
/// or publishes today. An ARN naming a Device Farm resource type that list does NOT carry
/// (an upload) addresses nothing a tagging call can reach, so it is refused on its form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaggableKind {
    /// A project, by the ARN the store keys its record under.
    Project,
    /// A network profile, by the ARN the store keys its record under.
    NetworkProfile,
    /// A device pool, by the ARN the store keys its record under.
    DevicePool,
    /// A device of the published fleet, by the ARN the fleet publishes it at.
    Device,
}

impl TaggableKind {
    /// The kind `resource_arn` names, by the resource type its ARN carries, or `None` for a
    /// value that is not a well-formed ARN of a taggable Device Farm resource type.
    fn of_arn(resource_arn: &str) -> Option<Self> {
        for (kind, resource_type) in [
            (Self::Project, PROJECT_RESOURCE_TYPE),
            (Self::NetworkProfile, NETWORK_PROFILE_RESOURCE_TYPE),
            (Self::DevicePool, DEVICE_POOL_RESOURCE_TYPE),
            (Self::Device, device_fleet::DEVICE_RESOURCE_TYPE),
        ] {
            if super::is_devicefarm_arn_of_type(resource_arn, resource_type) {
                return Some(kind);
            }
        }
        None
    }

    /// The resource type this kind's ARN carries, which is the token Device Farm names the
    /// resource by when it reports one missing ([`arn_not_found_message`]).
    fn resource_type(self) -> &'static str {
        match self {
            Self::Project => PROJECT_RESOURCE_TYPE,
            Self::NetworkProfile => NETWORK_PROFILE_RESOURCE_TYPE,
            Self::DevicePool => DEVICE_POOL_RESOURCE_TYPE,
            Self::Device => device_fleet::DEVICE_RESOURCE_TYPE,
        }
    }
}

/// Why a `resourceARN` a tagging request carried reaches no taggable resource, already
/// worded as the message the refusal carries.
///
/// The distinction is the client-visible one this service already draws for every
/// ARN-addressed operation: a value that is not a well-formed ARN of a resource type the
/// call can address is a bad ARGUMENT, which no later state can make good, while an ARN of
/// such a type naming no resource this account holds is a resource that is MISSING — which
/// creating it would make good. Each operation lifts these onto the error its own model
/// declares, so the wording lives here and the error variant stays with the operation.
#[derive(Debug, Clone)]
pub enum UntaggableResource {
    /// Not a well-formed ARN of a Device Farm resource type a tagging call addresses.
    /// `ArgumentException`, HTTP 400.
    InvalidArn(String),
    /// A well-formed ARN of a taggable type that names no resource this service holds.
    /// `NotFoundException`, HTTP 400.
    NotFound(String),
}

impl UntaggableResource {
    /// The sentence this refusal carries.
    pub fn message(&self) -> &str {
        match self {
            Self::InvalidArn(message) | Self::NotFound(message) => message,
        }
    }
}

/// The tag set `tags` adds up to: the value each key carries, with a repeated key holding
/// the LAST value the list gave it, because a key has exactly one value on a resource.
pub fn tag_set(tags: Vec<Tag>) -> BTreeMap<String, String> {
    tags.into_iter().map(|tag| (tag.key, tag.value)).collect()
}

/// `tags` as the `TagList` every operation that reports a resource's tags answers with, in
/// key order.
pub fn tag_list(tags: &BTreeMap<String, String>) -> Vec<Tag> {
    tags.iter()
        .map(|(key, value)| Tag {
            key: key.clone(),
            value: value.clone(),
        })
        .collect()
}

/// How many tags a resource already carrying `held` holds once `incoming` is applied: a tag
/// is identified by its key, so a key already held is REPLACED rather than added and is not
/// counted twice.
pub fn resulting_tag_count(
    held: &BTreeMap<String, String>,
    incoming: &BTreeMap<String, String>,
) -> usize {
    held.keys()
        .chain(incoming.keys())
        .collect::<BTreeSet<_>>()
        .len()
}

/// The sentence this service refuses a tag write that would take a resource past
/// [`TAG_QUOTA`] tags with.
///
/// The sentence states the rule the error shape itself documents — "The list of tags on the
/// repository is over the limit. The maximum number of tags that can be applied to a
/// repository is 50" (`smithy_query(query="shape",shape="TooManyTagsException")`) — with the
/// limit [`TAG_QUOTA`] names as its only variable part. That documentation names a
/// REPOSITORY, which Device Farm does not have: the sentence names the resource the request
/// addressed instead, because the rule the documentation states, and not its wording for
/// another service's resource, is what this error reports. Which resource the refusal is
/// about is reported in the modelled `resourceName`, from the request's own ARN, rather
/// than in the sentence.
pub fn too_many_tags_message() -> String {
    format!(
        "The list of tags on the resource is over the limit. The maximum number of tags that \
         can be applied to a resource is {TAG_QUOTA}."
    )
}

impl ComAmazonawsDevicefarmDevicefarm20150623State {
    /// The tags the resource `resource_arn` names carries, or why that ARN reaches no
    /// taggable resource.
    ///
    /// An ARN that resolves to a resource with no tags answers an EMPTY set: a resource
    /// carries no tags until one is written for it, which is a different answer from an ARN
    /// that names no resource at all.
    pub fn tags_of(
        &self,
        resource_arn: &str,
    ) -> Result<BTreeMap<String, String>, UntaggableResource> {
        self.taggable_resource(resource_arn)?;
        Ok(self.tags.get(resource_arn).cloned().unwrap_or_default())
    }

    /// Write `tags` onto the resource `resource_arn` names, MERGING them with the keys it
    /// already holds, and answer the resulting set.
    ///
    /// A key the resource already holds takes the request's value; every other key it holds
    /// is left exactly as it was.
    pub fn merge_tags(
        &mut self,
        resource_arn: &str,
        tags: BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, UntaggableResource> {
        self.taggable_resource(resource_arn)?;
        let held = self.tags.entry(resource_arn.to_string()).or_default();
        held.extend(tags);
        Ok(held.clone())
    }

    /// Remove the tags `keys` names from the resource `resource_arn` names, and answer the
    /// set it is left holding.
    ///
    /// Only the named keys leave: a key the request names that the resource does not carry
    /// removes nothing, and a key it carries that the request does not name stays.
    pub fn remove_tags(
        &mut self,
        resource_arn: &str,
        keys: &[String],
    ) -> Result<BTreeMap<String, String>, UntaggableResource> {
        self.taggable_resource(resource_arn)?;
        let Some(held) = self.tags.get_mut(resource_arn) else {
            return Ok(BTreeMap::new());
        };
        for key in keys {
            held.remove(key);
        }
        // A resource holding no tags and one no tag was ever written for answer alike, so
        // the emptied entry does not stay in the store.
        if held.is_empty() {
            self.tags.remove(resource_arn);
            return Ok(BTreeMap::new());
        }
        Ok(held.clone())
    }

    /// Release the tags of the resource `resource_arn` names, as the operation that deletes
    /// that resource does: "When a resource is deleted, the tags associated with that
    /// resource are also deleted" (`TagResource`'s own documentation).
    pub fn release_tags(&mut self, resource_arn: &str) {
        self.tags.remove(resource_arn);
    }

    /// Resolve `resource_arn` to the taggable resource it names, or to the refusal a tagging
    /// operation answers for it.
    ///
    /// A resource is addressed by the ARN this service published for it, so an ARN names one
    /// exactly when the store that holds that kind holds a resource under that ARN — the
    /// records for a project, a network profile and a device pool, and the published fleet
    /// for a device.
    fn taggable_resource(&self, resource_arn: &str) -> Result<(), UntaggableResource> {
        let Some(kind) = TaggableKind::of_arn(resource_arn) else {
            return Err(UntaggableResource::InvalidArn(invalid_arn_message(
                resource_arn,
            )));
        };
        let held = match kind {
            TaggableKind::Project => self.projects.contains_key(resource_arn),
            TaggableKind::NetworkProfile => self.network_profiles.contains_key(resource_arn),
            TaggableKind::DevicePool => self.device_pools.contains_key(resource_arn),
            TaggableKind::Device => device_fleet::fleet_device_of_arn(resource_arn).is_some(),
        };
        if held {
            return Ok(());
        }
        // A project is the one type Device Farm words differently, which is why the sentence
        // is chosen by resource type rather than written here.
        Err(UntaggableResource::NotFound(match kind {
            TaggableKind::Project => project_not_found_message(resource_arn),
            _ => arn_not_found_message(kind.resource_type(), resource_arn),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One submitted tag list and the set it adds up to: the case it names, the `Tags` a
    /// request carried, and the `(key, value)` pairs a read reports back.
    type TagSetRow<'s> = (&'s str, Vec<Tag>, Vec<(&'s str, &'s str)>);

    /// A tag with `key` and `value`.
    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            key: key.to_string(),
            value: value.to_string(),
        }
    }

    /// RULE: a tag key carries exactly one value on a resource, so a list that repeats a key
    /// collapses to that key's last value and the set reports back as one tag per key, in
    /// key order.
    #[test]
    fn a_repeated_tag_key_holds_one_value() {
        let rows: Vec<TagSetRow<'_>> = vec![
            ("no tags at all", Vec::new(), Vec::new()),
            (
                "two distinct keys, reported in key order",
                vec![tag("owner", "team"), tag("env", "prod")],
                vec![("env", "prod"), ("owner", "team")],
            ),
            (
                "one key twice: the last value wins",
                vec![tag("env", "dev"), tag("env", "prod")],
                vec![("env", "prod")],
            ),
            (
                "a key whose value is empty, which the value member admits",
                vec![tag("owner", "")],
                vec![("owner", "")],
            ),
        ];

        for (case, submitted, expected) in rows {
            let reported: Vec<(String, String)> = tag_list(&tag_set(submitted))
                .into_iter()
                .map(|tag| (tag.key, tag.value))
                .collect();
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: the tags a write leaves a resource holding are counted by KEY, so a key the
    /// resource already carries is replaced rather than added.
    #[test]
    fn the_resulting_tag_count_counts_each_key_once() {
        // (case, keys held, keys incoming, the count the write would leave)
        let rows: [(&str, &[&str], &[&str], usize); 5] = [
            ("nothing held, nothing written", &[], &[], 0),
            ("nothing held, two written", &[], &["a", "b"], 2),
            ("two held, nothing written", &["a", "b"], &[], 2),
            ("two held, one of them rewritten", &["a", "b"], &["b"], 2),
            (
                "two held, one rewritten and one new",
                &["a", "b"],
                &["b", "c"],
                3,
            ),
        ];

        for (case, held, incoming, expected) in rows {
            let held = tag_set(held.iter().map(|key| tag(key, "held")).collect());
            let incoming = tag_set(incoming.iter().map(|key| tag(key, "written")).collect());
            let counted = resulting_tag_count(&held, &incoming);
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected}, got {counted}"
            );
        }
    }
}
