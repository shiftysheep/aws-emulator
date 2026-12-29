// SPDX-License-Identifier: CC0-1.0

//! Which refusal a status-gated call on a stored cluster answers is the OPERATION's own,
//! not a consequence of the errors its model declares.
//!
//! The rule this suite asserts: **a call that acts on a stored cluster is refused for a
//! status that call is not served from, with the refusal that operation answers; the
//! statuses it serves and the refusal it gives outside them are the operation's own, and
//! the errors its model declares only bound what it may answer, never choose one of
//! them.** Two operations of this service make the difference observable, because their
//! modelled error sets agree and their answers do not: `UpdateCluster` and `DeleteCluster`
//! both declare `ConflictException` (HTTP 409) and `ValidationException` (HTTP 400)
//! (`smithy_query(query="operation", operation="UpdateCluster,DeleteCluster")`), yet a
//! modification is served from the settled available status alone and answers the access
//! conflict from every other status, while a delete is served from every status but the
//! stopped one and the one leading to it, and answers the validation refusal from those two
//! — the conflict its model declares for no status at all.
//!
//! The table is the whole modelled `Status` catalog (`ops::types::STATUS_VALUES`), one row
//! per status, with each row's two expectations COMPUTED from the rule rather than listed:
//! the transient lifecycle statuses, both settled ones and every configuration-failure
//! status are covered, including ones no other suite in this crate cites. Each row drives
//! both operations over HTTP against one cluster parked in that status, and a row whose
//! delete is refused reads the cluster back afterwards, to show the refusal removed nothing.
//!
//! Nothing in this service parks a cluster in a configuration-failure status — the real
//! service does that — so each row writes the status it needs straight onto the cluster's
//! own record through the shared engine, exactly the store the handlers read, and then
//! drives the operations over HTTP. No row waits on the clock: the record is parked with no
//! change in flight, so the parked status is the one every call below judges, and the status
//! is parked again between the two calls so each operation is judged on the row's status
//! rather than on what the other call left behind.
//!
//! The emulator, the request harness, the URI encoder, the `__type` reader and the minimal
//! `CreateCluster` body are the crate's shared test helpers
//! (`all/error_type_header_form.rs`), not a second copy of any of them: this suite adds only
//! the calls and the parking its rule needs.

use crate::error_type_header_form::{
    answer, emulator_with_engine, error_code, label, minimal_create,
};
use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::ops::types::STATUS_VALUES;
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;

/// The settled status a cluster serves a modification from.
const ACTIVE: &str = "ACTIVE";

/// The statuses a delete is refused from: a cluster that has been stopped, and one on its
/// way to stopped. Recorded behaviour — a stopped elastic cluster has to be started again
/// before it can be deleted.
const UNDELETABLE: &[&str] = &["STOPPING", "STOPPED"];

/// The sentence this service answers when a cluster cannot take the operation asked of it
/// because it is not settled and available. Recorded behaviour: the whole message is fixed
/// text.
const IN_USE_SENTENCE: &str = "Can't perform operation on cluster as it's in use";

/// The AWS resource type name the conflict body reports for a cluster.
///
/// Source: `smithy_query(query="shape", shape="ConflictException")` — `resourceType` is
/// "The type of the resource where there was an access conflict".
const CLUSTER_TYPE: &str = "Cluster";

/// Create one cluster and return its `clusterArn`, read back once so the transition its mint
/// started is materialised and nothing is left in flight.
async fn create_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, _, response) = answer(router, "POST", "/cluster", Some(minimal_create(name))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCluster must answer 200, got {status} with {response}"
    );
    let cluster_arn = response["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no clusterArn in {response}"))
        .to_string();
    let reported = get_cluster(router, case, &cluster_arn).await;
    assert_eq!(
        reported["status"].as_str(),
        Some(ACTIVE),
        "case {case:?}: a created cluster settles to {ACTIVE}, got {reported}"
    );
    cluster_arn
}

/// `GET /cluster/{clusterArn}` — the stored cluster, asserted readable.
async fn get_cluster(router: &MultiServiceRouter, case: &str, cluster_arn: &str) -> Value {
    let path = format!("/cluster/{}", label(cluster_arn));
    let (status, _, response) = answer(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCluster must answer 200, got {status} with {response}"
    );
    response["cluster"].clone()
}

/// Park the cluster in `status` with no change in flight, so every call below judges it by
/// that status and no clock can move it. The status a cluster carries is carried by every
/// shard it owns, so the park writes both.
fn park_in(engine: &engine::InMemoryEngine, cluster_arn: &str, status: &str) {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(cluster_arn)
        .unwrap_or_else(|| panic!("the cluster {cluster_arn} must be in the store"));
    record.status = status.to_string();
    for shard in &mut record.shards {
        shard.status = status.to_string();
    }
    record.change_in_flight_until = None;
}

/// `PUT /cluster/{clusterArn}` — one `UpdateCluster` call, whatever it answers.
async fn update_cluster(router: &MultiServiceRouter, cluster_arn: &str) -> (u16, Value) {
    let path = format!("/cluster/{}", label(cluster_arn));
    let (status, _, body) = answer(router, "PUT", &path, Some(json!({"shardCapacity": 4}))).await;
    (status, body)
}

/// `DELETE /cluster/{clusterArn}` — one `DeleteCluster` call, whatever it answers.
async fn delete_cluster(router: &MultiServiceRouter, cluster_arn: &str) -> (u16, Value) {
    let path = format!("/cluster/{}", label(cluster_arn));
    let (status, _, body) = answer(router, "DELETE", &path, None).await;
    (status, body)
}

/// RULE: each status-gated call on a cluster is served from its own statuses and refuses
/// with its own refusal — a modification from the available status alone, refused elsewhere
/// with HTTP 409 `ConflictException`; a delete from every status but the two stopped ones,
/// refused there with HTTP 400 `ValidationException` — even though the two operations
/// declare the same two client errors, so the modelled set bounds an answer without choosing
/// it.
#[tokio::test]
async fn a_status_refusal_is_the_one_its_operation_answers_not_the_one_its_model_allows() {
    let (router, engine) = emulator_with_engine();

    // One row per modelled `Status` value (source: `ops::types::STATUS_VALUES`), so the
    // transient lifecycle statuses, both settled ones and every configuration failure are
    // each asked of both operations.
    for (index, status) in STATUS_VALUES.iter().copied().enumerate() {
        let case = format!("a cluster stored in {status}");
        let cluster_arn = create_cluster(&router, &case, &format!("statusrow{index}")).await;

        // A modification is served from the available status alone.
        park_in(&engine, &cluster_arn, status);
        let (update_status, update_body) = update_cluster(&router, &cluster_arn).await;
        if status == ACTIVE {
            assert_eq!(
                update_status, 200,
                "case {case:?}: a modification of an available cluster is accepted, got \
                 {update_status} with {update_body}"
            );
        } else {
            assert_eq!(
                update_status, 409,
                "case {case:?}: a modification is refused with HTTP 409, got {update_status} \
                 with {update_body}"
            );
            assert_eq!(
                error_code(&update_body),
                "ConflictException",
                "case {case:?}: the modification's refusal is a ConflictException, got \
                 {update_body}"
            );
            assert_eq!(
                update_body["message"].as_str(),
                Some(IN_USE_SENTENCE),
                "case {case:?}: expected {IN_USE_SENTENCE:?}, got {update_body}"
            );
            assert_eq!(
                (
                    update_body["resourceId"].as_str(),
                    update_body["resourceType"].as_str()
                ),
                (Some(cluster_arn.as_str()), Some(CLUSTER_TYPE)),
                "case {case:?}: the conflict names the cluster and its class, got {update_body}"
            );
        }

        // The delete is judged on the row's status too, not on whatever the call above left
        // behind.
        park_in(&engine, &cluster_arn, status);
        let (delete_status, delete_body) = delete_cluster(&router, &cluster_arn).await;
        if UNDELETABLE.contains(&status) {
            assert_eq!(
                delete_status, 400,
                "case {case:?}: a delete is refused with HTTP 400, got {delete_status} with \
                 {delete_body}"
            );
            assert_eq!(
                error_code(&delete_body),
                "ValidationException",
                "case {case:?}: the delete's refusal is a ValidationException — the conflict it \
                 also models is answered for no status — got {delete_body}"
            );
            let expected = format!("Can't delete the cluster because it is in {status} state.");
            assert_eq!(
                delete_body["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {delete_body}"
            );
            // A refused delete removes nothing: the cluster is still readable, in the status
            // it was refused from.
            let reported = get_cluster(&router, &case, &cluster_arn).await;
            assert_eq!(
                reported["status"].as_str(),
                Some(status),
                "case {case:?}: a refused delete leaves the cluster in its status, got {reported}"
            );
        } else {
            assert_eq!(
                delete_status, 200,
                "case {case:?}: a delete is served from every status but {UNDELETABLE:?}, got \
                 {delete_status} with {delete_body}"
            );
            assert_eq!(
                delete_body["cluster"]["clusterArn"].as_str(),
                Some(cluster_arn.as_str()),
                "case {case:?}: the delete answers the cluster it removed, got {delete_body}"
            );
        }
    }
}
