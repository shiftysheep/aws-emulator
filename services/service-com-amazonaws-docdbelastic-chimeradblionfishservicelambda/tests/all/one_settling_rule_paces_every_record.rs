// SPDX-License-Identifier: CC0-1.0

//! The one rule that decides whether a stored transition is MATERIALISED, driven through
//! an operation of every record kind this store holds.
//!
//! The rule this suite asserts: **whether a record's pending status transition is
//! completed is decided from the single instant that record carries** — a call that
//! REPORTS the record completes the move however soon it looks, a call that ACTS on it
//! completes the move once that instant has passed and meets the transient status until
//! then — **and that decision is the same for every kind of resource this store holds.**
//! Only WHAT the completed move writes is per kind: a cluster's settled status is fanned
//! out over every shard it owns, a snapshot settles `ACTIVE`.
//!
//! The rows span what the rule generalises over: the record kind the call reaches (an
//! elastic cluster, a cluster snapshot) and which of the two decisions the calling
//! operation asks for (a report, an action).
//!
//! Each suite in this crate carries its own request harness (see
//! `all/cluster_lifecycle.rs`): the helpers below are the local copy rather than a second
//! implementation of anything the service owns.

use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every suite here signs with.
const REGION: &str = "eu-west-1";

/// The `Status` values this suite names.
///
/// Source: `smithy_query(query="shape", shape="Status")` lists `CREATING`, `ACTIVE`,
/// `STOPPING` and `COPYING` among the modelled values.
const CREATING: &str = "CREATING";
const ACTIVE: &str = "ACTIVE";
const STOPPING: &str = "STOPPING";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service. The engine
/// is handed back too, because the suites read the STORED record the handlers write,
/// which is how a settle a call made without reporting the record is observed.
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

/// Percent-encode one `@httpLabel` value, the way an AWS SDK does: a label is a single
/// path segment and an ARN carries both `:` and `/`, so neither may survive raw.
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

/// The string member `name` of `value`, or a panic naming the case.
fn member(case: &str, value: &Value, name: &str) -> String {
    value[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no string {name} in {value}"))
        .to_string()
}

/// The wire error code of an error response (`__type`, bare or namespaced).
fn error_code(body: &Value) -> String {
    let raw = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// `POST /cluster` — one cluster, as the minting call projected it.
async fn create_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let body = json!({
        "clusterName": name,
        "authType": "PLAIN_TEXT",
        "adminUserName": "admin",
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 1,
    });
    let (status, response) = call(router, "POST", "/cluster", Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCluster must answer 200, got {status} with {response}"
    );
    response["cluster"].clone()
}

/// One record kind this store settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A `ClusterRecord`, reached by `GetCluster` and acted on by `StopCluster`.
    Cluster,
    /// A `SnapshotRecord`, reached by `GetClusterSnapshot` and acted on by
    /// `CopyClusterSnapshot`.
    Snapshot,
}

/// Every record kind this store persists with a status of its own. Source: the resources
/// this service's model defines (`smithy_query(query="digest")` binds its reads and writes
/// to a `Cluster` and a `ClusterSnapshot`, and to nothing else that carries a `Status`).
const KINDS: &[Kind] = &[Kind::Cluster, Kind::Snapshot];

/// Mint one record of this kind and answer its ARN, without waiting for anything: the
/// transition a mint starts is owed from the moment the minting call answers.
async fn mint(router: &MultiServiceRouter, case: &str, kind: Kind, tag: &str) -> String {
    let cluster = create_cluster(router, case, &format!("settle{tag}")).await;
    assert_eq!(
        cluster["status"].as_str(),
        Some(CREATING),
        "case {case:?}: expected the mint to report {CREATING}, got {cluster}"
    );
    let cluster_arn = member(case, &cluster, "clusterArn");
    match kind {
        Kind::Cluster => cluster_arn,
        Kind::Snapshot => {
            let body = json!({"clusterArn": cluster_arn, "snapshotName": format!("snap-{tag}")});
            let (status, response) = call(router, "POST", "/cluster-snapshot", Some(body)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateClusterSnapshot must answer 200, got {status} with \
                 {response}"
            );
            assert_eq!(
                response["snapshot"]["status"].as_str(),
                Some(CREATING),
                "case {case:?}: expected the mint to report {CREATING}, got {response}"
            );
            member(case, &response["snapshot"], "snapshotArn")
        }
    }
}

/// Make the REPORTING call of this kind and answer the status it reported.
async fn report(router: &MultiServiceRouter, case: &str, kind: Kind, arn: &str) -> String {
    let (path, envelope) = match kind {
        Kind::Cluster => (format!("/cluster/{}", label(arn)), "cluster"),
        Kind::Snapshot => (format!("/cluster-snapshot/{}", label(arn)), "snapshot"),
    };
    let (status, response) = call(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read of {arn} must answer 200, got {status} with {response}"
    );
    member(case, &response[envelope], "status")
}

/// Make a call of this kind that ACTS on the record — never one that reports it — and
/// answer its HTTP status and body.
///
/// `StopCluster` is admitted only from the settled available status, and
/// `CopyClusterSnapshot` reads the source snapshot to build the copy from it; neither
/// projects the record it acted on, so what each left behind is read from the store.
async fn act(router: &MultiServiceRouter, kind: Kind, arn: &str, tag: &str) -> (u16, Value) {
    match kind {
        Kind::Cluster => {
            let path = format!("/cluster/{}/stop", label(arn));
            call(router, "POST", &path, None).await
        }
        Kind::Snapshot => {
            let path = format!("/cluster-snapshot/{}/copy", label(arn));
            let body = json!({"targetSnapshotName": format!("copy-{tag}")});
            call(router, "POST", &path, Some(body)).await
        }
    }
}

/// The status, and whether a change is still in flight, of one record AS STORED — the
/// record every handler reads, rather than a projection one of them answered with.
fn stored(engine: &engine::InMemoryEngine, case: &str, kind: Kind, arn: &str) -> (String, bool) {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let guard = store.lock();
    match kind {
        Kind::Cluster => {
            let record = guard.clusters.get(arn).unwrap_or_else(|| {
                panic!("case {case:?}: the cluster {arn} must be in the store")
            });
            (
                record.status.clone(),
                record.change_in_flight_until.is_some(),
            )
        }
        Kind::Snapshot => {
            let record = guard.snapshots.get(arn).unwrap_or_else(|| {
                panic!("case {case:?}: the snapshot {arn} must be in the store")
            });
            (
                record.status.clone(),
                record.change_in_flight_until.is_some(),
            )
        }
    }
}

#[tokio::test]
async fn a_reporting_read_settles_the_record_whichever_kind_it_is() {
    // The reporting half of the rule, for every record kind: the mint leaves the record
    // in its transient status carrying the change, and the FIRST read — however soon it
    // looks — both reports the settled status and leaves the stored record in it with no
    // change in flight.
    let (router, engine) = emulator();
    for (index, kind) in KINDS.iter().enumerate() {
        let case = format!("a {kind:?} record read back by the call that reports it");
        let arn = mint(&router, &case, *kind, &format!("report{index}")).await;

        let (status, in_flight) = stored(&engine, &case, *kind, &arn);
        assert_eq!(
            status, CREATING,
            "case {case:?}: expected the mint to store {CREATING}, got {status:?}"
        );
        assert!(
            in_flight,
            "case {case:?}: expected the mint to leave the change it started on the record, \
             but the stored record carries none in {status:?}"
        );

        let reported = report(&router, &case, *kind, &arn).await;
        assert_eq!(
            reported, ACTIVE,
            "case {case:?}: expected the first read to report {ACTIVE}, got {reported:?}"
        );

        let (status, in_flight) = stored(&engine, &case, *kind, &arn);
        assert_eq!(
            status, ACTIVE,
            "case {case:?}: expected the read to leave the stored record in {ACTIVE}, got \
             {status:?}"
        );
        assert!(
            !in_flight,
            "case {case:?}: expected the read to leave no change in flight, but the stored \
             record still carries one in {status:?}"
        );
    }
}

#[tokio::test]
async fn an_acting_call_settles_a_record_whose_change_has_fallen_due_whichever_kind_it_is() {
    // The acting half of the rule, for every record kind: the change a mint starts is due
    // the instant the minting call answers, so the next call to ACT on the record settles
    // it and is then judged against the settled status — a stop of the cluster is admitted
    // (it is refused from any other status) and a copy of the snapshot reads a source the
    // store is left holding as settled, though neither call reported the record.
    let (router, engine) = emulator();
    for (index, kind) in KINDS.iter().enumerate() {
        let case = format!("a {kind:?} record reached by a call that acts on it");
        let tag = format!("act{index}");
        let arn = mint(&router, &case, *kind, &tag).await;

        let (status, response) = act(&router, *kind, &arn, &tag).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the acting call must be accepted once the change has fallen due, \
             got {status} with {response}"
        );

        // What the acting call left on the record it acted on: the cluster carries the
        // stop's own transition, which only a settled cluster could have been given; the
        // snapshot is simply left settled, because a copy starts no transition on its
        // source.
        let expected = match kind {
            Kind::Cluster => (STOPPING, true),
            Kind::Snapshot => (ACTIVE, false),
        };
        let (status, in_flight) = stored(&engine, &case, *kind, &arn);
        assert_eq!(
            status, expected.0,
            "case {case:?}: expected the acting call to leave the stored record in {}, got \
             {status:?}",
            expected.0
        );
        assert_eq!(
            in_flight, expected.1,
            "case {case:?}: expected change-in-flight {} after the acting call, got {in_flight} \
             with the record in {status:?}",
            expected.1
        );
    }
}

#[tokio::test]
async fn an_acting_call_meets_the_transient_status_while_the_change_is_still_in_flight() {
    // The other arm of the same branch: a change that has NOT fallen due is not
    // materialised for a call that acts, so that call meets the transient status and the
    // refusal states it. Only a cluster appears here, because every transition a snapshot
    // takes is started by the call that MINTS it and such a change is due as soon as that
    // call answers, so no snapshot this service stores is ever carrying one that is not.
    let (router, engine) = emulator();
    let case = "a cluster whose stop is still in flight";
    let cluster_arn = mint(&router, case, Kind::Cluster, "inflight").await;
    let reported = report(&router, case, Kind::Cluster, &cluster_arn).await;
    assert_eq!(
        reported, ACTIVE,
        "case {case:?}: the setup read must settle the cluster, got {reported:?}"
    );

    let path = format!("/cluster/{}/stop", label(&cluster_arn));
    let (status, response) = call(&router, "POST", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the stop that starts the change must answer 200, got {status} with \
         {response}"
    );
    assert_eq!(
        response["cluster"]["status"].as_str(),
        Some(STOPPING),
        "case {case:?}: the acting call reports the transition in flight, got {response}"
    );

    let path = format!("/cluster/{}", label(&cluster_arn));
    let (status, refused) = call(&router, "DELETE", &path, None).await;
    assert_eq!(
        status, 400,
        "case {case:?}: deleting a cluster whose stop is in flight must answer HTTP 400, got \
         {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {refused}"
    );
    assert_eq!(
        refused["message"].as_str(),
        Some(format!("Can't delete the cluster because it is in {STOPPING} state.").as_str()),
        "case {case:?}: the refusal must name the transient status the record is stored in, \
         got {refused}"
    );

    let (status, in_flight) = stored(&engine, case, Kind::Cluster, &cluster_arn);
    assert_eq!(
        status, STOPPING,
        "case {case:?}: the refused delete must leave the record in {STOPPING}, got {status:?}"
    );
    assert!(
        in_flight,
        "case {case:?}: the change must still be in flight after the refusal, but the stored \
         record carries none in {status:?}"
    );
}
