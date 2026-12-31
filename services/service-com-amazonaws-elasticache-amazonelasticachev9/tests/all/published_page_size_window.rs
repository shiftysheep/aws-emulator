// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PAGE SIZE window every listing of this service serves within.
//!
//! The rule under test: a page-size member carries no modelled `@range`, so the window is
//! the service's own — a page of a listing carries between 20 and 100 records, the window
//! the members that restate it publish ("Default: 100. Constraints: minimum 20; maximum
//! 100") — and a request for a page outside it is refused `InvalidParameterValue` with that
//! window's own sentence, whatever the member is called (`MaxRecords` on the query-protocol
//! listings, `MaxResults` on the newer ones). It is refused rather than clamped, and
//! refused BEFORE anything is listed, so a client that asked for a page size the service
//! does not serve is told so instead of being handed a silently different page.
//!
//! The tests are tables: the rows span the listing (three of them, two different page-size
//! members), the side of the window the count misses it on, and how far — the published
//! bounds themselves, one record inside each, one outside each, and the degenerate counts
//! that could be no page at all.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, with the shared `harness` request builder and XML reader. The expected sentence
//! is written out here on purpose: a test that built it from the same constant the handler
//! reads would pass whatever that constant said.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{params, poll_replication_group_available, poll_until, Emulator, REGION};

/// How ElastiCache refuses a page size outside the window it serves: fixed text whose
/// numeric parts are the published bounds, with nothing of the count that missed them.
const OUTSIDE_THE_WINDOW: &str = "Invalid value for max records. Must be between 20 and 100";

/// One listing under test: the action, the member its page size arrives on, and a member of
/// one listed record together with the value the record this suite created reports for it,
/// so an accepted page is shown to carry the records rather than merely answering 200.
struct Listing {
    action: &'static str,
    member: &'static str,
    reports: &'static str,
    expected: String,
}

/// The page sizes each listing is asked for: both published bounds, one record inside each
/// of them, one outside each of them, and the counts that could be no page at all. The
/// bounds come from the window the page-size members of this service publish
/// (`state::MAX_RECORDS_MIN` and `state::MAX_RECORDS_MAX`).
const PAGE_SIZES: &[(&str, bool)] = &[
    ("-1", false),
    ("0", false),
    ("1", false),
    ("19", false),
    ("20", true),
    ("21", true),
    ("50", true),
    ("99", true),
    ("100", true),
    ("101", false),
    ("1000", false),
];

#[tokio::test]
async fn a_page_size_outside_the_published_window_is_refused_by_every_listing() {
    let emulator = Emulator::new();

    // One record in each listing, so an accepted page is shown to carry what the listing
    // holds. The published bounds are the same whether the listing is empty or not, which
    // is why the refusals below do not depend on these records.
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", "page-primary"),
                ("ReplicationGroupDescription", "the page-window suite's group"),
                ("Engine", state::DEFAULT_ENGINE),
                // A Global datastore is founded below on this group, and one is not offered
                // on the burstable node families.
                ("CacheNodeType", "cache.m5.large"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the suite's replication group must be created, got {} {}",
        created.status, created.body
    );
    // A Global datastore is built around a group that is provisioned and idle, reached by
    // looking again rather than by waiting a fixed time.
    poll_replication_group_available(&emulator, "the page-window suite", "page-primary").await;
    let datastore = emulator
        .call(
            "CreateGlobalReplicationGroup",
            &params(&[
                ("GlobalReplicationGroupIdSuffix", "page-window"),
                ("PrimaryReplicationGroupId", "page-primary"),
            ]),
        )
        .await;
    assert_eq!(
        datastore.status, 200,
        "the suite's global datastore must be created, got {} {}",
        datastore.status, datastore.body
    );
    let datastore_id = datastore
        .text("GlobalReplicationGroupId")
        .expect("the create must answer the datastore's id")
        .to_string();

    let cache = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", "page-cache"),
                ("Engine", state::ENGINE_VALKEY),
            ]),
        )
        .await;
    assert_eq!(
        cache.status, 200,
        "the suite's serverless cache must be created, got {} {}",
        cache.status, cache.body
    );

    let listings = [
        Listing {
            action: "DescribeGlobalReplicationGroups",
            member: "MaxRecords",
            reports: "GlobalReplicationGroupId",
            expected: datastore_id,
        },
        Listing {
            action: "DescribeServerlessCaches",
            member: "MaxResults",
            reports: "ServerlessCacheName",
            expected: "page-cache".to_string(),
        },
        Listing {
            action: "DescribeReplicationGroups",
            member: "MaxRecords",
            reports: "ReplicationGroupId",
            expected: "page-primary".to_string(),
        },
    ];

    for listing in &listings {
        for (size, accepted) in PAGE_SIZES {
            let case = format!("{}({}={size})", listing.action, listing.member);
            let answered = emulator
                .call(listing.action, &params(&[(listing.member, size)]))
                .await;
            if *accepted {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: a page size inside the window must be served, got {} {}",
                    answered.status, answered.body
                );
                assert!(
                    answered.all(listing.reports).contains(&listing.expected.as_str()),
                    "case {case:?}: the page must carry {}, got {}",
                    listing.expected,
                    answered.body
                );
                continue;
            }
            assert_eq!(
                (answered.status, answered.error_code()),
                (400, "InvalidParameterValue"),
                "case {case:?}: a page size outside the window must be refused, got {} {}",
                answered.status,
                answered.body
            );
            assert_eq!(
                answered.error_message(),
                OUTSIDE_THE_WINDOW,
                "case {case:?}: expected the window's own sentence, got {:?}",
                answered.error_message()
            );
        }
    }
}

#[tokio::test]
async fn a_listing_names_no_page_size_and_is_served_the_default_page() {
    let emulator = Emulator::new();
    // The window bounds what a request may ASK for; a request that asks for nothing is
    // served the page the member publishes as its default, so the refusals above are about
    // the count rather than about the member being there at all.
    let cache = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", "default-page-cache"),
                ("Engine", state::ENGINE_VALKEY),
            ]),
        )
        .await;
    assert_eq!(
        cache.status, 200,
        "the suite's serverless cache must be created, got {} {}",
        cache.status, cache.body
    );
    // The cache is reported whatever status it is in; this waits for the one the clock
    // owes it so the read is of a settled record.
    poll_until(
        &emulator,
        REGION,
        "the default page",
        "the new cache settling at available",
        "DescribeServerlessCaches",
        &params(&[("ServerlessCacheName", "default-page-cache")]),
        |reply| reply.text("Status") == Some(state::SERVERLESS_STATUS_AVAILABLE),
    )
    .await;

    for action in [
        "DescribeServerlessCaches",
        "DescribeGlobalReplicationGroups",
        "DescribeReplicationGroups",
    ] {
        let answered = emulator.call(action, &params(&[])).await;
        assert_eq!(
            answered.status, 200,
            "case {action:?}: a listing naming no page size must be served, got {} {}",
            answered.status, answered.body
        );
    }
}
