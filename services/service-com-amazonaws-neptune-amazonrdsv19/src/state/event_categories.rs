// SPDX-License-Identifier: CC0-1.0

//! The EVENT SOURCE TYPES this control plane publishes a category map for, and how it refuses
//! a source type it publishes none for.
//!
//! `DescribeEventCategories` answers out of the SHARED catalog of the one `rds` Query front
//! door (`service_common::rds_event_categories`), re-exported here rather than restated: this
//! service is one view of that door and the report answers every view of it from the same
//! table — the same source types, in the same order, each with the same category list — so no
//! view can publish rows, or an order, the others do not.

use crate::ops::types::EventCategoriesMap;

pub use ::service_common::rds_event_categories::{event_categories_of, EVENT_CATEGORIES};

/// The message this front door refuses a `SourceType` naming no event source type with.
///
/// The set of source types the door ACCEPTS is wider than the ones a category map is published
/// for, and the refusal names the whole of it, so it is the shared list
/// (`service_common::rds_event_source_types`) this sentence comes from — one set for every
/// view this one door serves.
pub fn invalid_event_source_type_message() -> String {
    ::service_common::rds_event_source_types::invalid_event_source_type_message()
}

/// One source type's categories as the modelled `EventCategoriesMap`: the source type the
/// categories belong to, and that type's categories in the order the catalog publishes them.
pub fn event_categories_to_shape(source_type: &str, categories: &[&str]) -> EventCategoriesMap {
    EventCategoriesMap {
        source_type: Some(source_type.to_string()),
        event_categories: Some(
            categories
                .iter()
                .map(|category| (*category).to_string())
                .collect(),
        ),
    }
}
