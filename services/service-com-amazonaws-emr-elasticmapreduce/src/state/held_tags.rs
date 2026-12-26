// SPDX-License-Identifier: CC0-1.0

//! What an Amazon EMR resource HOLDS for a submitted tag.
//!
//! One concern of this service's state, beside the bounds and the merge every tag call shares
//! ([`super::tag_sets`]): `Tag$Value` is "a user-defined value, which is optional in a tag"
//! (Smithy model) — optional in the REQUEST, which may leave the member out. What the resource
//! then carries is a pair all the same: Amazon EMR holds the value as the empty string, so
//! every tag a resource reports carries its `Value` member, and a client that reads a tag set,
//! changes one entry and writes it back submits exactly what it read.
//!
//! The reading is applied where a tag ENTERS this service's state — the `Tags` a create
//! carries and [`super::TagSetMut::store`], which is what every `AddTags`/`RemoveTags` writes
//! through — so every operation that reports a tagged resource (a cluster, a Studio, a
//! session, a notebook execution, a persistent application UI) reports the same pairs and no
//! reader fills the member in for itself.

use super::*;

/// The `Tag$Value` of a tag submitted without one: the empty string, which is what Amazon
/// EMR holds and reports for such a tag.
pub const ABSENT_TAG_VALUE: &str = "";

/// One submitted tag as the resource HOLDS it: its key as submitted, and its value as
/// submitted or [`ABSENT_TAG_VALUE`] where the request carried none.
#[must_use]
pub fn held_tag(tag: Tag) -> Tag {
    Tag {
        value: Some(tag.value.unwrap_or_else(|| ABSENT_TAG_VALUE.to_string())),
        ..tag
    }
}

/// A submitted tag list as the resource holds it — [`held_tag`] for each entry, in the order
/// the request listed them.
#[must_use]
pub fn held_tags(tags: Vec<Tag>) -> Vec<Tag> {
    tags.into_iter().map(held_tag).collect()
}

/// [`held_tags`] for a record that reports its `Tags` only when it carries some: a resource
/// created with no tag holds none, and one created with tags holds every pair.
#[must_use]
pub fn held_optional_tags(tags: Option<Vec<Tag>>) -> Option<Vec<Tag>> {
    tags.filter(|tags| !tags.is_empty()).map(held_tags)
}
