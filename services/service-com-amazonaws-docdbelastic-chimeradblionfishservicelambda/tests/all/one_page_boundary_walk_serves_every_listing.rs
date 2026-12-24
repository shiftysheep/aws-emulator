// SPDX-License-Identifier: CC0-1.0

//! Every listing of this service answers its page from ONE page-boundary walk.
//!
//! The rule these suites assert: **a paginated listing settles every record its walk
//! looks at, skips the records this request's filters exclude, and only then asks whether
//! the page is full — minting its cursor, under this listing's own tag, at the key of the
//! first record the request would have reported and had no room for.** The three listings
//! this service bounds (`ListClusters`, `ListClusterSnapshots`,
//! `ListPendingMaintenanceActions`) are driven through that one walk here, so the walk
//! cannot be changed for one of them alone.
//!
//! Source for the cursor's own half of the rule: `smithy_query(query="doc",
//! shape="ListClusterSnapshotsOutput", member="nextToken")` — "If there is no more data in
//! the responce, the nextToken will not be returned.", the same sentence carried by
//! `ListClustersOutput$nextToken` and `ListPendingMaintenanceActionsOutput$nextToken`.
//!
//! The rows span what the rule generalises over: which listing walks, which collection it
//! walks (clusters, snapshots), whether the walk skips records (the snapshot listing's
//! `clusterArn` filter, the pending listing's "has something pending"), and the page size
//! — the smallest page each listing's `maxResults` can ask for, and a larger one.
//!
//! Nothing in this service SCHEDULES a maintenance action — the real service does that —
//! so the pending row writes the action it needs straight onto the cluster's own record
//! through the shared engine, the same store the handlers read, and then drives the
//! listing over the wire.
//!
//! Each suite in this crate carries its own request harness (see
//! `all/cluster_lifecycle.rs`): the helpers below are the local copy rather than a second
//! implementation of anything the service owns.

use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::ops::types::PendingMaintenanceActionDetails;
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;

// The store-key accessor is the one the crate's test crate already exposes.
use crate::error_type_header_form::store_token_key;
use std::sync::Arc;

/// The region every suite here signs with.
const REGION: &str = "eu-west-1";

/// The status a cluster or a snapshot of this service settles on.
///
/// Source: `smithy_query(query="shape", shape="Status")` — `ACTIVE` is the value both
/// kinds carry once the clock-owed transition their minting call started is due.
const SETTLED_STATUS: &str = "ACTIVE";

/// The transient status the call that MINTS a cluster or a snapshot reports.
///
/// Source: `smithy_query(query="shape", shape="Status")` lists `CREATING`, which
/// `CreateCluster` and `CreateClusterSnapshot` mint in.
const CREATING: &str = "CREATING";

/// The inclusive bounds `ListClusters$maxResults` and
/// `ListPendingMaintenanceActions$maxResults` are modelled with.
///
/// Source: `smithy_query(query="operation", operation="ListClusters")` and
/// `…="ListPendingMaintenanceActions"` — both carry `range(min: 1, max: 100)`.
const CLUSTER_MAX_RESULTS_RANGE: (i32, i32) = (1, 100);

/// The inclusive bounds `ListClusterSnapshots$maxResults` is modelled with.
///
/// Source: `smithy_query(query="operation", operation="ListClusterSnapshots")` —
/// `maxResults` carries `range(min: 20, max: 100)`.
const SNAPSHOT_MAX_RESULTS_RANGE: (i32, i32) = (20, 100);

/// One maintenance action this service's model names, used as the thing that makes a
/// cluster qualify for the pending listing.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyAction` doc — "Valid actions are:
/// ENGINE_UPDATE ENGINE_UPGRADE SECURITY_UPDATE OS_UPDATE MASTER_USER_PASSWORD_UPDATE".
const PENDING_ACTION: &str = "OS_UPDATE";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service. The engine
/// is handed back too, because the suites read the stored records the handlers write.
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

/// Percent-encode one query value, the way an AWS SDK does: an ARN carries both `:` and
/// `/`, so neither may survive raw.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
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

/// Write one pending maintenance action onto the cluster's own record, as the service
/// publishes it: pending, with nothing opted in on it.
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

/// Every snapshot the store holds, in walk order, with the cluster it belongs to, the
/// status it carries and whether a change is still in flight.
fn stored_snapshots(engine: &engine::InMemoryEngine) -> Vec<(String, String, String, bool)> {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let guard = store.lock();
    guard
        .snapshots
        .iter()
        .map(|(arn, record)| {
            (
                arn.clone(),
                record.cluster_arn.clone(),
                record.status.clone(),
                record.change_in_flight_until.is_some(),
            )
        })
        .collect()
}

/// One listing under test, as the shared walk sees it.
struct Listing<'a> {
    case: &'a str,
    /// The listing's path, with the query the request carries beyond `maxResults`.
    path: &'a str,
    query: &'a str,
    /// The output member carrying the page's entries, and the member identifying one.
    items_member: &'a str,
    id_member: &'a str,
    /// The tag THIS listing stamps on the cursors it issues.
    tag: &'a str,
    page_size: i32,
    /// The keys the walk visits, in walk order: every record of the collection from the
    /// first one on, whether or not this request's filters select it.
    walked: Vec<String>,
    /// The keys this request's filters select, in walk order.
    selected: Vec<String>,
}

/// Fetch one page of `listing`, which must answer 200, and return the entry identifiers it
/// carried together with its cursor.
async fn fetch_page(
    router: &MultiServiceRouter,
    listing: &Listing<'_>,
    cursor: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let mut query = vec![format!("maxResults={}", listing.page_size)];
    if !listing.query.is_empty() {
        query.push(listing.query.to_string());
    }
    if let Some(token) = cursor {
        query.push(format!("nextToken={}", label(token)));
    }
    let path = format!("{}?{}", listing.path, query.join("&"));
    let (status, response) = call(router, "GET", &path, None).await;
    let case = listing.case;
    assert_eq!(
        status, 200,
        "case {case:?}: a listing answers 200, got {status} with {response}"
    );
    let items = response[listing.items_member]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the page must carry `{}`, got {response}",
                listing.items_member
            )
        })
        .iter()
        .map(|item| {
            item[listing.id_member]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: an entry must carry `{}`, got {item}",
                        listing.id_member
                    )
                })
                .to_string()
        })
        .collect();
    let next = response
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (items, next)
}

/// Assert the FIRST page of one listing: it reports the first `page_size` records this
/// request's filters SELECT, and its cursor is this listing's own tag at the key of the
/// next selected record — the first one the page had no room for, which the walk may only
/// have reached by carrying on past records the filters exclude. Returns that cursor.
async fn assert_first_page(
    router: &MultiServiceRouter,
    token_key: &state::PageTokenKey,
    listing: &Listing<'_>,
) -> String {
    let case = listing.case;
    let page_size = listing.page_size as usize;
    assert!(
        listing.selected.len() > page_size,
        "case {case:?}: the fixture must select more than one page of {page_size} records, \
         got {}",
        listing.selected.len()
    );

    let (items, cursor) = fetch_page(router, listing, None).await;
    assert_eq!(
        items,
        listing.selected[..page_size].to_vec(),
        "case {case:?}: the page must report the first {page_size} selected records in walk \
         order, got {items:?}"
    );
    let boundary = listing.selected[page_size].clone();
    let expected = state::encode_page_token(token_key, listing.tag, &boundary);
    assert_eq!(
        cursor.as_deref(),
        Some(expected.as_str()),
        "case {case:?}: the cursor must be this listing's tag at {boundary:?}, the first \
         selected record the page had no room for, got {cursor:?}"
    );
    expected
}

/// Assert the page `cursor` fetches: it opens at the record the cursor names and reports
/// the selection from there, carrying a cursor of its own only while further selected
/// records are left.
async fn assert_cursor_page(router: &MultiServiceRouter, listing: &Listing<'_>, cursor: &str) {
    let case = listing.case;
    let page_size = listing.page_size as usize;
    let remaining = &listing.selected[page_size..];
    let (rest, last_cursor) = fetch_page(router, listing, Some(cursor)).await;
    let expected = remaining[..remaining.len().min(page_size)].to_vec();
    assert_eq!(
        rest, expected,
        "case {case:?}: the page the cursor fetches must open at {:?} and report the \
         selection from there, got {rest:?}",
        remaining.first()
    );
    assert_eq!(
        last_cursor.is_some(),
        remaining.len() > page_size,
        "case {case:?}: a page carries a cursor only while further selected records are \
         left ({} remaining), got {last_cursor:?}",
        remaining.len()
    );
}

/// The records a page of `page_size` entries makes the walk VISIT: the selection it
/// reports, every record the filters excluded along the way, and the record its cursor
/// names. The records past that one were never looked at.
fn visited(listing: &Listing<'_>) -> Vec<String> {
    let boundary = &listing.selected[listing.page_size as usize];
    listing
        .walked
        .iter()
        .take_while(|key| *key != boundary)
        .chain(std::iter::once(boundary))
        .cloned()
        .collect()
}

#[tokio::test]
async fn the_cluster_listing_pages_through_the_shared_walk() {
    // The unfiltered listing: every cluster the walk reaches is reported, so the cursor
    // names the cluster right after the page. The rows are the smallest page the member
    // can ask for and a larger one, each over its own store, because the listing under
    // test must be the FIRST call to look at these clusters.
    for page_size in [CLUSTER_MAX_RESULTS_RANGE.0, 2] {
        let case = format!("ListClusters / maxResults {page_size}");
        let (router, engine) = emulator();
        for name in ["walkalpha", "walkbravo", "walkcharlie", "walkdelta"] {
            create_cluster(&router, &case, name).await;
        }
        let walked: Vec<String> = stored_clusters(&engine)
            .into_iter()
            .map(|(arn, status, in_flight)| {
                // The fixture really leaves a transition in flight, so the settle asserted
                // below is a change the listing itself made.
                assert_eq!(
                    status, CREATING,
                    "case {case:?}: the fixture must leave {arn} in {CREATING}, got {status:?}"
                );
                assert!(
                    in_flight,
                    "case {case:?}: the fixture must leave a transition in flight on {arn}"
                );
                arn
            })
            .collect();

        let listing = Listing {
            case: &case,
            path: "/clusters",
            query: "",
            items_member: "clusters",
            id_member: "clusterArn",
            tag: state::CLUSTERS_PAGE_TOKEN_TAG,
            page_size,
            walked: walked.clone(),
            selected: walked.clone(),
        };
        let cursor = assert_first_page(&router, &store_token_key(&engine), &listing).await;
        // Asserted BEFORE the cursor is followed: the next page visits records of its
        // own, so what THIS page left behind is only observable here.
        assert_visited_clusters_are_settled(&engine, &listing);
        assert_cursor_page(&router, &listing, &cursor).await;
    }
}

#[tokio::test]
async fn the_snapshot_listing_pages_through_the_shared_walk() {
    // The listing with filters: the cursor is minted at the first snapshot the request's
    // `clusterArn` filter SELECTS and the page had no room for, which the walk reaches
    // only by carrying on past the snapshots of the other cluster.
    let page_size = SNAPSHOT_MAX_RESULTS_RANGE.0;
    let case = format!("ListClusterSnapshots / clusterArn / maxResults {page_size}");
    let (router, engine) = emulator();
    let selected_cluster = create_cluster(&router, &case, "snapwalkone").await;
    let other_cluster = create_cluster(&router, &case, "snapwalktwo").await;
    // Two snapshots more than the smallest page the member can ask for on the cluster the
    // filter selects, so the walk really crosses a page boundary, and some on the other
    // cluster, so it has records to skip.
    for index in 0..(page_size + 2) {
        create_snapshot(
            &router,
            &case,
            &selected_cluster,
            &format!("snapwalkone-{index}"),
        )
        .await;
    }
    for index in 0..3 {
        create_snapshot(
            &router,
            &case,
            &other_cluster,
            &format!("snapwalktwo-{index}"),
        )
        .await;
    }

    // The walk order is read OFF the store rather than chosen: a snapshot ARN carries a
    // server-minted id, so which cluster's snapshots fall where is not the fixture's to
    // decide.
    let stored = stored_snapshots(&engine);
    let walked: Vec<String> = stored.iter().map(|(arn, ..)| arn.clone()).collect();
    let selected: Vec<String> = stored
        .iter()
        .filter(|(_, cluster, ..)| *cluster == selected_cluster)
        .map(|(arn, ..)| arn.clone())
        .collect();
    assert_eq!(
        selected.len(),
        page_size as usize + 2,
        "case {case:?}: the filter must select {} snapshots, got {}",
        page_size + 2,
        selected.len()
    );

    let listing = Listing {
        case: &case,
        path: "/cluster-snapshots",
        query: &format!("clusterArn={}", label(&selected_cluster)),
        items_member: "snapshots",
        id_member: "snapshotArn",
        tag: state::CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG,
        page_size,
        walked,
        selected,
    };
    let cursor = assert_first_page(&router, &store_token_key(&engine), &listing).await;

    // Every snapshot the walk looked at — the page, the ones the filter excluded along
    // the way, and the one the cursor names — is left settled, and the snapshots past it
    // keep the transition their minting call left on them. Asserted before the cursor is
    // followed, because the next page visits records of its own.
    let looked_at = visited(&listing);
    for (arn, _, status, in_flight) in stored_snapshots(&engine) {
        let expected_status = if looked_at.contains(&arn) {
            SETTLED_STATUS
        } else {
            CREATING
        };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected {arn} in {expected_status}, got {status:?}"
        );
        assert_eq!(
            in_flight,
            expected_status == CREATING,
            "case {case:?}: expected a change in flight on {arn} = {}, got {in_flight}",
            expected_status == CREATING
        );
    }

    assert_cursor_page(&router, &listing, &cursor).await;
}

#[tokio::test]
async fn the_pending_action_listing_pages_through_the_shared_walk() {
    // The listing that skips records by their own content: a cluster with nothing pending
    // contributes no entry, so the cursor names the next cluster that HAS something
    // pending, however many clusters the walk passed to reach it. The fixture schedules
    // an action on every other cluster in walk order, so an excluded cluster really sits
    // between the end of the page and the record the cursor names.
    let page_size = CLUSTER_MAX_RESULTS_RANGE.0;
    let case = format!("ListPendingMaintenanceActions / maxResults {page_size}");
    let (router, engine) = emulator();
    for name in ["pendalpha", "pendbravo", "pendcharlie", "penddelta", "pendecho"] {
        create_cluster(&router, &case, name).await;
    }
    let walked: Vec<String> = stored_clusters(&engine)
        .into_iter()
        .map(|(arn, ..)| arn)
        .collect();
    let selected: Vec<String> = walked
        .iter()
        .step_by(2)
        .map(|arn| {
            schedule(&engine, &case, arn);
            arn.clone()
        })
        .collect();
    assert_eq!(
        selected.len(),
        3,
        "case {case:?}: the fixture must schedule an action on three clusters, got {}",
        selected.len()
    );

    let listing = Listing {
        case: &case,
        path: "/pending-actions",
        query: "",
        items_member: "resourcePendingMaintenanceActions",
        id_member: "resourceArn",
        tag: state::PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
        page_size,
        walked,
        selected,
    };
    let cursor = assert_first_page(&router, &store_token_key(&engine), &listing).await;
    assert_visited_clusters_are_settled(&engine, &listing);
    assert_cursor_page(&router, &listing, &cursor).await;
}

/// Assert the walk settled every CLUSTER it looked at and left the ones past its cursor
/// carrying the transition their minting call started.
fn assert_visited_clusters_are_settled(engine: &engine::InMemoryEngine, listing: &Listing<'_>) {
    let case = listing.case;
    let looked_at = visited(listing);
    for (arn, status, in_flight) in stored_clusters(engine) {
        let expected_status = if looked_at.contains(&arn) {
            SETTLED_STATUS
        } else {
            CREATING
        };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected {arn} in {expected_status}, got {status:?}"
        );
        assert_eq!(
            in_flight,
            expected_status == CREATING,
            "case {case:?}: expected a change in flight on {arn} = {}, got {in_flight}",
            expected_status == CREATING
        );
    }
}
