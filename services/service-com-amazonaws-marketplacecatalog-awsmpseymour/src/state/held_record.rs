// SPDX-License-Identifier: CC0-1.0

//! Which stored record a resource ARN names: the one place this service answers
//! that question, and the projections every surface addressed by such an ARN
//! reads off the record it answers.
//!
//! The sibling of this crate's other cross-operation decisions, each made in one
//! place — the ARN check ([`check_resource_arn`]), the page size ([`page_size`]),
//! the page token ([`page_offset`]), the sort attribute ([`sort_attribute`]) and
//! the `FilterList` rule ([`filter_predicates`]). A resource ARN carries a
//! resource KIND as well as an id, and for an entity that kind is its
//! `EntityType`, so deciding which record it names is one question with one
//! answer: resolve it here ([`ComAmazonawsMarketplacecatalogAwsmpseymourState::held_record`])
//! and read what the operation needs off the [`HeldRecord`] it hands back,
//! rather than walking the kinds again per projection.

use super::*;

/// The record this catalog holds for the resource a resource ARN named — one
/// variant per kind of resource this catalog records.
///
/// Carries the record itself rather than a copy of some field of it, so the
/// answer to "which record" is given once and every member an operation
/// reports is read off that one answer.
#[derive(Debug, Clone, Copy)]
pub enum HeldRecord<'a> {
    /// A catalog entity, held under the `EntityType` the ARN named.
    Entity(&'a EntityRecord),
    /// A change set.
    ChangeSet(&'a ChangeSetRecord),
    /// An assessment.
    Assessment(&'a AssessmentRecord),
}

impl<'a> HeldRecord<'a> {
    /// The ARN the record itself carries, which is what an operation reporting
    /// the resource reports — never the ARN the request was written with.
    pub fn arn(self) -> &'a str {
        match self {
            Self::Entity(held) => held.arn.as_str(),
            Self::ChangeSet(held) => held.arn.as_str(),
            Self::Assessment(held) => held.arn.as_str(),
        }
    }

    /// The tags the record carries: the one copy `StartChangeSet` wrote and
    /// `TagResource` updates, held as the SET [`merge_tags`] keeps — one value
    /// per key.
    pub fn tags(self) -> &'a [Tag] {
        match self {
            Self::Entity(held) => held.tags.as_slice(),
            Self::ChangeSet(held) => held.tags.as_slice(),
            Self::Assessment(held) => held.tags.as_slice(),
        }
    }
}

impl ComAmazonawsMarketplacecatalogAwsmpseymourState {
    /// The record this store holds for the resource a resource ARN named, or
    /// `None` when it holds no record of that resource.
    ///
    /// This is the one place this service decides which stored record a resource
    /// ARN names, so every surface addressed by one — the tag read, the tag
    /// write ([`Self::resource_tags_write`]) and the existence question
    /// ([`Self::holds_resource`]) — agrees on the question and reads the SAME
    /// record. An entity's ARN names its `EntityType` as well as its id, so a
    /// record whose type is not the one the ARN carries is NOT the resource that
    /// ARN names; each other kind is named by its id alone, since an id is
    /// minted with its kind's own prefix ([`Self::mint_change_set_id`],
    /// [`Self::mint_entity_id`], [`Self::mint_assessment_id`]) and so names a
    /// record of at most one kind.
    pub fn held_record(&self, resource: &CatalogResource) -> Option<HeldRecord<'_>> {
        match resource {
            CatalogResource::Entity { entity_type, id } => self
                .entities
                .get(id)
                .filter(|held| &held.entity_type == entity_type)
                .map(HeldRecord::Entity),
            CatalogResource::ChangeSet { id } => {
                self.change_sets.get(id).map(HeldRecord::ChangeSet)
            }
            CatalogResource::Assessment { id } => {
                self.assessments.get(id).map(HeldRecord::Assessment)
            }
        }
    }

    /// Whether this store holds the resource a resource ARN named — the
    /// existence question [`Self::held_record`] answers, asked of a caller that
    /// needs nothing off the record itself.
    pub fn holds_resource(&self, resource: &CatalogResource) -> bool {
        self.held_record(resource).is_some()
    }

    /// The tags of the record a resource ARN named, for writing — beside the
    /// instant the record reports as its last modification, so a tag write
    /// restamps the record it modifies ([`ResourceTagsWrite::store`]).
    ///
    /// WHICH record the ARN names is [`Self::held_record`]'s decision, asked
    /// here before anything is opened for writing, so a write reaches exactly
    /// the record a read of the same ARN reports; what is left below is only
    /// which map that record lives in and what, beyond its tags, writing them
    /// modifies.
    pub fn resource_tags_write(
        &mut self,
        resource: &CatalogResource,
    ) -> Option<ResourceTagsWrite<'_>> {
        if !self.holds_resource(resource) {
            return None;
        }
        let id = resource.id();
        match resource {
            CatalogResource::Entity { .. } => {
                self.entities.get_mut(id).map(|held| ResourceTagsWrite {
                    tags: &mut held.tags,
                    last_modified_date: Some(&mut held.last_modified_date),
                })
            }
            CatalogResource::ChangeSet { .. } => {
                self.change_sets.get_mut(id).map(|held| ResourceTagsWrite {
                    tags: &mut held.tags,
                    // A change set reports `StartTime` and `EndTime`, the
                    // instants of the run it is: it publishes no member saying
                    // when it was last modified, so tagging one moves no
                    // timestamp of it.
                    last_modified_date: None,
                })
            }
            CatalogResource::Assessment { .. } => {
                self.assessments.get_mut(id).map(|held| ResourceTagsWrite {
                    tags: &mut held.tags,
                    // An assessment reports `CreatedAt` and `ExpiresAt`, the
                    // instants of the evaluation it is: like a change set it
                    // publishes no last-modified member, so tagging one moves
                    // no timestamp of it.
                    last_modified_date: None,
                })
            }
        }
    }
}
