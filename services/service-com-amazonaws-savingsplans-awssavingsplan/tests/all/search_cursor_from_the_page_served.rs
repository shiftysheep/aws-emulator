// SPDX-License-Identifier: CC0-1.0

//! A catalog SEARCH mints its continuation from the page it SERVED.
//!
//! The rule both searches of this service's catalogs follow: an answer whose
//! page came back FULL — it held as many matches as the size the caller asked
//! for — carries the cursor to resume at, and only an answer whose page came
//! back SHORT of that size reports no continuation. A walk therefore ends on the
//! first short page, so a result set the page size divides exactly is followed
//! by one empty, final answer, and a full page is resumable even when it
//! happened to hold the last match: nothing in the answer says it did.
//!
//! The rows span what the rule generalises over — which search, how large the
//! result set is (nothing, a handful), and how the page size cuts it (one row at
//! a time, a size that divides it, exactly its size, one past it) — and each
//! walk is asserted page by page: a page that carries a cursor is full, the page
//! that ends the walk is short, and the pages together are the result set once,
//! in order. The harness (`Emulator`, `text`) is the one the lifecycle suite
//! defines, and the walk and the page sizes it is driven at are the sibling
//! paging suite's.

use serde_json::{json, Value};
use service_com_amazonaws_savingsplans_awssavingsplan::state;

use crate::savings_plans_lifecycle::{text, Emulator, ONE_YEAR};
use crate::shared_catalog_paging::{is_pagination_token, page_sizes, walk};

/// The offerings search.
const OFFERINGS: &str = "DescribeSavingsPlansOfferings";

/// The offering-rate search, the second walk that shares the rule.
const OFFERING_RATES: &str = "DescribeSavingsPlansOfferingRates";

/// The member both answers report their page in.
const RESULTS: &str = "searchResults";

/// The rows of one search, as canonical JSON, in the order its walk serves them.
async fn whole_set(emulator: &Emulator, case: &str, operation: &str, request: &Value) -> Vec<String> {
    walk(emulator, case, operation, request, 1000)
        .await
        .iter()
        .flat_map(|(rows, _)| rows.iter().map(std::string::ToString::to_string))
        .collect()
}

/// The searches this rule covers, each with a request whose result set is small
/// enough to walk at every page size above.
async fn cases(emulator: &Emulator) -> Vec<(&'static str, &'static str, Value)> {
    let database = text(
        &emulator
            .offering("Database", state::PAYMENT_NO_UPFRONT, ONE_YEAR)
            .await,
        "offeringId",
    );
    vec![
        (
            "the offerings of one plan type",
            OFFERINGS,
            json!({ "planTypes": ["Compute"] }),
        ),
        (
            "the offerings of one plan type, term and payment option",
            OFFERINGS,
            json!({
                "planTypes": ["SageMaker"],
                "paymentOptions": [state::PAYMENT_ALL_UPFRONT],
                "durations": [ONE_YEAR],
            }),
        ),
        (
            "offerings nothing admits",
            OFFERINGS,
            json!({ "offeringIds": ["00000000-0000-4000-8000-000000000000"] }),
        ),
        (
            "the rates of one offering",
            OFFERING_RATES,
            json!({ "savingsPlanOfferingIds": [database] }),
        ),
    ]
}

/// Every page of every walk: a page that carries a cursor is a full page, the
/// page that ends the walk came back short, and the walk is the result set once,
/// in order, at one extra call beyond the full pages its matches fill.
#[tokio::test]
async fn a_search_carries_a_cursor_exactly_when_its_page_came_back_full() {
    let emulator = Emulator::new();

    for (label, operation, request) in cases(&emulator).await {
        let whole = whole_set(&emulator, label, operation, &request).await;

        for page_size in page_sizes(whole.len()) {
            let case = format!("{label} at maxResults {page_size}");
            let size = usize::try_from(page_size).unwrap_or(1);
            let pages = walk(&emulator, &case, operation, &request, page_size).await;

            for (index, (rows, next)) in pages.iter().enumerate() {
                let last = index + 1 == pages.len();
                assert_eq!(
                    next.is_some(),
                    !last,
                    "case {case:?} page {index}: only the page a walk ends on carries no cursor, \
                     got {next:?}"
                );
                if last {
                    assert!(
                        rows.len() < size,
                        "case {case:?} page {index}: the answer that ends a walk came back short \
                         of {size}, got {} rows",
                        rows.len()
                    );
                } else {
                    assert_eq!(
                        rows.len(),
                        size,
                        "case {case:?} page {index}: a page that carries a cursor is a full page \
                         of {size}, got {} rows",
                        rows.len()
                    );
                }
            }

            let expected_pages = whole.len() / size + 1;
            assert_eq!(
                pages.len(),
                expected_pages,
                "case {case:?}: a {}-row search walked at {size} a page ends on its first short \
                 page, so it takes {expected_pages} calls, got {}",
                whole.len(),
                pages.len()
            );
            let walked: Vec<String> = pages
                .iter()
                .flat_map(|(rows, _)| rows.iter().map(std::string::ToString::to_string))
                .collect();
            assert_eq!(
                walked, whole,
                "case {case:?}: paging must yield the result set once, in order: expected {} rows, \
                 got {}",
                whole.len(),
                walked.len()
            );
        }
    }
}

/// A page that filled the size asked for is resumable even when it already held
/// every match: the answer carries a `PaginationToken`, and resuming it answers
/// one empty, final page rather than leaving the caller with no cursor at all.
#[tokio::test]
async fn a_full_page_is_resumable_even_when_it_held_every_match() {
    let emulator = Emulator::new();

    for (label, operation, request) in cases(&emulator).await {
        let whole = whole_set(&emulator, label, operation, &request).await;
        if whole.is_empty() {
            // Nothing matched, so no page of this search can come back full.
            continue;
        }
        let page_size = i64::try_from(whole.len()).unwrap_or(1);
        let case = format!("{label} at maxResults {page_size}, exactly its match count");

        let mut first_request = request.clone();
        first_request["maxResults"] = json!(page_size);
        let first = emulator.call(operation, first_request).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: expected 200 from {operation}, got {} {:?}",
            first.status, first.body
        );
        assert_eq!(
            first.list(RESULTS).len(),
            whole.len(),
            "case {case:?}: the page must hold every match, got {} of {}",
            first.list(RESULTS).len(),
            whole.len()
        );
        let token = first.cursor().unwrap_or_else(|| {
            panic!(
                "case {case:?}: a page that filled the size asked for must carry a cursor, got {:?}",
                first.body
            )
        });
        assert!(
            is_pagination_token(&token),
            "case {case:?}: {token:?} must satisfy PaginationToken"
        );

        let mut resumed_request = request.clone();
        resumed_request["maxResults"] = json!(page_size);
        resumed_request["nextToken"] = json!(token.clone());
        let resumed = emulator.call(operation, resumed_request).await;
        assert_eq!(
            resumed.status, 200,
            "case {case:?}: expected 200 resuming {token:?}, got {} {:?}",
            resumed.status, resumed.body
        );
        assert!(
            resumed.list(RESULTS).is_empty(),
            "case {case:?}: resuming past every match answers an empty page, got {} rows",
            resumed.list(RESULTS).len()
        );
        assert_eq!(
            resumed.cursor(),
            None,
            "case {case:?}: the empty answer ends the walk, got {:?}",
            resumed.get("nextToken")
        );
    }
}
