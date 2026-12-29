// SPDX-License-Identifier: CC0-1.0

//! Every listing of this service takes its page size through ONE reading of `maxResults`.
//!
//! The rule this suite asserts: **a listing answers a request naming `maxResults` with at
//! most that many entries, and a request naming NONE with the largest page the member can
//! ask for** — the ceiling of the member's modelled range, which every listing of this
//! service shares even though their floors do not.
//!
//! Source for the ranges each row names: `smithy_query(query="operation",
//! operation="ListClusters,ListClusterSnapshots,ListPendingMaintenanceActions")` —
//! `ListClustersInput$maxResults` and `ListPendingMaintenanceActionsInput$maxResults` carry
//! `range(min: 1, max: 100)`, `ListClusterSnapshotsInput$maxResults` carries
//! `range(min: 20, max: 100)`.
//!
//! The rows span what the rule generalises over: which listing reads `maxResults`, which
//! collection it pages (clusters, snapshots), whether its walk skips records (the pending
//! listing reports only a resource that HAS something pending), and the floor its member's
//! modelled range publishes — so the reading cannot be changed for one listing alone.
//!
//! Nothing in this service SCHEDULES a maintenance action — the real service does that — so
//! the pending row writes the action it needs straight onto the cluster's own record
//! through the shared engine, the same store the handlers read, and then drives the listing
//! over the wire.
//!
//! Each suite in this crate carries its own request harness (see `all/cluster_lifecycle.rs`):
//! the helpers below are the local copy rather than a second implementation of anything the
//! service owns.

use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::ops::types::PendingMaintenanceActionDetails;
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every request here signs with.
const REGION: &str = "eu-west-1";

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

/// One emulator: the shared engine plus a router carrying only this service. The engine is
/// handed back too, because the pending row writes the record the listing then reports.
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

/// Send one request and return its status and parsed JSON body (`Value::Null` when the body
/// is empty).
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

/// Which collection a row's fixture fills, and therefore which listing pages it.
#[derive(Debug, Clone, Copy)]
enum Collection {
    /// `ListClusters`: one record per cluster, nothing filtered out.
    Clusters,
    /// `ListClusterSnapshots`: one record per snapshot of one cluster.
    Snapshots,
    /// `ListPendingMaintenanceActions`: one record per cluster that has an action pending.
    PendingActions,
}

/// One listing under test, as the shared page-size reading sees it.
struct Row {
    case: &'static str,
    /// The listing's HTTP path.
    path: &'static str,
    /// The output member carrying the page's entries, and the member identifying one.
    items_member: &'static str,
    id_member: &'static str,
    /// The inclusive bounds this listing's `maxResults` is modelled with, from the model.
    range: (i32, i32),
    collection: Collection,
}

/// The listings this service bounds, each with the modelled range of its own `maxResults`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "ListClusters",
            path: "/clusters",
            items_member: "clusters",
            id_member: "clusterArn",
            range: (1, 100),
            collection: Collection::Clusters,
        },
        Row {
            case: "ListClusterSnapshots",
            path: "/cluster-snapshots",
            items_member: "snapshots",
            id_member: "snapshotArn",
            range: (20, 100),
            collection: Collection::Snapshots,
        },
        Row {
            case: "ListPendingMaintenanceActions",
            path: "/pending-actions",
            items_member: "resourcePendingMaintenanceActions",
            id_member: "resourceArn",
            range: (1, 100),
            collection: Collection::PendingActions,
        },
    ]
}

/// Fill this row's collection with `records` records the listing reports, over a fresh
/// store, and hand back the emulator the listing is then driven through.
async fn arrange(row: &Row, records: usize) -> MultiServiceRouter {
    let case = row.case;
    let (router, engine) = emulator();
    match row.collection {
        Collection::Clusters => {
            for index in 0..records {
                create_cluster(&router, case, &format!("pagesize-{index}")).await;
            }
        }
        Collection::Snapshots => {
            let cluster_arn = create_cluster(&router, case, "pagesize-snapshots").await;
            for index in 0..records {
                create_snapshot(&router, case, &cluster_arn, &format!("pagesize-{index}")).await;
            }
        }
        Collection::PendingActions => {
            for index in 0..records {
                let cluster_arn = create_cluster(&router, case, &format!("pagesize-{index}")).await;
                schedule(&engine, case, &cluster_arn);
            }
            // One more cluster with nothing pending, so this listing's walk really has a
            // record to skip while it fills the page it was asked for.
            create_cluster(&router, case, "pagesize-nothing-pending").await;
        }
    }
    router
}

/// Fetch one page of `row`, which must answer 200, and return the identifiers it carried
/// together with its cursor. `max_results` is the value the request names, or `None` for a
/// request that does not name the member at all.
async fn page(
    router: &MultiServiceRouter,
    row: &Row,
    max_results: Option<i32>,
) -> (Vec<String>, Option<String>) {
    let case = row.case;
    let path = match max_results {
        None => row.path.to_string(),
        Some(size) => format!("{}?maxResults={size}", row.path),
    };
    let (status, response) = call(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?} / maxResults={max_results:?}: a listing answers 200, got {status} with \
         {response}"
    );
    let items = response[row.items_member]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} / maxResults={max_results:?}: the page must carry `{}`, got \
                 {response}",
                row.items_member
            )
        })
        .iter()
        .map(|item| {
            item[row.id_member]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?} / maxResults={max_results:?}: an entry must carry `{}`, \
                         got {item}",
                        row.id_member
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

#[tokio::test]
async fn every_listing_answers_an_absent_max_results_with_the_largest_page_its_member_allows() {
    for row in rows() {
        let case = row.case;
        let (floor, ceiling) = row.range;

        // The shared reading itself, against THIS listing's modelled range: a named value
        // is the page size, and an absent one is the ceiling of the range — the largest page
        // the member can ask for, which is the same value for every listing this serves.
        assert_eq!(
            state::page_size(None),
            ceiling as usize,
            "case {case:?}: a request naming no maxResults must be answered the largest page \
             the member can ask for ({ceiling}), got {}",
            state::page_size(None)
        );
        for named in [floor, (floor + ceiling) / 2, ceiling] {
            assert_eq!(
                state::page_size(Some(named)),
                named as usize,
                "case {case:?}: a request naming maxResults={named} must be answered at most \
                 that many entries, got {}",
                state::page_size(Some(named))
            );
        }

        // One record more than the smallest page this listing's member can ask for, so a
        // page of that floor really leaves a record over, while the whole fixture still
        // fits in the largest page.
        let records = floor as usize + 1;
        let router = arrange(&row, records).await;

        let (absent, absent_cursor) = page(&router, &row, None).await;
        assert_eq!(
            absent.len(),
            records,
            "case {case:?}: a request naming no maxResults must report all {records} records \
             of the fixture, got {absent:?}"
        );
        assert_eq!(
            absent_cursor, None,
            "case {case:?}: the whole fixture fits in that page, so it carries no cursor, got \
             {absent_cursor:?}"
        );

        // Naming the ceiling explicitly is the same request as naming nothing: that is the
        // default the absent member reads as.
        let (named_ceiling, named_ceiling_cursor) = page(&router, &row, Some(ceiling)).await;
        assert_eq!(
            named_ceiling, absent,
            "case {case:?}: maxResults={ceiling} must be answered exactly as a request naming \
             none, got {named_ceiling:?} against {absent:?}"
        );
        assert_eq!(
            named_ceiling_cursor, None,
            "case {case:?}: maxResults={ceiling} covers the whole fixture, so it carries no \
             cursor, got {named_ceiling_cursor:?}"
        );

        // And a named value below it still decides the page, so the default is a default and
        // not a clamp.
        let (named_floor, named_floor_cursor) = page(&router, &row, Some(floor)).await;
        assert_eq!(
            named_floor,
            absent[..floor as usize].to_vec(),
            "case {case:?}: maxResults={floor} must report the first {floor} records of the \
             walk, got {named_floor:?}"
        );
        assert!(
            named_floor_cursor.is_some(),
            "case {case:?}: maxResults={floor} leaves a record over, so the page must carry a \
             cursor, got {named_floor_cursor:?}"
        );
    }
}
