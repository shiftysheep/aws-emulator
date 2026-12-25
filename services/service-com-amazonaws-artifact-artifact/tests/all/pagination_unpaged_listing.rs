// SPDX-License-Identifier: CC0-1.0

//! A listing nobody asked to cut is served WHOLE.
//!
//! RULE: every paginated operation of this service is `@paginated(pageSize: maxResults)`
//! (`smithy_query(query="operation",operation="ListReports")`), so the page size is the thing
//! the CALLER names: a request carrying no `maxResults` asked for no page at all and is
//! answered with every record of the collection in one response, carrying no `nextToken` to
//! follow. `MaxResultsAttribute`'s `@range(min: 1, max: 300)`
//! (`smithy_query(query="shape",shape="MaxResultsAttribute")`) bounds what that request member
//! may carry; it is not a ceiling on a collection, so a collection holding more records than
//! that maximum is still reported whole to a caller who named no page size. A request that DOES
//! name one is cut at it, and walking the cursor reports the same records in the same order.
//!
//! Why it matters: a client's first call to a discovery listing carries no `maxResults`. Cut
//! that answer at the request member's maximum and the client reads a well-formed success that
//! holds a fraction of the collection — the records past the cut exist, and nothing in the
//! answer it read says so.
//!
//! The rows differ along what the rule generalises over: which collection is enumerated (the
//! service-owned report catalog, the account's own compliance inquiries, the agreements the
//! account holds), how many records it holds — including one grown PAST
//! `MaxResultsAttribute`'s maximum, which is the case a ceiling applied to an unpaged call
//! would silently truncate — and the page size a comparison walk names.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator, get};

/// The bounds `MaxResultsAttribute` declares (`@range(min: 1, max: 300)`), spelled out here
/// rather than imported from the crate so a wrong bound in `src/state.rs` fails this suite.
const MAX_RESULTS_FLOOR: i32 = 1;
/// See [`MAX_RESULTS_FLOOR`].
const MAX_RESULTS_CEILING: i32 = 300;

/// One paginated listing of this service: where it is served and which member carries its
/// records.
struct Listing {
    label: &'static str,
    path: &'static str,
    /// The `@paginated(items: …)` member of this operation's output.
    items: &'static str,
}

/// The listings this suite holds the rule to: a service-owned collection, one the caller
/// grows past any page a request may ask for, and one seeded per account. The two listings
/// scoped to a parent resource — a report's versions and an inquiry's queries — take the same
/// page-size decision (`crate::state::page_size`) through the same walk, which is the path
/// these rows drive.
const LISTINGS: &[Listing] = &[
    Listing {
        label: "the published report catalog",
        path: "/v1/report/list",
        items: "reports",
    },
    Listing {
        label: "the account's compliance inquiries",
        path: "/v1/compliance-inquiry/list",
        items: "complianceInquiries",
    },
    Listing {
        label: "the agreements the account holds",
        path: "/v1/customer-agreement/list",
        items: "customerAgreements",
    },
];

/// The page sizes a comparison walk names: both published bounds of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)` and a size between them that cuts a
/// collection mid-page.
const WALK_SIZES: &[i32] = &[MAX_RESULTS_FLOOR, 2, MAX_RESULTS_CEILING];

/// One `CreateComplianceInquiry` submission, named so each create is a submission of its own.
fn inquiry_body(index: usize) -> Value {
    json!({
        "name": format!("Data residency {index}"),
        "inquiryContent": { "query": "Where is customer data stored?" },
    })
}

/// Create `count` compliance inquiries through the API, so the account's own collection is
/// larger than any page a request may ask for.
async fn create_inquiries(router: &MultiServiceRouter, count: usize) {
    for index in 0..count {
        let answer = call(
            router,
            "POST",
            "/v1/compliance-inquiry/create",
            Bytes::from(inquiry_body(index).to_string()),
        )
        .await;
        assert_eq!(
            answer.status, 202,
            "case inquiry {index}: the submission must be accepted, got {} with {:?}",
            answer.status, answer.body
        );
    }
}

/// One page of `listing`, at `max_results` and resuming at `token`.
async fn page(
    router: &MultiServiceRouter,
    listing: &Listing,
    max_results: Option<i32>,
    token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let mut query = String::new();
    if let Some(size) = max_results {
        query.push_str(&format!("?maxResults={size}"));
    }
    if let Some(value) = token {
        query.push(if query.is_empty() { '?' } else { '&' });
        query.push_str(&format!("nextToken={value}"));
    }
    let case = format!("{} {}", listing.label, describe(max_results));
    let answer = get(router, &format!("{}{query}", listing.path)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the listing must be served, got {} with {:?}",
        answer.status, answer.body
    );
    let records = answer.body[listing.items]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the answer must carry its {} member, got {:?}",
                listing.items, answer.body
            )
        })
        .clone();
    let next = answer.body["nextToken"].as_str().map(str::to_string);
    (records, next)
}

/// A case label for one page size.
fn describe(max_results: Option<i32>) -> String {
    match max_results {
        None => "with no maxResults".to_string(),
        Some(size) => format!("at maxResults={size}"),
    }
}

/// Every record of `listing`, walked one page at a time at `max_results`.
async fn walk(router: &MultiServiceRouter, listing: &Listing, max_results: i32) -> Vec<Value> {
    let case = format!("{} {}", listing.label, describe(Some(max_results)));
    let mut records = Vec::new();
    let mut token: Option<String> = None;
    // A cursor is minted only where a further record follows, so a walk of a collection this
    // suite grows is far shorter than this — the bound is what turns a cursor that fails to
    // advance into a failure instead of a hang.
    const PAGES_CEILING: usize = 10_000;
    let mut pages = 0usize;
    loop {
        let (mut reported, next) = page(router, listing, Some(max_results), token.as_deref()).await;
        assert!(
            i32::try_from(reported.len()).unwrap_or(i32::MAX) <= max_results,
            "case {case:?}: a page holds at most the records asked for, got {}",
            reported.len()
        );
        records.append(&mut reported);
        pages += 1;
        assert!(
            pages <= PAGES_CEILING,
            "case {case:?}: the walk must terminate, got {pages} pages"
        );
        match next {
            None => break,
            Some(value) => token = Some(value),
        }
    }
    records
}

/// The identity of one record of `listing`: the ARN every record of these collections carries,
/// which is what makes two readings of a collection comparable while a record's own mutable
/// members (a compliance inquiry's `status`, say) move on with the clock.
fn identities(case: &str, listing: &Listing, records: &[Value]) -> Vec<String> {
    records
        .iter()
        .map(|record| {
            record["arn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every record of {} carries an arn, got {record:?}", listing.label)
                })
                .to_string()
        })
        .collect()
}

/// Assert `reported` and `expected` are the same records in the same order, naming the first
/// position they differ at rather than dumping two collections.
fn assert_same_records(case: &str, reported: &[String], expected: &[String]) {
    assert_eq!(
        reported.len(),
        expected.len(),
        "case {case:?}: both ways of reading the collection report every record, got {} against \
         {}",
        reported.len(),
        expected.len()
    );
    let differs = reported
        .iter()
        .zip(expected.iter())
        .position(|(one, other)| one != other);
    assert!(
        differs.is_none(),
        "case {case:?}: both ways of reading the collection report the records in one order; \
         they first differ at {:?}, where one reports {:?} and the other {:?}",
        differs,
        differs.and_then(|at| reported.get(at)),
        differs.and_then(|at| expected.get(at))
    );
}

/// RULE: a listing a request named no `maxResults` for reports the whole collection in one
/// response and mints no cursor, whatever the collection holds — and the records it reports
/// are exactly the ones a cursor walk reports, in the same order.
#[tokio::test]
async fn an_unpaged_listing_reports_every_record_and_no_cursor() {
    let router = emulator();
    // Past `MaxResultsAttribute`'s maximum, so this collection is the case a ceiling applied
    // to an unpaged call would cut.
    let beyond_the_ceiling = usize::try_from(MAX_RESULTS_CEILING).unwrap_or_default() + 1;
    create_inquiries(&router, beyond_the_ceiling).await;

    for listing in LISTINGS {
        let (whole, cursor) = page(&router, listing, None, None).await;
        assert!(
            cursor.is_none(),
            "case {:?}: an answer carrying the whole collection leads nowhere, got nextToken \
             {cursor:?}",
            listing.label
        );
        assert!(
            !whole.is_empty(),
            "case {:?}: the collection under test must hold records, got {}",
            listing.label,
            whole.len()
        );

        for size in WALK_SIZES {
            let case = format!("{} {}", listing.label, describe(Some(*size)));
            let walked = walk(&router, listing, *size).await;
            assert_same_records(
                &case,
                &identities(&case, listing, &walked),
                &identities(&case, listing, &whole),
            );
        }
    }
}

/// RULE, at the boundary: a collection holding one record more than `MaxResultsAttribute`'s
/// maximum is reported whole with no `maxResults`, while a request naming that maximum is cut
/// at it and carries a cursor to the rest.
#[tokio::test]
async fn a_collection_past_the_request_ceiling_is_whole_unpaged_and_cut_at_the_ceiling() {
    let router = emulator();
    let ceiling = usize::try_from(MAX_RESULTS_CEILING).unwrap_or_default();
    create_inquiries(&router, ceiling + 1).await;
    let listing = &LISTINGS[1];

    let (whole, cursor) = page(&router, listing, None, None).await;
    assert_eq!(
        whole.len(),
        ceiling + 1,
        "case {:?}: every created inquiry is reported to a caller naming no page size, got {}",
        listing.label,
        whole.len()
    );
    assert!(
        cursor.is_none(),
        "case {:?}: the whole collection leads nowhere, got nextToken {cursor:?}",
        listing.label
    );

    let (first, cursor) = page(&router, listing, Some(MAX_RESULTS_CEILING), None).await;
    assert_eq!(
        first.len(),
        ceiling,
        "case {:?}: a page asked for at the ceiling is cut there, got {}",
        listing.label,
        first.len()
    );
    let cursor = cursor.unwrap_or_else(|| {
        panic!(
            "case {:?}: records remain after a cut page, so a cursor must lead to them",
            listing.label
        )
    });

    let (rest, after) = page(&router, listing, Some(MAX_RESULTS_CEILING), Some(&cursor)).await;
    assert_eq!(
        rest.len(),
        1,
        "case {:?}: the cursor leads to the records the cut left, got {}",
        listing.label,
        rest.len()
    );
    assert!(
        after.is_none(),
        "case {:?}: the last page leads nowhere, got nextToken {after:?}",
        listing.label
    );
    let resumed: Vec<Value> = first.into_iter().chain(rest).collect();
    let case = format!("{} resumed at the ceiling", listing.label);
    assert_same_records(
        &case,
        &identities(&case, listing, &resumed),
        &identities(&case, listing, &whole),
    );
}
