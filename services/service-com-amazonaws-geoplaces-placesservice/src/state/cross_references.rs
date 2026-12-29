// SPDX-License-Identifier: CC0-1.0

//! The third-party suppliers' identifiers for a place: the place data the
//! `CrossReferences` additional feature asks for.
//!
//! "A reference to a third-party supplier's identifier for a place, enabling
//! correlation of places across external systems" (`CrossReference`), which names
//! "the name of the third-party data supplier" (`$Source`) and "the place
//! identifier assigned by the third-party supplier" (`$SourcePlaceId`) — both
//! `@required`, so a reference the data holds names both of them.
//!
//! A supplier reference is a property OF THE PLACE, the way its contacts and its
//! opening hours are: the same supplier identifies the same place whatever this
//! service was asked to find it by. Each record therefore carries its references on
//! its own row ([`PlaceRecord::cross_references`]), every operation whose own
//! `*AdditionalFeature` enum declares the value reports that one list, and a place
//! the place data names no supplier reference for reports none.

use super::*;

/// One supplier's reference to a place, as the record carries it.
#[derive(Debug, Clone)]
pub struct CrossReferenceRecord {
    /// `CrossReference$Source`: "the name of the third-party data supplier".
    pub source: String,
    /// `CrossReference$SourcePlaceId`: "the place identifier assigned by the
    /// third-party supplier" — the id as THAT supplier spells it, which is what
    /// makes the reference usable in the supplier's own system.
    pub source_place_id: String,
}

impl PlaceRecord {
    /// The supplier references the place data carries for this place, as
    /// `(source, source place id)` pairs.
    pub(super) fn with_cross_references(mut self, references: &[(&str, &str)]) -> Self {
        self.cross_references = references
            .iter()
            .map(|(source, source_place_id)| CrossReferenceRecord {
                source: (*source).to_string(),
                source_place_id: (*source_place_id).to_string(),
            })
            .collect();
        self
    }

    /// `CrossReferences`, or `None` where the place data names no supplier
    /// reference for this place.
    ///
    /// `SourceCategories` is "the list of place category identifiers this supplier
    /// reference relates to": a reference stands for THIS place, so what it
    /// relates to is what this place is categorized as, reported as the result's
    /// own `Categories` are ([`PlaceRecord::categories_modeled`]).
    pub fn cross_references_modeled(&self) -> Option<Vec<CrossReference>> {
        if self.cross_references.is_empty() {
            return None;
        }
        Some(
            self.cross_references
                .iter()
                .map(|reference| CrossReference {
                    source: reference.source.clone(),
                    source_place_id: reference.source_place_id.clone(),
                    source_categories: self.categories_modeled(),
                })
                .collect(),
        )
    }
}
