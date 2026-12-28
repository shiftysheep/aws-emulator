// SPDX-License-Identifier: CC0-1.0

//! What a search of an instance's QUEUES admits a stored queue by, and the page it answers
//! with.
//!
//! One concern, so one file. The criteria tree, the string leaf and the tag filter are read the
//! way every control-plane search of this service reads them ([`super::resource_search`]); what
//! is particular to the queue plane lives here: the fields a leaf condition names a queue by
//! ([`QUEUE_SEARCH_FIELDS`]), the queue-type leaf this criteria shape carries beside the string
//! one, and the page size a request that names none is answered with.

use crate::ops::types::{ControlPlaneTagFilter, Queue, QueueSearchCriteria, StringCondition};

use super::{
    criteria_admits_typed, tag_filter_admits, InstanceRecord, QueueRecord, SearchCriteria,
    SearchableFields,
};

/// The `FieldName` values a queue-search condition is compared against, from the model's own
/// note on the criteria's leaf (`smithy_query(query="shape",shape="QueueSearchCriteria")` ->
/// `StringCondition` "The currently supported values for FieldName are name, description, and
/// resourceID."), paired here with the record member each one reads
/// ([`QueueRecord::searchable_fields`]).
pub const QUEUE_SEARCH_FIELDS: [&str; 3] = ["name", "description", "resourceID"];

/// The page size `SearchQueues` reports when the caller sends no `MaxResults`: its page-size
/// member documents no default
/// (`smithy_query(query="doc",shape="SearchQueuesRequest",member="MaxResults")` -> "The maximum
/// number of results to return per page."), so the modelled maximum of the shape it targets
/// (`MaxResult500`, range 1..500) stands in, for the reason
/// [`super::LIST_INSTANCES_DEFAULT_PAGE_SIZE`] gives: an unpaginated caller sees as much as one
/// page can legally hold.
pub const SEARCH_QUEUES_DEFAULT_PAGE_SIZE: usize = 500;

/// The criteria `SearchQueues` narrows by, read as [`super::resource_search`] reads every
/// control-plane search criteria of this service. Beside the string leaf every criteria shape
/// carries, this one carries a leaf naming the queue TYPE a match has to be of.
impl SearchCriteria for QueueSearchCriteria {
    fn and_conditions(&self) -> &[Self] {
        self.and_conditions.as_deref().unwrap_or_default()
    }

    fn or_conditions(&self) -> &[Self] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn string_condition(&self) -> Option<&StringCondition> {
        self.string_condition.as_ref()
    }

    fn type_condition(&self) -> Option<&str> {
        self.queue_type_condition.as_deref()
    }
}

impl QueueRecord {
    /// The fields a search condition names this queue by ([`QUEUE_SEARCH_FIELDS`]), each paired
    /// with the value this record holds for it: its name, its description where it has one, and
    /// its own identifier.
    #[must_use]
    pub fn searchable_fields(&self) -> [(&str, Option<&str>); 3] {
        [
            (QUEUE_SEARCH_FIELDS[0], Some(self.name.as_str())),
            (QUEUE_SEARCH_FIELDS[1], self.description.as_deref()),
            (QUEUE_SEARCH_FIELDS[2], Some(self.id.as_str())),
        ]
    }

    /// The modelled `Queue` a SEARCH reports this record as.
    ///
    /// `QueueSearchSummaryList` is a list of `Queue`, the same shape a read of one reports, but
    /// the search projects a different set of its members than the read does — which is a
    /// property of the projection rather than of the record, so it is stated here, once, beside
    /// the search that uses it (as [`super::tags_out`] and [`super::tags_present`] are for the
    /// tag member of a read):
    ///
    /// * both outbound configurations are reported WHATEVER the queue carries, so a queue
    ///   configured with neither reports two empty objects rather than two missing keys — the
    ///   same present-and-empty answer a queue read gives for its tag map;
    /// * no modification stamp is reported at all: `LastModifiedTime` and `LastModifiedRegion`
    ///   are members of the READ of a queue, and a search result carries neither key.
    #[must_use]
    pub fn to_searched_queue(&self) -> Queue {
        Queue {
            outbound_caller_config: Some(
                self.outbound_caller_config.clone().unwrap_or_default(),
            ),
            outbound_email_config: Some(self.outbound_email_config.clone().unwrap_or_default()),
            last_modified_time: None,
            last_modified_region: None,
            ..self.to_queue()
        }
    }
}

impl InstanceRecord {
    /// Every queue of this instance the search `criteria` and `tag_filter` admit, each paired
    /// with the identifier a page of them is cut on and projected as the shape a search reports
    /// ([`QueueRecord::to_searched_queue`]).
    ///
    /// A pure read of the store: the page a search answers with is cut out of this by
    /// [`super::paginate`] once the guard is released, and the count it reports is how many
    /// entries this hands back. Criteria the request leaves out narrow nothing, so a search
    /// carrying neither reports every queue the instance holds — in ascending identifier order,
    /// the order the records are kept in and the key a page cursor names.
    #[must_use]
    pub fn searched_queues(
        &self,
        criteria: Option<&QueueSearchCriteria>,
        tag_filter: Option<&ControlPlaneTagFilter>,
    ) -> Vec<(String, Queue)> {
        self.queues
            .values()
            .filter(|record| {
                let fields = record.searchable_fields();
                let fields: SearchableFields<'_> = &fields;
                criteria.is_none_or(|criteria| {
                    criteria_admits_typed(criteria, fields, Some(record.queue_type.as_str()))
                }) && tag_filter.is_none_or(|filter| tag_filter_admits(filter, &record.tags))
            })
            .map(|record| (record.id.clone(), record.to_searched_queue()))
            .collect()
    }
}
