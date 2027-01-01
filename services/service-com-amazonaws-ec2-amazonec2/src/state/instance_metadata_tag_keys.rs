// SPDX-License-Identifier: CC0-1.0

//! Which tag keys an instance whose tags are readable from its METADATA may carry.
//!
//! "Set to `enabled` to allow access to instance tags from the instance metadata"
//! (`InstanceMetadataOptionsRequest$InstanceMetadataTags`): with that option on, each of the
//! instance's tag KEYS becomes a path the metadata service publishes the tag's value under, so
//! a key the metadata service could not publish is a tag such an instance cannot carry at all.
//! The keys it can publish are the ones the refusal below names — letters, numbers and the
//! punctuation a path segment carries — which is NARROWER than the tag key set every other
//! resource of the account takes: a key holding a space is accepted on a volume and refused on
//! such an instance.
//!
//! So the rule is about the PAIR — the instance's option and the key — rather than about either
//! alone: the same key is accepted on every other resource, and the same instance accepts every
//! key of the publishable set. The writers that put a tag onto an instance are what hold it
//! ([`crate::ops::create_tags`]); this module is the one place the question is answered, so a
//! key one writer refuses is not one another stores.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

/// `InstanceMetadataTagsState`'s `enabled`: the option's ON state, the one under which the
/// instance's tag keys are published as metadata paths
/// ([`tag_key_is_publishable_in_instance_metadata`]). The sibling of
/// [`METADATA_TAGS_DISABLED`], out of the same modelled catalog
/// (`crate::ops::types::INSTANCE_METADATA_TAGS_STATE_VALUES`).
pub const METADATA_TAGS_ENABLED: &str = "enabled";

/// Whether the instance `instance_id` publishes its tags in its instance metadata.
///
/// Read off the stored instance's own metadata options — the member
/// `DescribeInstances` reports as `InstanceMetadataOptionsResponse$InstanceMetadataTags` — so
/// the answer is the one a caller can read back, whether the option was set by the launch or by
/// a later `ModifyInstanceMetadataOptions`. An id that names no instance of this store
/// publishes nothing: it is not an instance at all, and the writer that asked resolves it its
/// own way.
pub fn instance_publishes_tags_in_metadata(
    store: &ComAmazonawsEc2Amazonec2State,
    instance_id: &str,
) -> bool {
    store
        .instances
        .get(instance_id)
        .is_some_and(|instance| instance.detail.instance_metadata_tags == METADATA_TAGS_ENABLED)
}

/// Every character beside the ASCII letters and digits a tag key of an instance that publishes
/// its tags in its metadata may carry — the set the refusal below names, which is the set that
/// service can publish as a path.
pub const PUBLISHABLE_TAG_KEY_PUNCTUATION: &str = "+-=._:@";

/// Whether `key` is a tag key the instance metadata service can publish: one made of ASCII
/// letters, digits and [`PUBLISHABLE_TAG_KEY_PUNCTUATION`].
///
/// The metadata service publishes a tag under a path named by its KEY, so a key carrying
/// anything that set does not hold — a space above all — is one it could not publish. An EMPTY
/// key is no key at all and is refused before this is asked
/// ([`crate::ops::create_tags`]).
pub fn tag_key_is_publishable_in_instance_metadata(key: &str) -> bool {
    key.chars().all(|character| {
        character.is_ascii_alphanumeric() || PUBLISHABLE_TAG_KEY_PUNCTUATION.contains(character)
    })
}

/// Refuse a tag whose key the instance it is being written onto could not publish in its
/// metadata: HTTP 400 `InvalidParameterValue`, in the sentence EC2 answers for that class.
///
/// The sentence states the key the REQUEST sent — bounded the way every refusal of this crate
/// that echoes a caller-chosen value bounds it ([`echoed_resource_id`]) — says which option of
/// which resource forbids it, and lists the characters such a key may carry, so a caller either
/// picks another key or turns the option off. It names no instance: the refusal is about the
/// REQUEST, which may have named several, and so is worded "one or more of the instances".
pub fn tag_key_not_publishable_in_instance_metadata<E>(key: &str) -> Scaffolded<E> {
    invalid_parameter_value(format!(
        "'{}' is not a valid tag key. One or more of the instances on the request is enabled \
         for Instance Metadata Tags option which can only use letters (a-z, A-Z), numbers \
         (0-9), and the following characters: '+', '-', '=', '.', '_', ':', '@'",
        echoed_resource_id(key),
    ))
}
