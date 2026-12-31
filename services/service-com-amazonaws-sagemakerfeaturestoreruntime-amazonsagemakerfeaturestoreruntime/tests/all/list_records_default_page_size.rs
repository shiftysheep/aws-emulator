// SPDX-License-Identifier: CC0-1.0

//! The page size `ListRecords` uses when the caller names no `MaxResults`.
//!
//! `MaxResults` is modelled `@range 1..100`, not required and with no modelled default
//! (`smithy_query(query="shape", shape="ListRecordsRequest")`), so what an ABSENT one means
//! is the service's own: Feature Store pages an unbounded listing at TEN identifiers, exactly
//! as `MaxResults: 10` does — the page holds at most ten and carries a `NextToken` whenever
//! more identifiers remain, so a client that omits the member walks the listing rather than
//! being handed all of it at once.
//!
//! The rows span what the rule generalises over: how many identifiers the group holds
//! relative to the default (none, fewer, exactly ten, one more, several pages' worth), and
//! the walk is compared against the one an explicit `MaxResults: 10` makes — each identifier
//! returned exactly once, in one order, with no `NextToken` on the last page.
//!
//! Every case goes through the real front door — the multi-service router, the restJson1
//! protocol, the modelled constraint validation — so what is asserted is the wire behaviour a
//! client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{FeatureGroupDirectory, FeatureGroupRecord};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group every row lists, and the two key feature names its definition fixes.
const GROUP: &str = "customers";
const IDENTIFIER_FEATURE: &str = "customer_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// An event time well in the future, so nothing a row writes has expired when it is listed.
const EVENT_TIME: &str = "2035-01-01T00:00:00Z";

/// The page size this service uses for a listing the caller bounded with no `MaxResults`.
const DEFAULT_PAGE_SIZE: usize = 10;

/// A booted emulator holding this service only, with [`GROUP`] created.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: GROUP.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:000000000000:feature-group/{GROUP}"),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                feature_definitions: Vec::new(),
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        // The SigV4 credential scope is how the router picks the claiming service: the 4th
        // field is this service's signing name.
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "featurestore-runtime.sagemaker.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .body(
                body.map(|value| bytes::Bytes::from(value.to_string()))
                    .unwrap_or_default(),
            )
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// Write `count` records, each under its own identifier.
    async fn seed(&self, count: usize) {
        for index in 0..count {
            let (status, body) = self
                .send(
                    "PUT",
                    &format!("/FeatureGroup/{GROUP}"),
                    Some(json!({ "Record": [
                        { "FeatureName": IDENTIFIER_FEATURE, "ValueAsString": identifier(index) },
                        { "FeatureName": EVENT_TIME_FEATURE, "ValueAsString": EVENT_TIME }
                    ] })),
                )
                .await;
            assert_eq!(
                status, 200,
                "seeding record {index} must be served, got {status} with {body:?}"
            );
        }
    }

    /// Walk the whole listing, following `NextToken`, with `max_results` where the row names
    /// one: the identifiers each page held, in page order.
    async fn walk(&self, max_results: Option<u32>) -> Vec<Vec<String>> {
        let mut pages: Vec<Vec<String>> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({});
            if let Some(max) = max_results {
                request["MaxResults"] = json!(max);
            }
            if let Some(token) = &token {
                request["NextToken"] = json!(token);
            }
            let (status, body) = self
                .send(
                    "POST",
                    &format!("/FeatureGroup/{GROUP}/ListRecords"),
                    Some(request),
                )
                .await;
            assert_eq!(
                status, 200,
                "a page of the walk must be served, got {status} with {body:?}"
            );
            pages.push(
                body["RecordIdentifiers"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|value| value.as_str().unwrap_or_default().to_owned())
                    .collect(),
            );
            token = body
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if token.is_none() {
                return pages;
            }
            assert!(
                pages.len() < 100,
                "the walk must terminate; it has taken {} pages",
                pages.len()
            );
        }
    }
}

/// The identifier of the record at `index`, spelled so the store's own order is the index
/// order.
fn identifier(index: usize) -> String {
    format!("id-{index:03}")
}

/// RULE: a `ListRecords` naming no `MaxResults` pages at the service default of ten, exactly
/// as `MaxResults: 10` does.
#[tokio::test]
async fn an_absent_max_results_pages_at_the_default() {
    // (case, how many identifiers the group holds, the page sizes the walk must yield)
    let rows: Vec<(&str, usize, Vec<usize>)> = vec![
        ("an empty group", 0, vec![0]),
        ("fewer identifiers than the default", 4, vec![4]),
        ("exactly the default", DEFAULT_PAGE_SIZE, vec![10]),
        (
            "one identifier more than the default",
            DEFAULT_PAGE_SIZE + 1,
            vec![10, 1],
        ),
        ("twelve identifiers (the recorded case)", 12, vec![10, 2]),
        ("three pages' worth", 25, vec![10, 10, 5]),
    ];

    for (case, count, expected_sizes) in rows {
        let emulator = Emulator::new();
        emulator.seed(count).await;

        let default_walk = emulator.walk(None).await;
        let sizes: Vec<usize> = default_walk.iter().map(Vec::len).collect();
        assert_eq!(
            sizes, expected_sizes,
            "case {case:?}: expected the pages of an unbounded listing to hold \
             {expected_sizes:?} identifiers, got {sizes:?}"
        );

        // Every identifier exactly once, in the store's own order: a default page size that
        // pages has to resume where the page before it stopped.
        let walked: Vec<String> = default_walk.into_iter().flatten().collect();
        let expected: Vec<String> = (0..count).map(identifier).collect();
        assert_eq!(
            walked, expected,
            "case {case:?}: expected the walk to yield {expected:?}, got {walked:?}"
        );

        // And the same walk as the one an explicit MaxResults of ten makes.
        let explicit: Vec<Vec<String>> = emulator
            .walk(Some(DEFAULT_PAGE_SIZE as u32))
            .await;
        let explicit_sizes: Vec<usize> = explicit.iter().map(Vec::len).collect();
        assert_eq!(
            (explicit_sizes, explicit.into_iter().flatten().collect::<Vec<String>>()),
            (expected_sizes, expected),
            "case {case:?}: expected an absent MaxResults to page exactly as MaxResults=10"
        );
    }
}

/// RULE: a `MaxResults` the caller DOES name still bounds the page — the default stands in
/// for an absent member and overrides nothing.
#[tokio::test]
async fn a_named_max_results_still_bounds_the_page() {
    let emulator = Emulator::new();
    emulator.seed(12).await;

    // (case, MaxResults, the page sizes the walk must yield) — the bounds of the modelled
    // range and two sizes inside it, one under the default and one over it.
    let rows: Vec<(&str, u32, Vec<usize>)> = vec![
        ("the smallest page the range admits", 1, vec![1; 12]),
        ("a page under the default", 5, vec![5, 5, 2]),
        ("a page over the default", 11, vec![11, 1]),
        ("the largest page the range admits", 100, vec![12]),
    ];
    for (case, max_results, expected_sizes) in rows {
        let walk = emulator.walk(Some(max_results)).await;
        let sizes: Vec<usize> = walk.iter().map(Vec::len).collect();
        assert_eq!(
            sizes, expected_sizes,
            "case {case:?}: expected pages of {expected_sizes:?}, got {sizes:?}"
        );
        let walked: Vec<String> = walk.into_iter().flatten().collect();
        let expected: Vec<String> = (0..12).map(identifier).collect();
        assert_eq!(
            walked, expected,
            "case {case:?}: expected the walk to yield every identifier once"
        );
    }
}
