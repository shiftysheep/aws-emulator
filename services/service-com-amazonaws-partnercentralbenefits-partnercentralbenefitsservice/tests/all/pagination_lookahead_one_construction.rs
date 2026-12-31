// SPDX-License-Identifier: CC0-1.0

//! The single construction of the page-and-cursor lookahead, driven end to end over the
//! wire through one operation per former hand-rolled copy.
//!
//! The rule under test: a `@paginated` listing of this service reports at most the page
//! size the request asked for, takes exactly ONE matching record past the page to decide
//! whether a further page exists, issues its `NextToken` for that extra record and reports
//! that record on the NEXT page rather than this one — so a page carrying a `NextToken` is
//! full, a page holding the last matching record carries none, and paging reports every
//! matching record exactly once. Every listing computes that step in the one place
//! (`state::page_with_cursor`), beside the page size, the cursor encoding and the resume
//! position it already shared, so none of the three can drift from the others.
//!
//! The table spans what the rule generalises over: all three listings that used to compute
//! the lookahead inline (`ListBenefits`, `ListBenefitApplications`,
//! `ListBenefitAllocations`), every seeded catalog, an unfiltered and a filtered walk of
//! each (so the lookahead is shown to count MATCHING records, not stored ones), and page
//! sizes spanning the modelled `MaxResults` range `1..100`
//! (`smithy_query(query="operation",operation="ListBenefits")`): the smallest, two more,
//! the exact size of the listing, and the published maximum.
//!
//! The second rule under test is the page BOUND that step pages with: the maximum of the
//! modelled `MaxResults` range is the ceiling of a page AND the size a request that names
//! no `MaxResults` is served, on EVERY listing of this service — the same three — while a
//! `MaxResults` outside that range is refused naming the member it is stated on. Its table
//! spans every listing, every seeded catalog and the modelled range's own edges: each
//! published bound and one past each. The size an absent `MaxResults` is served is pinned
//! on a collection grown one record PAST the bound, where a page reports the bound rather
//! than the collection.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::SEEDED_CATALOGS;

use crate::benefit_application_lifecycle::{error_code, text, Harness, CATALOG};
use crate::service_error_rules::{clause, message_of, one};

/// The largest `MaxResults` the model admits (`range(min: 1, max: 100)`).
const MAX_RESULTS_CEILING: usize = 100;

/// The smallest `MaxResults` the model admits (`range(min: 1, max: 100)`).
const MAX_RESULTS_FLOOR: usize = 1;

/// The PATH a refusal of the page-size member names it by: the input member in lowerCamel,
/// the spelling the centralized walk reports for an input member (pinned, for this member's
/// modelled `range`, in `tests/all/validation_error_body.rs`).
const MAX_RESULTS_PATH: &str = "maxResults";

/// What a pagination token holds apart from the record id it names: the catalog it was
/// issued for, ahead of the record id, so a cursor of one catalog's listing cannot resume
/// another's.
const CURSOR_SEPARATOR: char = ':';

/// One `@paginated` listing, as the rule covers it: the three differ only in the collection
/// they page and the output member their page arrives in.
struct Listing {
    /// The `X-Amz-Target` operation name.
    operation: &'static str,
    /// The output member carrying the page's summaries.
    summaries: &'static str,
}

/// Every listing that used to compute the lookahead for itself.
const LISTINGS: [Listing; 3] = [
    Listing {
        operation: "ListBenefits",
        summaries: "BenefitSummaries",
    },
    Listing {
        operation: "ListBenefitApplications",
        summaries: "BenefitApplicationSummaries",
    },
    Listing {
        operation: "ListBenefitAllocations",
        summaries: "BenefitAllocationSummaries",
    },
];

/// One page of `listing`, which must answer 200: the ids it reported, and its `NextToken`.
async fn page_of(
    harness: &Harness,
    case: &str,
    listing: &Listing,
    body: &Value,
) -> (Vec<String>, Option<String>) {
    let out = harness.ok(case, listing.operation, body).await;
    let ids = out[listing.summaries]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a {} list, got {out:?}",
                listing.summaries
            )
        })
        .iter()
        .map(|summary| summary["Id"].as_str().unwrap_or("<no Id>").to_string())
        .collect();
    (ids, out["NextToken"].as_str().map(str::to_string))
}

/// The record id a `NextToken` names, so a row can assert WHICH record the cursor was
/// issued for. The token is the hex of the catalog, the separator and the record id.
fn cursor_id(case: &str, token: &str) -> String {
    assert!(
        token.len().is_multiple_of(2),
        "case {case:?}: a cursor is hex-encoded, so it holds an even number of characters, \
         got {token:?}"
    );
    let bytes: Vec<u8> = (0..token.len())
        .step_by(2)
        .map(|at| {
            u8::from_str_radix(&token[at..at + 2], 16)
                .unwrap_or_else(|error| panic!("case {case:?}: {token:?} is not hex: {error}"))
        })
        .collect();
    let decoded = String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: {token:?} is not text: {error}"));
    decoded
        .split_once(CURSOR_SEPARATOR)
        .unwrap_or_else(|| panic!("case {case:?}: the cursor names no record: {decoded:?}"))
        .1
        .to_string()
}

/// A harness whose every seeded catalog also holds benefit applications, so all three
/// listings hold more records than the smallest page size and a lookahead happens.
async fn harness_with_applications() -> Harness {
    let harness = Harness::new();
    for catalog in SEEDED_CATALOGS {
        let benefit = harness.active_benefit_of(catalog).await;
        let benefit_id = text(catalog, &benefit, "Id");
        for index in 0..4 {
            harness
                .create(
                    catalog,
                    &json!({
                        "Catalog": catalog,
                        "ClientToken": format!("tok-lookahead-{catalog}-{index}"),
                        "BenefitIdentifier": benefit_id,
                        "Name": format!("lookahead-{index}"),
                    }),
                )
                .await;
        }
    }
    harness
}

/// The requests one listing of `catalog` is walked with, each with the number of records it
/// must hold for the row to say anything: unfiltered — where the lookahead must actually
/// happen, so at least two — and narrowed to the `Status` of its own first record (read back
/// from the service, so the row filters on a value this listing really holds rather than a
/// written-in one), which may select a single record and then must carry no cursor at all.
async fn walks(
    harness: &Harness,
    listing: &Listing,
    catalog: &str,
) -> Vec<(String, Value, usize)> {
    let case = format!("{} in {catalog}, unfiltered", listing.operation);
    let out = harness
        .ok(&case, listing.operation, &json!({ "Catalog": catalog }))
        .await;
    let first_status = out[listing.summaries]
        .as_array()
        .and_then(|summaries| summaries.first())
        .map(|summary| text(&case, summary, "Status"))
        .unwrap_or_else(|| panic!("case {case:?}: the listing must report at least one record"));
    vec![
        (case, json!({ "Catalog": catalog }), 2),
        (
            format!(
                "{} in {catalog}, narrowed to Status {first_status}",
                listing.operation
            ),
            json!({ "Catalog": catalog, "Status": [first_status] }),
            1,
        ),
    ]
}

/// Every listing pages through the one lookahead: each page holds exactly the records that
/// remain up to the page size, its `NextToken` is issued for the next matching record and
/// absent once none remains, and the walk reports every matching record exactly once.
#[tokio::test]
async fn every_listing_pages_through_the_one_lookahead() {
    let harness = harness_with_applications().await;

    for listing in &LISTINGS {
        for catalog in SEEDED_CATALOGS {
            for (walk, filter, least) in walks(&harness, listing, catalog).await {
                let (whole, token) = page_of(&harness, &walk, listing, &filter).await;
                assert!(
                    whole.len() >= least,
                    "case {walk:?}: the walk must hold at least {least} records for the rule to \
                     say anything, got {whole:?}"
                );
                assert!(
                    whole.len() < MAX_RESULTS_CEILING,
                    "case {walk:?}: this walk must fit inside one default page, got {} records",
                    whole.len()
                );
                assert_eq!(
                    token, None,
                    "case {walk:?}: a page holding every matching record carries no NextToken"
                );

                // The smallest page the model admits, two more, the exact size of the walk
                // (where the lookahead finds nothing past the page) and the published
                // maximum.
                let sizes = [1usize, 2, 3, whole.len(), MAX_RESULTS_CEILING];
                for page_size in sizes {
                    let case = format!("{walk}, MaxResults {page_size}");
                    let mut reported: Vec<String> = Vec::new();
                    let mut cursor: Option<String> = None;
                    let mut pages = 0usize;
                    loop {
                        let mut body = filter.clone();
                        body["MaxResults"] = json!(page_size);
                        if let Some(cursor) = &cursor {
                            body["NextToken"] = json!(cursor);
                        }
                        let (ids, next) = page_of(&harness, &case, listing, &body).await;

                        let remaining = whole.len() - reported.len();
                        assert_eq!(
                            ids.len(),
                            remaining.min(page_size),
                            "case {case:?}: with {remaining} matching records left a page reports \
                             exactly {} of them, got {ids:?}",
                            remaining.min(page_size)
                        );
                        assert_eq!(
                            next.is_some(),
                            remaining > page_size,
                            "case {case:?}: a NextToken is carried exactly when records remain \
                             past this page ({remaining} left, reported {ids:?}), got {next:?}"
                        );
                        if let Some(next) = &next {
                            assert_eq!(
                                cursor_id(&case, next),
                                whole[reported.len() + ids.len()],
                                "case {case:?}: the cursor must name the next matching record, \
                                 not one this page already reported ({ids:?})"
                            );
                        }

                        reported.extend(ids);
                        cursor = next;
                        pages += 1;
                        assert!(
                            pages <= whole.len() + 1,
                            "case {case:?}: paging did not terminate after {pages} pages, \
                             reported {reported:?}"
                        );
                        if cursor.is_none() {
                            break;
                        }
                    }

                    assert_eq!(
                        reported, whole,
                        "case {case:?}: paging must report every matching record exactly once, in \
                         the unpaged order, got {reported:?}"
                    );
                    let distinct: BTreeSet<&String> = reported.iter().collect();
                    assert_eq!(
                        distinct.len(),
                        reported.len(),
                        "case {case:?}: the record a cursor was issued for is reported once, on \
                         the page that follows, got {reported:?}"
                    );
                    assert_eq!(
                        pages,
                        whole.len().div_ceil(page_size),
                        "case {case:?}: {} records at {page_size} per page is {} pages, got \
                         {pages}",
                        whole.len(),
                        whole.len().div_ceil(page_size)
                    );
                }
            }
        }
    }
}

/// Every listing is bounded by the one page size: the modelled maximum is both the ceiling
/// of a page and the size a request naming no `MaxResults` is served, each published bound
/// of the modelled range is served, and one past either bound is refused naming the member
/// the bound is stated on.
///
/// Rows: every listing of this service, every seeded catalog, and the modelled `MaxResults`
/// range's own edges — its floor, its ceiling, a request naming none, and one outside each
/// end.
#[tokio::test]
async fn the_one_page_bound_governs_every_listing() {
    let harness = harness_with_applications().await;

    for listing in &LISTINGS {
        for catalog in SEEDED_CATALOGS {
            let defaulted_case = format!("{} in {catalog}, no MaxResults", listing.operation);
            let (defaulted, defaulted_token) = page_of(
                &harness,
                &defaulted_case,
                listing,
                &json!({ "Catalog": catalog }),
            )
            .await;
            assert!(
                !defaulted.is_empty() && defaulted.len() <= MAX_RESULTS_CEILING,
                "case {defaulted_case:?}: a page reports at most the modelled maximum of \
                 {MAX_RESULTS_CEILING} records, got {defaulted:?}"
            );

            // The size a request that names no page size is served IS the modelled maximum:
            // the two requests report the same page and the same cursor.
            let ceiling_case = format!(
                "{} in {catalog}, MaxResults {MAX_RESULTS_CEILING}",
                listing.operation
            );
            let (at_ceiling, ceiling_token) = page_of(
                &harness,
                &ceiling_case,
                listing,
                &json!({ "Catalog": catalog, "MaxResults": MAX_RESULTS_CEILING }),
            )
            .await;
            assert_eq!(
                at_ceiling, defaulted,
                "case {ceiling_case:?}: the modelled maximum is the size a request naming no \
                 MaxResults is served, which reported {defaulted:?}, got {at_ceiling:?}"
            );
            assert_eq!(
                ceiling_token, defaulted_token,
                "case {ceiling_case:?}: the cursor must not differ from the one the same page \
                 carried without a MaxResults ({defaulted_token:?}), got {ceiling_token:?}"
            );

            // Each published bound of the range is served, and the page holds what remains
            // up to the size it asked for.
            for max_results in [MAX_RESULTS_FLOOR, MAX_RESULTS_CEILING] {
                let case = format!(
                    "{} in {catalog}, MaxResults {max_results}, a published bound",
                    listing.operation
                );
                let (page, _) = page_of(
                    &harness,
                    &case,
                    listing,
                    &json!({ "Catalog": catalog, "MaxResults": max_results }),
                )
                .await;
                let expected = defaulted.len().min(max_results);
                assert_eq!(
                    page.len(),
                    expected,
                    "case {case:?}: a page reports {expected} of the {} matching records, got \
                     {page:?}",
                    defaulted.len()
                );
            }

            // One past either bound is outside the modelled range, so it is refused rather
            // than clamped — and the refusal names the member the bound is stated on.
            let outside = [
                (
                    MAX_RESULTS_FLOOR - 1,
                    format!(
                        "Member must have value greater than or equal to {MAX_RESULTS_FLOOR}"
                    ),
                ),
                (
                    MAX_RESULTS_CEILING + 1,
                    format!("Member must have value less than or equal to {MAX_RESULTS_CEILING}"),
                ),
            ];
            for (max_results, requirement) in outside {
                let case = format!(
                    "{} in {catalog}, MaxResults {max_results}, outside the modelled range",
                    listing.operation
                );
                let (status, out) = harness
                    .call(
                        listing.operation,
                        &json!({ "Catalog": catalog, "MaxResults": max_results }),
                    )
                    .await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400, got {status} with {out:?}"
                );
                assert_eq!(
                    error_code(&out),
                    "ValidationException",
                    "case {case:?}: expected ValidationException, got {out:?}"
                );
                assert_eq!(
                    message_of(&out),
                    Some(one(&clause(MAX_RESULTS_PATH, &requirement))),
                    "case {case:?}: expected the envelope over the clause for \
                     {MAX_RESULTS_PATH}, got {out:?}"
                );
            }
        }
    }
}

/// A collection holding MORE records than the page bound pins the bound itself: a request
/// naming no `MaxResults` is served exactly the modelled maximum and a cursor for the rest,
/// not the whole collection and not some smaller default.
///
/// The row is `ListBenefitApplications`, the one listing whose collection a caller grows
/// over the wire (`CreateBenefitApplication`), filled one record past the bound; the other
/// two page collections AWS's own workflows fill, so the same bound is asserted on them
/// above, at the sizes their seeded records reach.
#[tokio::test]
async fn a_collection_past_the_page_bound_is_served_one_bound_at_a_time() {
    let harness = Harness::new();
    let benefit_id = text("seed", &harness.active_benefit_of(CATALOG).await, "Id");
    let total = MAX_RESULTS_CEILING + 1;
    for index in 0..total {
        harness
            .create(
                "seed",
                &json!({
                    "Catalog": CATALOG,
                    "ClientToken": format!("tok-bound-{index}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": format!("bound-{index}"),
                }),
            )
            .await;
    }

    let listing = &LISTINGS[1];
    assert_eq!(
        listing.operation, "ListBenefitApplications",
        "case the grown collection: the row must page the applications this test filled"
    );

    let case = format!("{total} applications, no MaxResults");
    let (first, token) = page_of(&harness, &case, listing, &json!({ "Catalog": CATALOG })).await;
    assert_eq!(
        first.len(),
        MAX_RESULTS_CEILING,
        "case {case:?}: a request naming no MaxResults is served the modelled maximum of \
         {MAX_RESULTS_CEILING} records, got {}",
        first.len()
    );
    let token = token.unwrap_or_else(|| {
        panic!("case {case:?}: records remain past the page, so it carries a NextToken")
    });

    let resumed_case = format!("{total} applications, resumed with no MaxResults");
    let (rest, rest_token) = page_of(
        &harness,
        &resumed_case,
        listing,
        &json!({ "Catalog": CATALOG, "NextToken": token }),
    )
    .await;
    assert_eq!(
        rest.len(),
        total - MAX_RESULTS_CEILING,
        "case {resumed_case:?}: the next page reports the records the first one left, got \
         {rest:?}"
    );
    assert_eq!(
        rest_token, None,
        "case {resumed_case:?}: the last page of the collection carries no NextToken, got \
         {rest_token:?}"
    );
    let reported: BTreeSet<String> = first.iter().chain(rest.iter()).cloned().collect();
    assert_eq!(
        reported.len(),
        total,
        "case {case:?}: paging at the bound must report every application exactly once"
    );
}
