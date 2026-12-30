// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how many global databases one account may hold here, and for paging
//! `DescribeGlobalClusters` over them.
//!
//! The rule under test: the number of global database clusters an account may hold is an
//! ACCOUNT QUOTA — `GlobalClusterQuotaExceededFault` is "the number of global database
//! clusters for this account is already at the maximum allowed" and the model publishes no
//! figure — not a handful: an account holds far more than one page of them, so a create is
//! served well past the point a listing has to be paged. `DescribeGlobalClusters` then pages
//! over the account's global databases the way every report of this front door pages: full
//! pages of `MaxRecords`, a shorter last page, every record listed exactly once, and the
//! paged listing agreeing with the unpaged one.
//!
//! The table spans what the rule generalises over: a count that needs more than one page at
//! the published maximum page size, the page sizes the window admits (its minimum, a size
//! that divides the set exactly and one that does not), and the unpaged listing beside them.

use std::collections::BTreeSet;

use service_com_amazonaws_rds_amazonrdsv19::state::MAX_RECORDS_RANGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, texts};

/// How many global databases the suite creates: more than the published maximum page size, so
/// a listing at that size needs a second page, and a count no small per-account cap could
/// serve.
const CREATED: usize = 21;

/// The engine every global database below is created for.
const ENGINE: &str = "aurora-mysql";

/// The identifier of the global database `index` names.
fn identifier(index: usize) -> String {
    format!("emu-global-page-{index:02}")
}

/// Create [`CREATED`] global databases, and hand back the identifiers they were created
/// under.
async fn create_every_global_cluster(router: &MultiServiceRouter) -> BTreeSet<String> {
    let mut created = BTreeSet::new();
    for index in 0..CREATED {
        let name = identifier(index);
        let case = format!("global database {index}");
        let body = expect_ok(
            &case,
            call(
                router,
                "CreateGlobalCluster",
                &[
                    ("GlobalClusterIdentifier", name.as_str()),
                    ("Engine", ENGINE),
                ],
            )
            .await,
        );
        let reported = texts(&body, "GlobalClusterIdentifier");
        assert_eq!(
            reported,
            vec![name.clone()],
            "case {case:?}: expected the create to answer {name:?}, got {body}"
        );
        created.insert(name);
    }
    created
}

/// Page `DescribeGlobalClusters` at `page_size` and hand back every identifier it reported,
/// in the order the pages reported them, asserting every page but the last is full.
async fn page_every_global_cluster(
    router: &MultiServiceRouter,
    case: &str,
    page_size: usize,
) -> Vec<String> {
    let mut listed = Vec::new();
    let mut marker: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut params: Vec<(&str, String)> = vec![("MaxRecords", page_size.to_string())];
        if let Some(token) = &marker {
            params.push(("Marker", token.clone()));
        }
        let body = expect_ok(case, call(router, "DescribeGlobalClusters", &params).await);
        let page = texts(&body, "GlobalClusterIdentifier");
        // An empty element is no token: the report hands one back only where records remain.
        marker = optional_text(&body, "Marker").filter(|token| !token.is_empty());
        pages += 1;
        assert!(
            pages <= CREATED + 1,
            "case {case:?}: the listing must end rather than page without bound, got \
             {pages} pages"
        );
        match &marker {
            // A page that issues a marker is a FULL page: the report hands one back only
            // where records remain.
            Some(_) => assert_eq!(
                page.len(),
                page_size,
                "case {case:?}: expected a full page of {page_size}, got {} in {body}",
                page.len()
            ),
            None => assert!(
                page.len() <= page_size,
                "case {case:?}: expected a last page of at most {page_size}, got {} in {body}",
                page.len()
            ),
        }
        listed.extend(page);
        if marker.is_none() {
            break;
        }
    }
    listed
}

/// RULE: an account holds far more global databases than one page, and the paged listing
/// covers every one of them exactly once and agrees with the unpaged listing.
#[tokio::test]
async fn pages_of_global_databases_cover_every_one_of_them_once() {
    let router = emulator();
    let created = create_every_global_cluster(&router).await;
    assert_eq!(
        created.len(),
        CREATED,
        "every create must have taken an identifier of its own, got {created:?}"
    );

    // The unpaged listing, which a request naming no `MaxRecords` takes.
    let no_params: [(&str, String); 0] = [];
    let unpaged = texts(
        &expect_ok(
            "the unpaged listing",
            call(&router, "DescribeGlobalClusters", &no_params).await,
        ),
        "GlobalClusterIdentifier",
    );
    assert_eq!(
        unpaged.iter().cloned().collect::<BTreeSet<_>>(),
        created,
        "the unpaged listing must report every global database, got {unpaged:?}"
    );

    // The page sizes the window admits: its published minimum, a size that divides the set
    // exactly, and the published maximum, which leaves a shorter last page.
    for (case, page_size) in [
        ("the published minimum page size", *MAX_RECORDS_RANGE.start() as usize),
        ("a page size that divides the set", 21),
        ("the published maximum page size", *MAX_RECORDS_RANGE.end() as usize),
    ] {
        let listed = page_every_global_cluster(&router, case, page_size).await;
        assert_eq!(
            listed.len(),
            CREATED,
            "case {case:?}: expected every global database listed exactly once, got {listed:?}"
        );
        assert_eq!(
            listed.iter().cloned().collect::<BTreeSet<_>>(),
            created,
            "case {case:?}: expected the paged listing to agree with the unpaged one, got \
             {listed:?}"
        );
        assert_eq!(
            listed,
            unpaged,
            "case {case:?}: expected the pages to report the one order the report serves, got \
             {listed:?}"
        );
    }
}
