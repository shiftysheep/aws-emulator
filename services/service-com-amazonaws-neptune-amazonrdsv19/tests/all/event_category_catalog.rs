// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeEventCategories`, the published map of event source types
//! and the categories each of them emits events in.
//!
//! THE RULE: an unfiltered read publishes one map per source type this front door publishes
//! categories for, in the catalogue's own order and each with that type's categories in their
//! own order (`state::EVENT_CATEGORIES`, the table every view of this one door answers from);
//! `SourceType` selects the map of one of them, and a value naming a source type no map is
//! published for is refused in the sentence that names the types the door accepts. `Filters`,
//! which the model states is "not currently supported", is a parameter the API accepts and does
//! not apply, so a request carrying one is answered with the same report as the request without
//! one.
//!
//! The rules are asserted over a TABLE spanning what they generalises over: every published
//! source type, a type named in another case, types the refusal names but no map is published
//! for, and a value that names no source type at all.
//!
//! Every test drives the service over its real wire protocol (awsQuery form bodies in, XML
//! out) through the wire harness this test target shares (`db_cluster_lifecycle::Neptune`).

use service_com_amazonaws_neptune_amazonrdsv19::state;

use crate::db_cluster_lifecycle::{Neptune, Reply};

/// The operation under test.
const ACTION: &str = "DescribeEventCategories";

/// The `<Code>` a request this service refuses outside its modelled errors carries.
const VALIDATION_CODE: &str = "ValidationException";

/// One map of the report: the source type and its categories, in the order the body lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Map {
    source_type: String,
    categories: Vec<String>,
}

/// Every map of the report, in the order the body lists them.
fn maps(reply: &Reply) -> Vec<Map> {
    let document =
        roxmltree::Document::parse(&reply.body).expect("the service answers a well-formed body");
    let Some(list) = document
        .descendants()
        .find(|node| node.has_tag_name("EventCategoriesMapList"))
    else {
        return Vec::new();
    };
    list.children()
        .filter(|node| node.is_element())
        .map(|entry| Map {
            source_type: entry
                .children()
                .find(|child| child.has_tag_name("SourceType"))
                .map(|child| child.text().unwrap_or_default().to_string())
                .unwrap_or_default(),
            categories: entry
                .children()
                .find(|child| child.has_tag_name("EventCategories"))
                .map(|categories| {
                    categories
                        .children()
                        .filter(|child| child.is_element())
                        .map(|child| child.text().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

/// The whole published catalogue, as the report must carry it.
fn published() -> Vec<Map> {
    state::EVENT_CATEGORIES
        .iter()
        .map(|(source_type, categories)| Map {
            source_type: (*source_type).to_string(),
            categories: categories
                .iter()
                .map(|category| (*category).to_string())
                .collect(),
        })
        .collect()
}

/// The report, or a panic naming the case when the service did not serve it.
async fn report(neptune: &Neptune, case: &str, params: &[(&str, &str)]) -> Reply {
    let reply = neptune.call(ACTION, params).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected the report to be served, got {} with body {}",
        reply.status, reply.body
    );
    reply
}

#[tokio::test]
async fn an_unfiltered_read_publishes_every_source_type_in_the_catalogues_order() {
    // One map per source type this door publishes categories for, in the catalogue's own order,
    // each with that type's categories in theirs — the sequences are the published ones, not
    // sorts of them.
    let neptune = Neptune::new();
    let listed = report(&neptune, "the whole report", &[]).await;
    let expected = published();
    let actual = maps(&listed);
    assert_eq!(
        actual, expected,
        "case \"the whole report\": expected the published catalogue in its own order, got {}",
        listed.body
    );
    // The types a client builds a subscription for include the ones the door has grown beyond
    // any one model's `SourceType` enum: the report is what publishes them, so a client can
    // discover each one's categories.
    for source_type in ["db-cluster", "db-cluster-group", "db-cluster-group-snapshot"] {
        assert!(
            actual
                .iter()
                .any(|map| map.source_type == source_type && !map.categories.is_empty()),
            "case {source_type:?}: the report publishes this source type with its categories, \
             got {}",
            listed.body
        );
    }
}

#[tokio::test]
async fn a_source_type_selects_its_own_map() {
    // "if specified, for a specified source type": every published type selects exactly its own
    // map, with the categories the catalogue publishes for it.
    let neptune = Neptune::new();
    for entry in published() {
        let listed = report(
            &neptune,
            &entry.source_type,
            &[("SourceType", entry.source_type.as_str())],
        )
        .await;
        assert_eq!(
            maps(&listed),
            vec![entry.clone()],
            "case {:?}: expected this type's own map alone, got {}",
            entry.source_type,
            listed.body
        );
    }
}

#[tokio::test]
async fn a_source_type_no_map_is_published_for_is_refused() {
    // The set of source types the door ACCEPTS is wider than the ones a map is published for,
    // and the refusal names the whole of it — including the types it accepts and still reports
    // nothing for. A type written in another case names no published type either: the published
    // values are lowercase and this report matches them exactly.
    let neptune = Neptune::new();
    let expected = state::invalid_event_source_type_message();
    for named in ["data-group", "branch", "DB-CLUSTER", "db-shard", "not-a-source-type"] {
        let refused = neptune.call(ACTION, &[("SourceType", named)]).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, VALIDATION_CODE),
            "case {named:?}: a source type no map is published for is refused, got {} with {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {named:?}: expected {expected:?}, got {}",
            refused.body
        );
    }
}

#[tokio::test]
async fn a_filters_member_is_accepted_and_not_applied() {
    // `Filters`: "This parameter is not currently supported." This operation declares no error
    // at all, so a filter is a parameter the API accepts and does not apply: the report is the
    // same one the request without it is answered with, and `SourceType` alone narrows it.
    let neptune = Neptune::new();
    let whole = published();
    for (case, params) in [
        (
            "a filter alone",
            vec![
                ("Filters.Filter.1.Name", "source-type"),
                ("Filters.Filter.1.Values.Value.1", "db-cluster"),
            ],
        ),
        (
            "a filter naming nothing this API publishes",
            vec![
                ("Filters.Filter.1.Name", "not-a-filter-at-all"),
                ("Filters.Filter.1.Values.Value.1", "anything"),
            ],
        ),
    ] {
        let listed = report(&neptune, case, &params).await;
        assert_eq!(
            maps(&listed),
            whole,
            "case {case:?}: a filter changes nothing about the report, got {}",
            listed.body
        );
    }

    // Crossed with a `SourceType`, the source type is what narrows the report.
    let listed = report(
        &neptune,
        "a filter beside a source type",
        &[
            ("SourceType", "db-cluster"),
            ("Filters.Filter.1.Name", "source-type"),
            ("Filters.Filter.1.Values.Value.1", "db-instance"),
        ],
    )
    .await;
    let expected: Vec<Map> = whole
        .into_iter()
        .filter(|map| map.source_type == "db-cluster")
        .collect();
    assert_eq!(
        maps(&listed),
        expected,
        "case \"a filter beside a source type\": the source type narrows the report, got {}",
        listed.body
    );
}

#[tokio::test]
async fn the_report_changes_nothing_a_later_caller_sees() {
    // A published catalogue read is reporting, not mutating: the same read answers the same
    // bytes however often it is made, and a selection of one type leaves the whole report
    // unchanged.
    let neptune = Neptune::new();
    let first = report(&neptune, "the first read", &[]).await;
    let _selected = report(
        &neptune,
        "a selection in between",
        &[("SourceType", "db-instance")],
    )
    .await;
    let again = report(&neptune, "the read again", &[]).await;
    assert_eq!(
        maps(&again),
        maps(&first),
        "the report is unchanged by reading it, got {} then {}",
        first.body,
        again.body
    );
}
