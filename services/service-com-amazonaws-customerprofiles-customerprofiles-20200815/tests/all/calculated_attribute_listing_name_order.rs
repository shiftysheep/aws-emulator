// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `ListCalculatedAttributeDefinitions` reports when the caller
//! names NO page size, pinned along the one dimension the definitions' NAME ORDER varies in.
//!
//! The rule under test: a paginated read whose `MaxResults` documents no default withholds
//! nothing from a caller that named none, so one request answers every definition the domain
//! holds — the ones the service provides in every domain beside every one a caller created —
//! in `CalculatedAttributeName` order and with no `NextToken`, whatever position a caller's
//! own name takes in that order. Where a definition's name happens to sort is a property of
//! the name, so it can never decide whether the definition is reported: a caller that lists
//! its definitions back finds the one it just created whether that name sorts before the
//! names the service provides, between them, or after all of them.
//!
//! `tests/all/calculated_attribute_definitions.rs` pins the same rule across the COUNT of
//! definitions a domain holds and pins the page a caller that DOES name a size is answered;
//! this suite varies the sort position instead, which is what a per-page cut would otherwise
//! hide, and walks the explicit page sizes across that same boundary.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing is this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`, and the create/list helpers are the ones the
//! definition suite already states.

use serde_json::Value;

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::standard_calculated_attribute_names;

use crate::calculated_attribute_definitions::{
    create, create_domain_with_object_type, definition, item_names, list, walk_pages,
};
use crate::domain_profile_lifecycle::Emulator;

/// The caller-created names each row stores, spanning where a name can land relative to the
/// block of names the SERVICE provides (every one of which begins with `_`): before it, inside
/// it, straight after it, last of all, and on both sides at once. Every name matches the
/// modelled `CalculatedAttributeName` pattern `^[a-zA-Z_][a-zA-Z_0-9-]*$`
/// (`smithy_query(query="shape",shape="typeName")`).
const NAME_ORDER_ROWS: [(&str, &[&str]); 5] = [
    (
        "a name that sorts before every name the service provides",
        &["Aggregate_spend"],
    ),
    (
        "a name that sorts between the names the service provides",
        &["_case_custom_total"],
    ),
    (
        "a lowercase name, which sorts after every name the service provides",
        &["spend_total"],
    ),
    ("a name that sorts last of all", &["zzz_last_touch"]),
    (
        "names on both sides of the block the service provides",
        &[
            "Aggregate_spend",
            "_case_custom_total",
            "spend_total",
            "zzz_last_touch",
        ],
    ),
];

/// The names a domain holds once `created` has been created in it: the service's own set
/// beside the caller's, in the `CalculatedAttributeName` order the listing reports.
fn held_names(created: &[&str]) -> Vec<String> {
    let mut held: Vec<String> = standard_calculated_attribute_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    held.extend(created.iter().map(|name| (*name).to_string()));
    held.sort();
    held
}

/// Create every name of a row in `domain`, asserting each create succeeded.
async fn create_each(emulator: &Emulator, case: &str, domain: &str, names: &[&str]) {
    for name in names {
        let (status, created) = create(emulator, domain, name, definition("SUM")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create of {name:?} to succeed, got {status} {created:?}"
        );
    }
}

/// RULE: a listing that names no page size reports every definition the domain holds, in
/// `CalculatedAttributeName` order and with no `NextToken`, whatever position the caller's own
/// names take in that order.
#[tokio::test]
async fn a_listing_with_no_page_size_reports_a_definition_wherever_its_name_sorts() {
    for (index, (case, created)) in NAME_ORDER_ROWS.into_iter().enumerate() {
        let emulator = Emulator::new();
        let domain = format!("sortdom{index}");
        create_domain_with_object_type(&emulator, &domain, 30).await;
        create_each(&emulator, case, &domain, created).await;

        let (status, body) = list(&emulator, &domain, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to answer 200, got {status} {body:?}"
        );

        let reported = item_names(&body);
        assert_eq!(
            reported,
            held_names(created),
            "case {case:?}: expected every definition the domain holds in one page, got \
             {reported:?}"
        );
        for name in created {
            assert_eq!(
                reported.iter().filter(|held| held.as_str() == *name).count(),
                1,
                "case {case:?}: expected exactly one definition named {name:?}, got {reported:?}"
            );
        }
        assert!(
            body.get("NextToken").is_none_or(Value::is_null),
            "case {case:?}: a page that withheld nothing hands back no NextToken, got {:?}",
            body.get("NextToken")
        );
    }
}

/// RULE (the same order, walked a page at a time): a caller that DOES name a page size is
/// answered at most that many definitions and the `NextToken` the rest resumes at, and walking
/// from there reports every definition the domain holds exactly once in
/// `CalculatedAttributeName` order — including the caller's own names that sort after the whole
/// block the service provides, which is where a cursor that did not resume across that boundary
/// would lose them.
///
/// The walk itself is the definition suite's own
/// ([`walk_pages`](crate::calculated_attribute_definitions::walk_pages)), so this suite and the
/// one that pages a domain of caller names sorting BEFORE the service block cannot drift apart
/// in what they demand of a page.
#[tokio::test]
async fn paging_walks_the_caller_names_on_both_sides_of_the_service_block() {
    let emulator = Emulator::new();
    let domain = "sortpagedom";
    create_domain_with_object_type(&emulator, domain, 30).await;

    // The row that holds names on both sides of the service-provided block, so every page
    // boundary below falls somewhere in that one order.
    let created: &[&str] = NAME_ORDER_ROWS
        .last()
        .expect("the row table is not empty")
        .1;
    create_each(&emulator, "both sides, paged", domain, created).await;
    let held = held_names(created);

    // `MaxResults` is modelled `maxSize100`, range 1..100
    // (`smithy_query(query="operation",operation="ListCalculatedAttributeDefinitions")`), so the
    // sizes below are its minimum, two that cut the order in different places, and its maximum,
    // which the whole set fits in.
    for page_size in [1usize, 3, 7, 100] {
        let case = format!("page size {page_size}");
        let seen = walk_pages(&emulator, domain, &case, page_size, held.len()).await;
        assert_eq!(
            seen, held,
            "case {case:?}: expected every definition exactly once, in name order, got {seen:?}"
        );
    }
}
