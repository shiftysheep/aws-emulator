// SPDX-License-Identifier: CC0-1.0

//! How far a paginated listing's walk REACHES is decided by the SELECTION, not by
//! `maxResults`.
//!
//! The rule these suites assert: **a listing's walk reaches the records from the start of
//! its page up to and INCLUDING the first record the request's filters select and the page
//! has no room for, and no record past that one** — so a filter narrows which records a
//! page REPORTS, never how far the walk must reach, and a request whose filters select
//! nothing reaches the END of the collection, reports an empty page and mints no cursor,
//! however small a page it asked for.
//!
//! Source for the rule: `smithy_query(query="doc", shape="ListClustersOutput",
//! member="nextToken")` — "If there is no more data in the responce, the `nextToken` will
//! not be returned.", the same sentence carried by `ListClusterSnapshotsOutput$nextToken`
//! and `ListPendingMaintenanceActionsOutput$nextToken`. Minting a cursor only while
//! matching data is left means deciding whether a further record QUALIFIES, and the
//! records the filters exclude lie between the end of the page and that one.
//!
//! The reach is observed through the settle every visited record is owed (the sibling
//! suite `listing_walks_settle_every_record_they_visit.rs` asserts that rule itself): a
//! record the walk looked at is left in the settled status, and one it never reached keeps
//! the transition its minting call started. The neighbouring halves are stated elsewhere:
//! `filtered_listing_cursor_means_more_data.rs` that a cursor is minted only from a
//! selected record, and `one_page_boundary_walk_serves_every_listing.rs` that every
//! listing of this service pages through this one walk; what this suite adds is the
//! FRONTIER — exactly how far that walk reaches for a given selection and page size.
//!
//! The rows span what the rule generalises over: which listing walks
//! (`ListPendingMaintenanceActions` over the clusters, `ListClusterSnapshots` over the
//! snapshots), how many records the filters select (none, one, two, every one of them),
//! where in walk order they sit (first, middle, last), and the page size (each listing's
//! smallest modelled `maxResults`, one in between, and the largest).
//!
//! Each suite in this crate carries its own request harness (see
//! `all/cluster_lifecycle.rs`): the helpers below are the local copy rather than a second
//! implementation of anything the service owns.

use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::ops::types::PendingMaintenanceActionDetails;
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

// The store-key accessor and the query encoder are the ones this crate's test target
// already exposes.
use crate::error_type_header_form::{label, store_token_key};

/// The region every suite here signs with.
const REGION: &str = "ap-south-1";

/// The status a cluster or a snapshot of this service settles on.
///
/// Source: `smithy_query(query="shape", shape="Status")` — `ACTIVE` is the value both
/// kinds carry once the transition their minting call started is materialised.
const SETTLED_STATUS: &str = "ACTIVE";

/// The transient status the call that MINTS a cluster or a snapshot reports.
///
/// Source: `smithy_query(query="shape", shape="Status")` lists `CREATING`, which
/// `CreateCluster` and `CreateClusterSnapshot` mint in.
const CREATING: &str = "CREATING";

/// The inclusive bounds `ListPendingMaintenanceActions$maxResults` is modelled with.
///
/// Source: `smithy_query(query="operation", operation="ListPendingMaintenanceActions")` —
/// `maxResults` carries `range(min: 1, max: 100)`.
const PENDING_MAX_RESULTS_RANGE: (i32, i32) = (1, 100);

/// The smallest page `ListClusterSnapshots$maxResults` can ask for.
///
/// Source: `smithy_query(query="operation", operation="ListClusterSnapshots")` —
/// `maxResults` carries `range(min: 20, max: 100)`.
const SNAPSHOT_MIN_MAX_RESULTS: i32 = 20;

/// The value `snapshotType` names for the snapshots the service takes on a schedule of
/// its own, which no request of this emulator mints — so it selects nothing here.
///
/// Source: `smithy_query(query="shape", shape="SnapshotType")` — `MANUAL` / `AUTOMATED`.
const SNAPSHOT_TYPE_RESERVED: &str = "AUTOMATED";

/// One maintenance action this service's model names, used as the thing that makes a
/// cluster qualify for the pending listing.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyAction` doc — "Valid actions are:
/// ENGINE_UPDATE ENGINE_UPGRADE SECURITY_UPDATE OS_UPDATE MASTER_USER_PASSWORD_UPDATE".
const PENDING_ACTION: &str = "SECURITY_UPDATE";

/// How many clusters the pending rows hold: enough for a selection to sit at the start,
/// the middle and the end of the walk with excluded records on either side.
const CLUSTER_COUNT: usize = 5;

/// How many snapshots the snapshot rows hold: two more than the smallest page that
/// listing's `maxResults` can ask for, so a walk bounded by the page rather than by the
/// selection would leave the tail of the collection untouched.
const SNAPSHOT_COUNT: usize = SNAPSHOT_MIN_MAX_RESULTS as usize + 2;

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service. The engine is
/// handed back too, because the suites read the stored records the handlers write.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` when the
/// body is empty).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
        .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
        .header("authorization", authorization())
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{method} {path}: body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Create one cluster, which must succeed, and return its `clusterArn`.
async fn create_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call(
        router,
        "POST",
        "/cluster",
        Some(json!({
            "clusterName": name,
            "authType": "PLAIN_TEXT",
            "adminUserName": "admin",
            "adminUserPassword": "Secret123!",
            "shardCapacity": 2,
            "shardCount": 1,
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture cluster {name:?} must be created, got {status} with {response}"
    );
    response["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no clusterArn in {response}"))
        .to_string()
}

/// Take a snapshot of `cluster_arn` under `name`, which must succeed.
async fn create_snapshot(router: &MultiServiceRouter, case: &str, cluster_arn: &str, name: &str) {
    let (status, response) = call(
        router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": cluster_arn, "snapshotName": name})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture snapshot {name:?} must be created, got {status} with \
         {response}"
    );
}

/// Write one pending maintenance action onto a cluster's own record, as the service
/// publishes it: pending, with nothing opted in on it.
///
/// Nothing in this emulator SCHEDULES a maintenance action — the real service does that —
/// so the selection the pending listing walks is written straight onto the record the
/// handlers read, through the shared engine.
fn schedule(engine: &engine::InMemoryEngine, case: &str, cluster_arn: &str) {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(cluster_arn)
        .unwrap_or_else(|| panic!("case {case:?}: the cluster {cluster_arn} must be in the store"));
    record.pending_maintenance_actions = vec![PendingMaintenanceActionDetails {
        action: PENDING_ACTION.to_string(),
        auto_applied_after_date: None,
        forced_apply_date: None,
        opt_in_status: None,
        current_apply_date: None,
        description: Some(format!("{PENDING_ACTION} is pending for this cluster")),
    }];
}

/// Every cluster the store holds, in the order the listings walk them, with the status it
/// carries and whether a change is still in flight.
fn stored_clusters(engine: &engine::InMemoryEngine) -> Vec<(String, String, bool)> {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let guard = store.lock();
    guard
        .clusters
        .iter()
        .map(|(arn, record)| {
            (
                arn.clone(),
                record.status.clone(),
                record.change_in_flight_until.is_some(),
            )
        })
        .collect()
}

/// The same, for the snapshots.
fn stored_snapshots(engine: &engine::InMemoryEngine) -> Vec<(String, String, bool)> {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let guard = store.lock();
    guard
        .snapshots
        .iter()
        .map(|(arn, record)| {
            (
                arn.clone(),
                record.status.clone(),
                record.change_in_flight_until.is_some(),
            )
        })
        .collect()
}

/// The keys of a collection in walk order, asserting first that every record of it still
/// carries the transition its minting call started — so a settle observed afterwards is a
/// change the listing under test made.
fn walk_order(case: &str, records: Vec<(String, String, bool)>) -> Vec<String> {
    records
        .into_iter()
        .map(|(key, status, in_flight)| {
            assert_eq!(
                status, CREATING,
                "case {case:?}: the fixture must leave {key} in {CREATING}, got {status:?}"
            );
            assert!(
                in_flight,
                "case {case:?}: the fixture must leave a transition in flight on {key}, but it \
                 carries none in {status:?}"
            );
            key
        })
        .collect()
}

/// How far the walk REACHES, as the rule states it: the records from the start of the page
/// up to and including the first record the filters SELECT and the page had no room for,
/// or the whole collection when there is no such record.
///
/// Returned as a COUNT of records from the start of `walked`, which is what the settle
/// below is asserted against.
fn reach(case: &str, walked: &[String], selected: &[String], page_size: usize) -> usize {
    match selected.get(page_size) {
        Some(boundary) => {
            let at = walked
                .iter()
                .position(|key| key == boundary)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the boundary {boundary} must be one of {walked:?}")
                });
            at + 1
        }
        None => walked.len(),
    }
}

/// Assert the walk of one row left exactly the records it reached settled, and every
/// record past them carrying the transition its minting call started.
fn assert_reach(
    case: &str,
    stored: Vec<(String, String, bool)>,
    walked: &[String],
    reached: usize,
) {
    for (index, (key, status, in_flight)) in stored.into_iter().enumerate() {
        let expected = if index < reached {
            SETTLED_STATUS
        } else {
            CREATING
        };
        assert_eq!(
            key, walked[index],
            "case {case:?}: the walk order must not change under the listing, expected \
             {} at {index}, got {key}",
            walked[index]
        );
        assert_eq!(
            status, expected,
            "case {case:?}: the walk reaches {reached} of {} records, so {key} at {index} must \
             be in {expected}, got {status:?}",
            walked.len()
        );
        assert_eq!(
            in_flight,
            expected == CREATING,
            "case {case:?}: expected a change in flight on {key} at {index} = {}, got {in_flight}",
            expected == CREATING
        );
    }
}

/// Read one page: the identifiers of the entries it carried and its cursor.
async fn fetch_page(
    router: &MultiServiceRouter,
    case: &str,
    path: &str,
    items_member: &str,
    id_member: &str,
) -> (Vec<String>, Option<String>) {
    let (status, response) = call(router, "GET", path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a listing answers 200, got {status} with {response}"
    );
    let items = response[items_member]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the response must carry `{items_member}`, got {response}")
        })
        .iter()
        .map(|item| {
            item[id_member]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an entry must carry `{id_member}`, got {item}")
                })
                .to_string()
        })
        .collect();
    let cursor = response
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (items, cursor)
}

#[tokio::test]
async fn the_pending_action_walk_reaches_past_every_cluster_it_excludes() {
    // One row per shape of selection the rule generalises over, each over its own store:
    // the listing under test must be the FIRST call to look at these clusters, so what it
    // leaves behind is its own doing. The indices are positions in WALK order, which is
    // read off the store rather than chosen — a cluster ARN carries a server-minted id.
    let rows: Vec<(&str, &[usize], i32)> = vec![
        (
            "nothing pending anywhere, one record per page",
            &[],
            PENDING_MAX_RESULTS_RANGE.0,
        ),
        (
            "nothing pending anywhere, the largest page the model allows",
            &[],
            PENDING_MAX_RESULTS_RANGE.1,
        ),
        (
            "only the last cluster in walk order pending",
            &[4],
            PENDING_MAX_RESULTS_RANGE.0,
        ),
        (
            "only a middle cluster pending",
            &[2],
            PENDING_MAX_RESULTS_RANGE.0,
        ),
        (
            "the first two clusters pending, one record per page",
            &[0, 1],
            PENDING_MAX_RESULTS_RANGE.0,
        ),
        (
            "the first and the last cluster pending, one record per page",
            &[0, 4],
            PENDING_MAX_RESULTS_RANGE.0,
        ),
        (
            "every cluster pending, one record per page",
            &[0, 1, 2, 3, 4],
            PENDING_MAX_RESULTS_RANGE.0,
        ),
        (
            "every cluster pending, three records per page",
            &[0, 1, 2, 3, 4],
            3,
        ),
    ];

    for (case, pending, max_results) in rows {
        let (router, engine) = emulator();
        for index in 0..CLUSTER_COUNT {
            create_cluster(&router, case, &format!("reachcluster{index}")).await;
        }
        let walked = walk_order(case, stored_clusters(&engine));
        assert_eq!(
            walked.len(),
            CLUSTER_COUNT,
            "case {case:?}: the fixture must hold {CLUSTER_COUNT} clusters, got {}",
            walked.len()
        );
        let selected: Vec<String> = pending
            .iter()
            .map(|index| {
                let arn = walked[*index].clone();
                schedule(&engine, case, &arn);
                arn
            })
            .collect();

        let page_size = max_results as usize;
        let (items, cursor) = fetch_page(
            &router,
            case,
            &format!("/pending-actions?maxResults={max_results}"),
            "resourcePendingMaintenanceActions",
            "resourceArn",
        )
        .await;
        // The page reports the selection the page has room for, and carries a cursor only
        // while a further SELECTED record is left — so the walk's reach below cannot pass
        // on a listing that quietly stopped filtering or stopped paging.
        let expected_items = selected[..page_size.min(selected.len())].to_vec();
        assert_eq!(
            items, expected_items,
            "case {case:?}: the page must report {expected_items:?}, got {items:?}"
        );
        let expected_cursor = selected.get(page_size).map(|boundary| {
            state::encode_page_token(
                &store_token_key(&engine),
                state::PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
                boundary,
            )
        });
        assert_eq!(
            cursor, expected_cursor,
            "case {case:?}: the cursor must name {:?}, the first selected cluster the page had \
             no room for, got {cursor:?}",
            selected.get(page_size)
        );

        let reached = reach(case, &walked, &selected, page_size);
        assert_reach(case, stored_clusters(&engine), &walked, reached);
    }
}

#[tokio::test]
async fn the_snapshot_walk_reaches_the_whole_collection_when_its_filters_select_nothing() {
    // The same rule in the sibling walk, over the other collection this service pages: a
    // request whose filters select nothing is answered an empty page with no cursor, and
    // the walk behind that answer reached every snapshot the store holds — whichever
    // filter emptied the selection. The store holds MORE snapshots than the page can
    // carry, so a walk that stopped at the page would leave the tail of it untouched.
    let absent_cluster = format!(
        "arn:aws:docdb-elastic:{REGION}:000000000000:cluster/\
         00000000-0000-0000-0000-000000000000"
    );
    let rows: Vec<(&str, String)> = vec![
        (
            "snapshotType the service reserves for its own schedule",
            format!("snapshotType={SNAPSHOT_TYPE_RESERVED}"),
        ),
        (
            "clusterArn of a cluster this store does not hold",
            format!("clusterArn={}", label(&absent_cluster)),
        ),
    ];

    for (case, filter) in rows {
        let (router, engine) = emulator();
        let cluster = create_cluster(&router, case, "reachsnapshots").await;
        for index in 0..SNAPSHOT_COUNT {
            create_snapshot(&router, case, &cluster, &format!("reach-snap-{index}")).await;
        }
        let walked = walk_order(case, stored_snapshots(&engine));
        assert_eq!(
            walked.len(),
            SNAPSHOT_COUNT,
            "case {case:?}: the fixture must hold {SNAPSHOT_COUNT} snapshots, got {}",
            walked.len()
        );

        let (items, cursor) = fetch_page(
            &router,
            case,
            &format!("/cluster-snapshots?maxResults={SNAPSHOT_MIN_MAX_RESULTS}&{filter}"),
            "snapshots",
            "snapshotArn",
        )
        .await;
        assert!(
            items.is_empty(),
            "case {case:?}: the filter selects nothing, so the page must be empty, got {items:?}"
        );
        assert_eq!(
            cursor, None,
            "case {case:?}: no selected snapshot is left, so no cursor is minted, got {cursor:?}"
        );

        assert_reach(case, stored_snapshots(&engine), &walked, walked.len());
    }
}
