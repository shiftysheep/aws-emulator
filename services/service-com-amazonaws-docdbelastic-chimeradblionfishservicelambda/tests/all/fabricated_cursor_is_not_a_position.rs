// SPDX-License-Identifier: CC0-1.0

//! A `nextToken` a CALLER wrote names no position in a listing's walk.
//!
//! The rule this suite asserts: **a paginated read resumes only from a `nextToken` the
//! service itself issued for THAT listing; every other value — including one carrying the
//! listing's own cursor tag over a key of the caller's choosing — is a refused request,
//! HTTP 400 `ValidationException` worded as this service words a rejected request value,
//! rather than an arbitrary start key or a silently empty page.**
//!
//! Source: `smithy_query(query="shape", shape="PaginationToken")` — the member is the
//! "token or cursor used in paginated operations", which "the service returns results
//! from where the previous response left off" for, so the only values it names a position
//! for are the ones that listing itself returned.
//!
//! The sibling suite `pagination_cursor_rule` spans the forms a token takes that are not
//! this service's cursors at all — not hex, an untagged payload, a near-miss tag, a
//! re-spelling. This one spans the forms that LOOK like this listing's own cursors: the
//! cursor tag of each listing is a public constant and the key a cursor names is a value a
//! caller holds already, so a caller can spell out a token carrying the right tag over any
//! key it likes, and the one part it cannot compute is the authenticator the issuing store
//! puts in front. The table below therefore spans every paginated operation this service
//! bounds, every part of a cursor a caller can supply itself (no authenticator, one of
//! zeros, one borrowed off an issued cursor, one another store of this service computed),
//! and keys spanning what it can name — a key no record holds, the key of a record this
//! service really holds (the "resume wherever I say" case), a key sorting past every
//! record, and the empty key.

// The emulator, the query-value encoder, the request sender and the `CreateCluster` body
// this suite drives are the ones the crate's test crate already exposes, rather than a
// further copy of each.
use crate::error_type_header_form::{
    answer, emulator_with_engine, error_code, label, minimal_create, store_token_key,
};
use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;

/// Every paginated list operation of this service: its name, its path, the output member
/// carrying the page's items, and the tag its cursors carry.
///
/// Source: `smithy_query(query="digest")` — these are the three operations carrying
/// `paginated(inputToken: nextToken, outputToken: nextToken)`.
const LIST_OPERATIONS: &[(&str, &str, &str, &str)] = &[
    (
        "ListClusters",
        "/clusters",
        "clusters",
        state::CLUSTERS_PAGE_TOKEN_TAG,
    ),
    (
        "ListClusterSnapshots",
        "/cluster-snapshots",
        "snapshots",
        state::CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG,
    ),
    (
        "ListPendingMaintenanceActions",
        "/pending-actions",
        "resourcePendingMaintenanceActions",
        state::PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
    ),
];

/// The authenticator bytes a cursor this service issued carries in front of its cursor: the
/// one part of a token a caller cannot compute, and so the part a fabrication has to borrow.
fn authenticator_of(token: &str) -> Vec<u8> {
    let bytes = ::hex::decode(token).expect("a cursor this service issued is hex");
    bytes
        .get(..state::AUTHENTICATOR_BYTES)
        .expect("a cursor this service issued opens with its authenticator")
        .to_vec()
}

/// A token spelled the way this service spells a cursor — authenticator bytes, tag, then key
/// — out of parts the CALLER chose.
fn written_token(authenticator: &[u8], tag: &str, key: &str) -> String {
    let mut bytes = authenticator.to_vec();
    bytes.extend_from_slice(format!("{tag}{key}").as_bytes());
    ::hex::encode(bytes)
}

/// Create a cluster that must succeed and return its ARN.
async fn create_cluster(router: &MultiServiceRouter, name: &str) -> String {
    let (status, _, response) = answer(router, "POST", "/cluster", Some(minimal_create(name))).await;
    assert_eq!(
        status, 200,
        "case {name:?}: the fixture cluster must be created, got {status} with {response}"
    );
    response["cluster"]["clusterArn"]
        .as_str()
        .expect("the created cluster carries its ARN")
        .to_string()
}

/// Snapshot `cluster_arn` under `name` and return the new snapshot's ARN.
async fn create_snapshot(router: &MultiServiceRouter, cluster_arn: &str, name: &str) -> String {
    let (status, _, response) = answer(
        router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": cluster_arn, "snapshotName": name})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: the fixture snapshot must be created, got {status} with {response}"
    );
    response["snapshot"]["snapshotArn"]
        .as_str()
        .expect("the created snapshot carries its ARN")
        .to_string()
}

/// The `message` of an error response.
fn message_of(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// One page of `path`, which must answer 200.
async fn page(router: &MultiServiceRouter, case: &str, path: &str) -> Value {
    let (status, _, response) = answer(router, "GET", path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a listing answers 200, got {status} with {response}"
    );
    response
}

/// Assert `path` refuses `token` the way this service refuses a token it never issued.
async fn assert_cursor_refused(router: &MultiServiceRouter, case: &str, path: &str, token: &str) {
    let (status, _, response) = answer(
        router,
        "GET",
        &format!("{path}?nextToken={}", label(token)),
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 for a token this service did not issue, got \
         {status} with {response}"
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {response}"
    );
    // Spelled out here rather than taken from the refusal builder, so this suite keeps its
    // own oracle for the sentence a caller reads.
    let expected = format!(
        "Invalid Input - '{token}'. NextToken must be a pagination token this service issued."
    );
    assert_eq!(
        message_of(&response),
        expected,
        "case {case:?}: expected {expected:?}, got {response}"
    );
}

/// A cursor the CLUSTER listing really issued, taken from a one-record page of it.
async fn issued_cursor(router: &MultiServiceRouter) -> String {
    let response = page(router, "an issued cursor", "/clusters?maxResults=1").await;
    response["nextToken"]
        .as_str()
        .expect("a store holding more clusters than the page size issues a cursor")
        .to_string()
}

#[tokio::test]
async fn every_listing_refuses_a_cursor_a_caller_wrote_under_its_own_tag() {
    let (router, _engine) = emulator_with_engine();
    // The store is NOT empty, and the keys of the records it holds are known to the test:
    // a written cursor is refused because of WHO wrote it, not because there is nothing to
    // page over, and a key the listing really holds is one of the keys the table names.
    let mut clusters = [
        create_cluster(&router, "writtenalpha").await,
        create_cluster(&router, "writtenbravo").await,
        create_cluster(&router, "writtencharlie").await,
    ];
    clusters.sort();
    // A record the store really holds that is NOT the one the issued cursor below names,
    // so a cursor rewritten to it asks for a position this listing never offered.
    let held = clusters[2].clone();
    create_snapshot(&router, &clusters[0], "writtenalpha-one").await;
    create_snapshot(&router, &clusters[0], "writtenalpha-two").await;

    // The authenticator of a cursor this service really issued: the only part of a cursor a
    // caller cannot compute, and so the part a fabrication has to borrow.
    let issued = issued_cursor(&router).await;
    let borrowed = authenticator_of(&issued);

    // Keys spanning what a caller can name in a cursor it wrote itself.
    let keys: Vec<(&str, String)> = vec![
        ("a key no record of this service holds", "zzzz".to_string()),
        ("the key of a record this service really holds", held.clone()),
        (
            "a key sorting past every record held",
            "~~~past-every-key".to_string(),
        ),
        ("the empty key", String::new()),
    ];

    for (operation, path, _items, tag) in LIST_OPERATIONS {
        for (named, key) in &keys {
            // One row per part of a cursor the caller supplied itself.
            let written: Vec<(&str, String)> = vec![
                (
                    "the listing's own tag with no authenticator in front of it",
                    ::hex::encode(format!("{tag}{key}").as_bytes()),
                ),
                (
                    "the listing's own tag behind an authenticator of zeros",
                    written_token(&[0_u8; state::AUTHENTICATOR_BYTES], tag, key),
                ),
                (
                    "an issued cursor's authenticator spliced onto a key of the caller's own",
                    written_token(&borrowed, tag, key),
                ),
                (
                    "the cursor another store of this service would mint for that key",
                    ::hex::encode(state::PageTokenKey::new().mint(&format!("{tag}{key}"))),
                ),
            ];
            for (form, token) in written {
                let case = format!("{operation} / {named} / {form}");
                assert_cursor_refused(&router, &case, path, &token).await;
            }
        }
    }
}

#[tokio::test]
async fn a_written_cursor_cannot_move_the_cluster_listing_off_its_own_walk() {
    let (router, engine) = emulator_with_engine();
    let token_key = store_token_key(&engine);
    let mut clusters = Vec::new();
    for name in ["forgedalpha", "forgedbravo", "forgedcharlie"] {
        clusters.push(create_cluster(&router, name).await);
    }
    clusters.sort();

    // The cursor the listing itself issued after one record: the position it really
    // offered, and the only one a continuation may resume from.
    let issued = issued_cursor(&router).await;
    let resumed = page(
        &router,
        "the page the issued cursor fetches",
        &format!("/clusters?maxResults=1&nextToken={issued}"),
    )
    .await;
    assert_eq!(
        resumed["clusters"][0]["clusterArn"].as_str(),
        Some(clusters[1].as_str()),
        "the cursor this listing issued opens the next page at the record it names, got \
         {resumed}"
    );

    // The same payload with the key rewritten to the LAST cluster: a caller asking the
    // walk to resume at a position this listing never offered it.
    let rewritten = written_token(
        &authenticator_of(&issued),
        state::CLUSTERS_PAGE_TOKEN_TAG,
        &clusters[2],
    );
    assert_ne!(
        rewritten, issued,
        "the rewritten cursor must differ from the one this listing issued"
    );
    assert_cursor_refused(
        &router,
        "ListClusters / a cursor rewritten to a record the walk had not reached",
        "/clusters",
        &rewritten,
    )
    .await;

    // And the cursor the store would issue AT that record is honoured, so what the refusal
    // above turns on is who wrote the token rather than which record it names.
    let offered = state::encode_page_token(&token_key, state::CLUSTERS_PAGE_TOKEN_TAG, &clusters[2]);
    let page_at_the_last = page(
        &router,
        "the page the store's own cursor at that record fetches",
        &format!("/clusters?maxResults=1&nextToken={offered}"),
    )
    .await;
    assert_eq!(
        page_at_the_last["clusters"][0]["clusterArn"].as_str(),
        Some(clusters[2].as_str()),
        "case {:?}: a cursor the store issued at that record opens the page there, got {}",
        "ListClusters / the store's own cursor at the last record",
        page_at_the_last
    );
}
