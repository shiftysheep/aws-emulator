// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORM this service reports a creation instant in, served over
//! the real `restJson1` wire through the router production uses.
//!
//! THE RULE: every timestamp member this service reports is reported at whole-second
//! resolution — the sub-second part of the clock reading the resource was stamped with is
//! not on the wire. Each of the four such members (`VectorBucket$creationTime`,
//! `VectorBucketSummary$creationTime`, `Index$creationTime`, `IndexSummary$creationTime`,
//! from `smithy_query(query="shape",shape="VectorBucket,VectorBucketSummary,Index,
//! IndexSummary")`) targets `Timestamp` and declares no `@timestampFormat`, so under this
//! service's `restJson1` protocol it is serialized as an epoch-seconds NUMBER, and the
//! number carries no fractional part: a client whose deserializer reads the member as an
//! integer reads every response, and a response compared against another read of the same
//! resource differs in nothing.
//!
//! The rows span what the rule generalises over: WHERE in a second the stored reading falls
//! (already on a whole second, the first nanosecond after one, a millisecond in, half a
//! second in, an arbitrary fraction, the last nanosecond before the next second), WHICH
//! read reports it (the two single-resource reads and the two paginated listings), and —
//! for the listings — every element of every page, at several page sizes.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_s3vectors_s3vectors::state::service_state;
use smithy_server_runtime::MultiServiceRouter;

use crate::vector_lifecycle::{given_bucket_created_at, ok, router_with_engine};

/// The vector bucket whose indexes the paged listing walks.
const BUCKET: &str = "instant-alpha";

/// A second vector bucket, so `ListVectorBuckets` reports more than one element and pages.
const OTHER_BUCKET: &str = "instant-beta";

/// The indexes of [`BUCKET`]: four, so a listing narrowed by a page size smaller than the
/// collection reports its elements over several pages.
const INDEXES: [&str; 4] = ["idx-alpha", "idx-beta", "idx-gamma", "idx-delta"];

/// The one index of [`OTHER_BUCKET`].
const OTHER_INDEX: &str = "idx-solo";

/// The whole second the first stamped resource's creation instant falls in:
/// 2023-11-14T22:13:20Z, a whole second in the past. Each further resource is stamped one
/// second later, so no read can pass by reporting one constant for every resource.
const BASE_SECONDS: u64 = 1_700_000_000;

/// Where in a second a stored clock reading falls, and the case each row states.
///
/// The bounds of a second are both here (zero, and the last nanosecond below the next
/// second, which rounding rather than truncation would carry into it).
const SUB_SECOND_NANOS: [(&str, u32); 6] = [
    ("a reading already on a whole second", 0),
    ("the first nanosecond after a whole second", 1),
    ("a millisecond into the second", 1_000_000),
    ("half a second into the second", 500_000_000),
    ("an arbitrary fraction of a second", 123_456_789),
    ("the last nanosecond before the next second", 999_999_999),
];

/// Every stamped resource, in the order their expected whole seconds are assigned in: a
/// vector bucket is `(bucket, None)` and a vector index `(bucket, Some(index))`.
fn targets() -> Vec<(&'static str, Option<&'static str>)> {
    let mut targets: Vec<(&'static str, Option<&'static str>)> =
        vec![(BUCKET, None), (OTHER_BUCKET, None)];
    targets.extend(INDEXES.iter().map(|index| (BUCKET, Some(*index))));
    targets.push((OTHER_BUCKET, Some(OTHER_INDEX)));
    targets
}

/// The whole second the resource named by `bucket`/`index` is stamped in, whatever
/// sub-second part the row added to it.
fn expected_seconds(bucket: &str, index: Option<&str>) -> u64 {
    let position = targets()
        .into_iter()
        .position(|target| target == (bucket, index))
        .unwrap_or_else(|| panic!("{bucket:?}/{index:?} must be one of the stamped resources"));
    BASE_SECONDS + position as u64
}

/// Two vector buckets and the five vector indexes they hold.
async fn fixture() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    let (router, engine) = router_with_engine();
    for bucket in [BUCKET, OTHER_BUCKET] {
        ok(
            &router,
            "CreateVectorBucket",
            &json!({ "vectorBucketName": bucket }),
        )
        .await;
    }
    for (bucket, index) in targets()
        .into_iter()
        .filter_map(|(bucket, index)| index.map(|index| (bucket, index)))
    {
        ok(
            &router,
            "CreateIndex",
            &json!({
                "vectorBucketName": bucket,
                "indexName": index,
                "dataType": "float32",
                "dimension": 2,
                "distanceMetric": "cosine",
            }),
        )
        .await;
    }
    (router, engine)
}

/// Record that every stamped resource was created at its own whole second plus
/// `sub_second_nanos`, i.e. at a clock reading that falls inside that second.
///
/// The bucket side reuses the harness's own seeder; a vector index has no seeder of its
/// own, so its creation instant is written here through the same store, which is the field
/// `GetIndex` and `ListIndexes` report. Nothing else about either resource changes, and no
/// clock is waited on.
fn stamp_every_resource(engine: &std::sync::Arc<engine::InMemoryEngine>, sub_second_nanos: u32) {
    for (bucket, index) in targets() {
        let at = SystemTime::UNIX_EPOCH
            + Duration::new(expected_seconds(bucket, index), sub_second_nanos);
        match index {
            None => given_bucket_created_at(engine, bucket, at),
            Some(index) => {
                let state = service_state(&**engine).expect("the S3 Vectors store");
                let mut store = state.lock();
                store
                    .buckets
                    .get_mut(bucket)
                    .unwrap_or_else(|| panic!("the fixture must have created {bucket:?}"))
                    .indexes
                    .get_mut(index)
                    .unwrap_or_else(|| panic!("the fixture must have created {index:?}"))
                    .creation_time = at;
            }
        }
    }
}

/// Assert one reported instant: the whole second it must carry, as an epoch-seconds number
/// with no fractional part anywhere in its serialized form.
fn assert_whole_second(case: &str, member: &str, reported: &Value, expected: u64) {
    let rendered = reported.to_string();
    assert_eq!(
        reported.as_u64(),
        Some(expected),
        "case {case:?}: {member} must report the whole second {expected} as an \
         epoch-seconds integer, got {rendered}"
    );
    assert!(
        !rendered.contains('.') && !rendered.to_ascii_lowercase().contains('e'),
        "case {case:?}: {member} must carry no sub-second fraction on the wire, got {rendered}"
    );
}

/// `operation`'s elements under `items`, drained over as many pages as `max_results` makes
/// it take, each as the `(name, creationTime)` pair the element reports.
async fn drained(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    items: &str,
    name_member: &str,
    max_results: Option<u64>,
) -> Vec<(String, Value)> {
    let mut request = request.clone();
    if let Some(max_results) = max_results {
        request["maxResults"] = json!(max_results);
    }
    let mut reported: Vec<(String, Value)> = Vec::new();
    let mut token: Option<String> = None;
    // One iteration per element at worst (a page size of one), plus the page that mints no
    // token: a walk that reported nothing new has nothing left to report.
    for _ in 0..=targets().len() {
        let mut page_request = request.clone();
        if let Some(token) = token.as_deref() {
            page_request["nextToken"] = json!(token);
        }
        let page = ok(router, operation, &page_request).await;
        let elements = page[items].as_array().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: {operation} must report its {items}, got {page}")
        });
        for element in elements {
            let name = element[name_member]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every {items} element names its resource, got {element}")
                })
                .to_string();
            reported.push((name, element["creationTime"].clone()));
        }
        token = page["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "case {case:?}: {operation} must drain within one page per element"
    );
    reported
}

/// Both single-resource reads report the whole second the resource was stamped in,
/// wherever in that second the stored reading falls.
#[tokio::test]
async fn single_resource_reads_report_a_creation_instant_in_whole_seconds() {
    let (router, engine) = fixture().await;
    for (case, nanos) in SUB_SECOND_NANOS {
        stamp_every_resource(&engine, nanos);
        for (bucket, index) in targets() {
            let expected = expected_seconds(bucket, index);
            match index {
                None => {
                    let body = ok(
                        &router,
                        "GetVectorBucket",
                        &json!({ "vectorBucketName": bucket }),
                    )
                    .await;
                    assert_whole_second(
                        case,
                        &format!("GetVectorBucket({bucket}).vectorBucket.creationTime"),
                        &body["vectorBucket"]["creationTime"],
                        expected,
                    );
                }
                Some(index) => {
                    let body = ok(
                        &router,
                        "GetIndex",
                        &json!({ "vectorBucketName": bucket, "indexName": index }),
                    )
                    .await;
                    assert_whole_second(
                        case,
                        &format!("GetIndex({bucket}/{index}).index.creationTime"),
                        &body["index"]["creationTime"],
                        expected,
                    );
                }
            }
        }
    }
}

/// Every element of every page of both paginated listings reports the whole second its
/// resource was stamped in, at every page size — the listings build their own summary
/// elements, so each is read here rather than inferred from the single-resource reads.
#[tokio::test]
async fn every_listed_element_reports_a_creation_instant_in_whole_seconds() {
    let (router, engine) = fixture().await;
    for (case, nanos) in SUB_SECOND_NANOS {
        stamp_every_resource(&engine, nanos);
        // No page size (the service's own default), then sizes that split each collection
        // across pages, so an element reported on a second or third page is read too.
        for max_results in [None, Some(1), Some(2), Some(3)] {
            let page_case = format!("{case}, maxResults {max_results:?}");
            let buckets = drained(
                &router,
                &page_case,
                "ListVectorBuckets",
                &json!({}),
                "vectorBuckets",
                "vectorBucketName",
                max_results,
            )
            .await;
            assert_eq!(
                buckets.len(),
                2,
                "case {page_case:?}: ListVectorBuckets must report both buckets, got {buckets:?}"
            );
            for (name, reported) in &buckets {
                assert_whole_second(
                    &page_case,
                    &format!("ListVectorBuckets.vectorBuckets[{name}].creationTime"),
                    reported,
                    expected_seconds(name, None),
                );
            }
            for bucket in [BUCKET, OTHER_BUCKET] {
                let indexes = drained(
                    &router,
                    &page_case,
                    "ListIndexes",
                    &json!({ "vectorBucketName": bucket }),
                    "indexes",
                    "indexName",
                    max_results,
                )
                .await;
                let expected_count = if bucket == BUCKET { INDEXES.len() } else { 1 };
                assert_eq!(
                    indexes.len(),
                    expected_count,
                    "case {page_case:?}: ListIndexes({bucket}) must report every index, \
                     got {indexes:?}"
                );
                for (name, reported) in &indexes {
                    assert_whole_second(
                        &page_case,
                        &format!("ListIndexes({bucket}).indexes[{name}].creationTime"),
                        reported,
                        expected_seconds(bucket, Some(name.as_str())),
                    );
                }
            }
        }
    }
}

/// The same form on the live path: a resource this emulator has just created, stamped from
/// the host clock rather than seeded, is reported by every read as an epoch-seconds integer
/// — and the four reads agree on the instant, with no read changing it.
#[tokio::test]
async fn a_freshly_created_resource_reports_one_whole_second_to_every_read() {
    let (router, _engine) = fixture().await;
    let bucket = ok(
        &router,
        "GetVectorBucket",
        &json!({ "vectorBucketName": BUCKET }),
    )
    .await["vectorBucket"]["creationTime"]
        .clone();
    let index = ok(
        &router,
        "GetIndex",
        &json!({ "vectorBucketName": BUCKET, "indexName": INDEXES[0] }),
    )
    .await["index"]["creationTime"]
        .clone();
    for (member, reported) in [("vectorBucket", &bucket), ("index", &index)] {
        let rendered = reported.to_string();
        assert!(
            reported.as_u64().is_some()
                && !rendered.contains('.')
                && !rendered.to_ascii_lowercase().contains('e'),
            "a freshly created resource's {member}.creationTime must be an epoch-seconds \
             integer, got {rendered}"
        );
    }
    // The listings report the very same instants, read twice over so a read that reported
    // one cannot have changed it.
    for _ in 0..2 {
        let listed_bucket = drained(
            &router,
            "a freshly created resource",
            "ListVectorBuckets",
            &json!({}),
            "vectorBuckets",
            "vectorBucketName",
            Some(1),
        )
        .await
        .into_iter()
        .find(|(name, _)| name == BUCKET)
        .map(|(_, reported)| reported)
        .unwrap_or_else(|| panic!("ListVectorBuckets must report {BUCKET:?}"));
        let listed_index = drained(
            &router,
            "a freshly created resource",
            "ListIndexes",
            &json!({ "vectorBucketName": BUCKET }),
            "indexes",
            "indexName",
            Some(1),
        )
        .await
        .into_iter()
        .find(|(name, _)| name == INDEXES[0])
        .map(|(_, reported)| reported)
        .unwrap_or_else(|| panic!("ListIndexes must report {:?}", INDEXES[0]));
        assert_eq!(
            (&listed_bucket, &listed_index),
            (&bucket, &index),
            "the listings must report the same creation instants as the single-resource \
             reads, got {listed_bucket} and {listed_index}"
        );
    }
}
