// SPDX-License-Identifier: CC0-1.0

//! What a filter listing reports, and what it leaves behind.
//!
//! RULE: a paginated listing of this service REPORTS the records the store holds for the
//! collection it lists, in the store's own key order, narrowed to the parent resource its
//! optional parent ARN names, cut to one page of `maxResults` entries with a `nextToken`
//! only when entries remain beyond it — and it writes nothing, so two callers reading at
//! the same instant see the same answer.
//!
//! The suite seeds the store DIRECTLY and drives the requests through the production
//! router, so what each case asserts is the handler's answer to a wire request over
//! records nothing in the request invented.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::pipeline::FilterRecord;
use crate::state::{encode_next_token, service_state};

/// The region the request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The ARN of the dataset group a seeded filter belongs to.
fn dataset_group_arn(name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:000000000000:dataset-group/{name}")
}

/// The ARN of a seeded filter.
fn filter_arn(name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:000000000000:filter/{name}")
}

/// A filter record the store holds, as a create would have written it.
///
/// `filter_expression` is a row's own value, and `active_in` decides the status the row
/// reports, so both differ between seeded rows.
fn seeded_filter(name: &str, group: &str, expression: &str, active_in: Duration) -> FilterRecord {
    let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    FilterRecord {
        name: name.to_string(),
        filter_arn: filter_arn(name),
        dataset_group_arn: dataset_group_arn(group),
        filter_expression: expression.to_string(),
        creation_date_time: created_at,
        last_updated_date_time: created_at,
        active_at: SystemTime::now() + active_in,
        tags: Vec::new(),
    }
}

/// Call one operation of this service through the production router, returning the HTTP
/// status and the parsed response.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                 /personalize/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The ARNs a listing response carries, in the order it carries them.
fn listed_arns(body: &Value) -> Vec<String> {
    body["Filters"]
        .as_array()
        .map(|filters| {
            filters
                .iter()
                .map(|filter| filter["filterArn"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// A router over a shared engine, with the filters below seeded into the store.
///
/// The seeded set spans three dataset groups, several expressions and both an already-due
/// and a still-outstanding transition, and its ARNs are deliberately not in insertion
/// order, so a case that asserts an order asserts the store's key order rather than the
/// order anything wrote.
fn seeded_router() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite drives unsigned requests, so signature verification is off; the
    // `Authorization` header is still what routes the request and names the region.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));

    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();
        for record in [
            seeded_filter(
                "filter-c",
                "retail",
                "INCLUDE ItemID WHERE Items.GENRE IN (\"Comedy\")",
                Duration::ZERO,
            ),
            seeded_filter(
                "filter-a",
                "retail",
                "EXCLUDE ItemID WHERE Items.GENRE IN (\"Drama\")",
                Duration::ZERO,
            ),
            seeded_filter(
                "filter-b",
                "media",
                "EXCLUDE ItemID WHERE Interactions.EVENT_TYPE IN (\"click\")",
                // Still outstanding, so this row's status is the one the clock has not yet
                // made due.
                Duration::from_secs(600),
            ),
            seeded_filter(
                "filter-d",
                "games",
                "INCLUDE ItemID WHERE Items.GENRE IN (\"Puzzle\")",
                Duration::ZERO,
            ),
        ] {
            state.filters.insert(record.filter_arn.clone(), record);
        }
    }

    (engine, router)
}

/// Every seeded ARN, in the store's key order.
fn every_arn() -> Vec<String> {
    let mut arns: Vec<String> = ["filter-a", "filter-b", "filter-c", "filter-d"]
        .into_iter()
        .map(filter_arn)
        .collect();
    arns.sort();
    arns
}

/// A listing answers the stored filters the request asks about: every filter of the account
/// when it names no dataset group, and exactly the filters of the group it names when it
/// does.
#[tokio::test]
async fn a_listing_reports_the_stored_filters_the_request_asks_about() {
    let (engine, router) = seeded_router();

    // The rows differ in which parent they narrow to and how many filters that parent
    // holds — none, one, several — so the answer follows the store rather than a shape the
    // handler fixed.
    let rows: Vec<(&str, Option<String>, Vec<String>)> = vec![
        (
            "no dataset group named lists every filter",
            None,
            every_arn(),
        ),
        (
            "a dataset group holding several filters",
            Some(dataset_group_arn("retail")),
            vec![filter_arn("filter-a"), filter_arn("filter-c")],
        ),
        (
            "a dataset group holding one filter",
            Some(dataset_group_arn("media")),
            vec![filter_arn("filter-b")],
        ),
        (
            "a dataset group this account holds no filter for",
            Some(dataset_group_arn("absent")),
            vec![],
        ),
    ];

    let before = snapshot(&engine);
    for (case, group, expected) in rows {
        let mut request = json!({});
        if let Some(group) = group {
            request["datasetGroupArn"] = json!(group);
        }
        let (status, body) = call(&router, "ListFilters", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListFilters to answer 200, got {status} {body:?}"
        );
        let actual = listed_arns(&body);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the stored filters {expected:?}, got {actual:?}"
        );
        assert!(
            body.get("nextToken").is_none() || body["nextToken"].is_null(),
            "case {case:?}: a listing that fits in one page carries no token, got {body:?}"
        );
    }

    // A listing is a REPORT: the store is what it was before any of the reads ran.
    assert_eq!(
        snapshot(&engine),
        before,
        "a filter listing must leave the store exactly as it found it"
    );
}

/// Each summary reports the same properties of the filter that `DescribeFilter` reports for
/// it — a summary is a projection of the stored filter, not a second account of it.
#[tokio::test]
async fn each_summary_agrees_with_the_describe_of_the_same_filter() {
    let (_engine, router) = seeded_router();

    let (status, body) = call(&router, "ListFilters", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListFilters to answer 200, got {status} {body:?}"
    );

    // The members `FilterSummary` declares (`smithy_query(query="shape",
    // shape="FilterSummary")`), every one of them shared with `Filter`.
    const SUMMARY_MEMBERS: &[&str] = &[
        "name",
        "filterArn",
        "creationDateTime",
        "lastUpdatedDateTime",
        "datasetGroupArn",
        "failureReason",
        "status",
    ];

    let listed = body["Filters"]
        .as_array()
        .expect("the listing carries its filters")
        .clone();
    assert_eq!(
        listed.len(),
        every_arn().len(),
        "expected every seeded filter to be listed, got {listed:?}"
    );

    for summary in &listed {
        let arn = summary["filterArn"]
            .as_str()
            .expect("every summary names its filter");
        let (describe_status, described) =
            call(&router, "DescribeFilter", json!({ "filterArn": arn })).await;
        assert_eq!(
            describe_status, 200,
            "case {arn:?}: expected DescribeFilter to answer 200, got {describe_status} \
             {described:?}"
        );
        let filter = &described["filter"];
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                summary.get(member).unwrap_or(&Value::Null),
                filter.get(member).unwrap_or(&Value::Null),
                "case {arn:?}: expected the summary's {member} to be the described filter's \
                 {:?}, got {:?}",
                filter.get(member),
                summary.get(member)
            );
        }
        // A summary carries only the members the model declares for it — the filter's
        // expression belongs to the describe alone.
        let members = summary
            .as_object()
            .expect("a summary is a structure")
            .keys()
            .cloned()
            .collect::<Vec<String>>();
        for member in &members {
            assert!(
                SUMMARY_MEMBERS.contains(&member.as_str()),
                "case {arn:?}: a summary carries no {member}, got {members:?}"
            );
        }
    }
}

/// A page is `maxResults` entries long, and the `nextToken` it carries resumes the listing
/// after the last entry it emitted — so walking the pages visits every stored filter exactly
/// once and the walk terminates.
#[tokio::test]
async fn pages_of_every_size_walk_the_whole_collection_once() {
    let (_engine, router) = seeded_router();
    let expected = every_arn();

    // One row per page size across the class: smaller than the collection, a size it
    // divides evenly, one short of it, exactly it, and larger. The modelled range is
    // 1..100 (`ListFilters$maxResults`), and the collection holds four filters.
    for page_size in [1_i64, 2, 3, 4, 5, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // At most one request per filter plus the terminating one: a token that never ran
        // out would be a defect, not a slow walk.
        for _ in 0..=expected.len() {
            let mut request = json!({ "maxResults": page_size });
            if let Some(token) = token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let (status, body) = call(&router, "ListFilters", request).await;
            assert_eq!(
                status, 200,
                "case page size {page_size}: expected 200, got {status} {body:?}"
            );
            let page = listed_arns(&body);
            assert!(
                page.len() <= page_size as usize,
                "case page size {page_size}: a page holds at most that many filters, got \
                 {page:?}"
            );
            walked.extend(page);
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case page size {page_size}: the walk must terminate, got a token after {walked:?}"
        );
        assert_eq!(
            walked, expected,
            "case page size {page_size}: expected the walk to visit {expected:?} once, got \
             {walked:?}"
        );
    }
}

/// The narrowing and the paging hold TOGETHER: a page of a narrowed listing resumes within
/// that group's filters alone.
#[tokio::test]
async fn a_narrowed_listing_pages_within_the_group_it_names() {
    let (_engine, router) = seeded_router();
    let expected = vec![filter_arn("filter-a"), filter_arn("filter-c")];

    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..=expected.len() {
        let mut request = json!({
            "datasetGroupArn": dataset_group_arn("retail"),
            "maxResults": 1,
        });
        if let Some(token) = token.as_deref() {
            request["nextToken"] = json!(token);
        }
        let (status, body) = call(&router, "ListFilters", request).await;
        assert_eq!(
            status, 200,
            "case \"narrowed paging\": expected 200, got {status} {body:?}"
        );
        walked.extend(listed_arns(&body));
        token = body["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        walked, expected,
        "case \"narrowed paging\": expected the walk to visit {expected:?} once, got {walked:?}"
    );
}

/// A `nextToken` this listing did not issue is REFUSED with the modelled
/// `InvalidNextTokenException`, rather than read as "from the start".
#[tokio::test]
async fn a_token_this_listing_did_not_issue_is_refused() {
    let (_engine, router) = seeded_router();

    // The rows differ in HOW the token is unreadable: not the codec's encoding at all, an
    // encoding of another collection's cursor, and an empty cursor.
    let rows: Vec<(&str, String)> = vec![
        ("a token that is not this codec's", "not-a-token".to_string()),
        (
            "a token another listing of this service issued",
            encode_next_token("solutions", &filter_arn("filter-a")),
        ),
        ("an empty token", String::new()),
    ];

    for (case, token) in rows {
        let (status, body) = call(&router, "ListFilters", json!({ "nextToken": token })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the token to be refused with 400, got {status} {body:?}"
        );
        let code = body["__type"].as_str().unwrap_or_default();
        assert!(
            code.ends_with("InvalidNextTokenException"),
            "case {case:?}: expected InvalidNextTokenException, got {body:?}"
        );
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            crate::state::INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the service's invalid-token wording, got {body:?}"
        );
    }
}

/// What the whole store holds, as text, so a read can be shown to have changed nothing.
fn snapshot(engine: &Arc<engine::InMemoryEngine>) -> String {
    let state = service_state(&**engine).expect("the shared engine holds this state");
    let snapshot = format!("{:?}", *state.lock());
    snapshot
}
