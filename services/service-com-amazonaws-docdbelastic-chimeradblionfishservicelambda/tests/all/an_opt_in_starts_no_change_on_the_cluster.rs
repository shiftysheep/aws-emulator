// SPDX-License-Identifier: CC0-1.0

//! Recording an opt-in on a pending maintenance action starts no change on the cluster.
//!
//! The rule these suites assert: **a call served from a cluster's settled available status
//! leaves the cluster in that status unless it itself starts a change on the cluster, and
//! the status gate refuses only the calls that arrive while such a change is in flight.**
//! An opt-in schedules one of the cluster's pending maintenance actions — it writes the
//! schedule onto the action, not a change onto the cluster — so the cluster stays available
//! behind it: a further opt-in meets the same open gate and is accepted, recording its own
//! schedule over the one standing before it, and the next call that acts on the cluster is
//! accepted as well. The gate closes only behind a call that moves the cluster into a
//! transient status for the span its change is in flight (a modification of the cluster),
//! after which every call served from the available status is refused with the access
//! conflict this service answers for a cluster in use (HTTP 409 `ConflictException`,
//! `smithy_query(query="operation",
//! operation="ApplyPendingMaintenanceAction,UpdateCluster,CreateClusterSnapshot")`).
//!
//! The tables differ along what the rule generalises over: how many opt-ins arrive in a row,
//! which of the four `optInType` values each of them asks for, whether a type repeats
//! itself, which maintenance action is pending, and which of the three calls served from the
//! available status arrives behind the opt-in — each of those three being driven both behind
//! an opt-in (where it is accepted) and behind a modification (where it is refused), which
//! is what tells "this call started a change" from "this call did not".
//!
//! Nothing in this service SCHEDULES a maintenance action — the real service does that, and a
//! cluster it has just created has nothing pending — so each row writes the action it needs
//! straight onto the cluster's own record through the shared engine, exactly the store the
//! handlers read, and then drives the operations over HTTP.
//!
//! The request harness, the URI encoder and the `__type` reader are the crate's shared test
//! helpers (`all/error_type_header_form.rs`), not a second copy of either.

use crate::error_type_header_form::{answer, emulator_with_engine, error_code, label, minimal_create};
use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::ops::types::PendingMaintenanceActionDetails;
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;

/// The maintenance actions a caller may ask to have applied.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyAction` doc — "Valid actions are:
/// ENGINE_UPDATE ENGINE_UPGRADE SECURITY_UPDATE OS_UPDATE MASTER_USER_PASSWORD_UPDATE".
const MAINTENANCE_ACTIONS: &[&str] = &[
    "ENGINE_UPDATE",
    "ENGINE_UPGRADE",
    "SECURITY_UPDATE",
    "OS_UPDATE",
    "MASTER_USER_PASSWORD_UPDATE",
];

/// A date in the documented `applyOn` form.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyOn` doc — "Format: yyyy/MM/dd HH:mm-
/// yyyy/MM/dd HH:mm".
const APPLY_ON_WINDOW: &str = "2027/03/14 02:00-2027/03/14 03:00";

/// The AWS resource type name the conflict body reports for a cluster.
///
/// Source: `smithy_query(query="shape", shape="ConflictException")` — `resourceType` is "The
/// type of the resource where there was an access conflict".
const CLUSTER_TYPE: &str = "Cluster";

/// The transient status a cluster carrying a modification reports.
const UPDATING: &str = "UPDATING";

/// The settled status a cluster serves these calls from.
const ACTIVE: &str = "ACTIVE";

/// Write the maintenance action a row needs onto the cluster's own record, replacing
/// whatever it held, with no date of its own: the real service is what publishes one, and a
/// published date overrides the opt-in type asking for the same schedule (which
/// `all/pending_maintenance_opt_in.rs` is the suite that pins), so these rows publish none
/// and every opt-in they ask for is one the service records.
fn schedule(engine: &engine::InMemoryEngine, cluster_arn: &str, action: &str) {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(cluster_arn)
        .unwrap_or_else(|| panic!("the cluster {cluster_arn} must be in the store"));
    record.pending_maintenance_actions = vec![PendingMaintenanceActionDetails {
        action: action.to_string(),
        auto_applied_after_date: None,
        forced_apply_date: None,
        opt_in_status: None,
        current_apply_date: None,
        description: Some(format!("{action} is pending for this cluster")),
    }];
}

/// Create one cluster and return its `clusterArn`.
async fn create_cluster(router: &MultiServiceRouter, name: &str) -> String {
    let (status, _, response) = answer(router, "POST", "/cluster", Some(minimal_create(name))).await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateCluster must answer 200, got {status} with {response}"
    );
    response["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: the created cluster must carry its ARN: {response}"))
        .to_string()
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

/// An `ApplyPendingMaintenanceAction` request body.
fn apply_body(resource_arn: &str, action: &str, opt_in_type: &str) -> Value {
    let mut body = json!({
        "resourceArn": resource_arn,
        "applyAction": action,
        "optInType": opt_in_type,
    });
    // `applyOn` is documented "Required if opt-in-type is APPLY_ON", and carries no meaning
    // for the other three.
    if opt_in_type == "APPLY_ON" {
        body["applyOn"] = json!(APPLY_ON_WINDOW);
    }
    body
}

/// `POST /pending-action` — one `ApplyPendingMaintenanceAction` call, whatever it answers.
async fn apply(
    router: &MultiServiceRouter,
    cluster_arn: &str,
    action: &str,
    opt_in_type: &str,
) -> (u16, Value) {
    let body = apply_body(cluster_arn, action, opt_in_type);
    let (status, _, response) = answer(router, "POST", "/pending-action", Some(body)).await;
    (status, response)
}

/// The `pendingMaintenanceActionDetails` entry for `action` in one
/// `resourcePendingMaintenanceAction` view.
fn detail_of(case: &str, view: &Value, action: &str) -> Value {
    view["pendingMaintenanceActionDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the action list member must be present: {view}"))
        .iter()
        .find(|detail| detail["action"].as_str() == Some(action))
        .unwrap_or_else(|| panic!("case {case:?}: the view must carry the action {action}: {view}"))
        .clone()
}

/// `GET /pending-action/{resourceArn}` — the stored action, as the reader reports it.
async fn stored_detail(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
    action: &str,
) -> Value {
    let path = format!("/pending-action/{}", label(cluster_arn));
    let (status, _, response) = answer(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPendingMaintenanceAction must answer 200, got {status} with {response}"
    );
    detail_of(case, &response["resourcePendingMaintenanceAction"], action)
}

/// The opt-in standing on an action once `asked` has been recorded over `standing`.
///
/// Every opt-in replaces the one standing before it, with the one documented exception:
/// `optInType` states that "an opt-in request of type IMMEDIATE can't be undone", so a
/// withdrawal arriving at an action carrying that opt-in is ignored and it keeps standing.
fn stands_after(standing: Option<&'static str>, asked: &'static str) -> Option<&'static str> {
    match asked {
        "UNDO_OPT_IN" if standing == Some("IMMEDIATE") => Some("IMMEDIATE"),
        "UNDO_OPT_IN" => None,
        recorded => Some(recorded),
    }
}

/// Assert the detail reports `standing` as the opt-in on the action, with the effective date
/// that opt-in fixes: the date the request named for `APPLY_ON`, a UTC instant of its own for
/// `IMMEDIATE`, and none for an action carrying no opt-in or one that fixes no date.
fn assert_stands(case: &str, standing: Option<&str>, detail: &Value) {
    assert_eq!(
        detail["optInStatus"].as_str(),
        standing,
        "case {case:?}: expected the standing optInStatus {standing:?}, got {detail}"
    );
    match standing {
        Some("APPLY_ON") => assert_eq!(
            detail["currentApplyDate"].as_str(),
            Some(APPLY_ON_WINDOW),
            "case {case:?}: an APPLY_ON opt-in is effective on the date the request named, got \
             {detail}"
        ),
        Some("IMMEDIATE") => assert!(
            detail["currentApplyDate"]
                .as_str()
                .is_some_and(|date| date.trim_end().ends_with('Z')),
            "case {case:?}: an IMMEDIATE opt-in is effective on a UTC instant of its own, got \
             {detail}"
        ),
        _ => assert!(
            detail["currentApplyDate"].is_null(),
            "case {case:?}: an action carrying no opt-in, or one that fixes no date, reports no \
             currentApplyDate, got {detail}"
        ),
    }
}

/// Assert `body` is the access conflict this service answers for a cluster that is in use.
fn assert_cluster_conflict(case: &str, status: u16, body: &Value, cluster_arn: &str) {
    assert_eq!(
        status, 409,
        "case {case:?}: a call arriving while a change is in flight must answer HTTP 409, got \
         {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ConflictException",
        "case {case:?}: expected a ConflictException, got {body}"
    );
    assert_eq!(
        body["resourceId"].as_str(),
        Some(cluster_arn),
        "case {case:?}: resourceId must name the cluster the conflict is about, got {body}"
    );
    assert_eq!(
        body["resourceType"].as_str(),
        Some(CLUSTER_TYPE),
        "case {case:?}: resourceType must be {CLUSTER_TYPE:?}, got {body}"
    );
}

/// One sequence of opt-ins arriving one behind the other on a single cluster.
struct Sequence {
    case: &'static str,
    action: &'static str,
    opt_ins: &'static [&'static str],
}

/// The sequences: how many opt-ins arrive in a row, which types they ask for, whether a type
/// repeats itself, and which action they are recorded on.
fn sequences() -> Vec<Sequence> {
    vec![
        Sequence {
            case: "the same opt-in twice",
            action: MAINTENANCE_ACTIONS[0],
            opt_ins: &["IMMEDIATE", "IMMEDIATE"],
        },
        Sequence {
            case: "a named date, the next window, the named date again",
            action: MAINTENANCE_ACTIONS[1],
            opt_ins: &["APPLY_ON", "NEXT_MAINTENANCE", "APPLY_ON"],
        },
        Sequence {
            case: "a withdrawal between two opt-ins that fix a schedule",
            action: MAINTENANCE_ACTIONS[2],
            opt_ins: &["NEXT_MAINTENANCE", "UNDO_OPT_IN", "IMMEDIATE"],
        },
        Sequence {
            case: "a withdrawal of nothing, twice",
            action: MAINTENANCE_ACTIONS[3],
            opt_ins: &["UNDO_OPT_IN", "UNDO_OPT_IN"],
        },
        Sequence {
            case: "all four opt-in types in a row",
            action: MAINTENANCE_ACTIONS[4],
            opt_ins: &["APPLY_ON", "IMMEDIATE", "UNDO_OPT_IN", "NEXT_MAINTENANCE"],
        },
    ]
}

#[tokio::test]
async fn successive_opt_ins_on_one_cluster_are_each_accepted_and_the_last_one_stands() {
    let (router, engine) = emulator_with_engine();
    let cluster_arn = create_cluster(&router, "optinspansequence").await;
    // The cluster as it stands before any opt-in: recording one writes to a pending action
    // of this cluster, never to the cluster itself, so every member below must survive every
    // sequence — the status included.
    let baseline = get_cluster(&router, "the cluster before any opt-in", &cluster_arn).await;
    assert_eq!(
        baseline["status"].as_str(),
        Some(ACTIVE),
        "the fixture cluster must be available before the opt-ins, got {baseline}"
    );

    for sequence in sequences() {
        schedule(&engine, &cluster_arn, sequence.action);
        let mut standing: Option<&'static str> = None;
        for (index, opt_in_type) in sequence.opt_ins.iter().enumerate() {
            let case = format!("{} / opt-in {} of {opt_in_type}", sequence.case, index + 1);
            let (status, response) = apply(&router, &cluster_arn, sequence.action, opt_in_type).await;
            assert_eq!(
                status, 200,
                "case {case:?}: an opt-in arriving behind another one on an available cluster \
                 must be accepted, got {status} with {response}"
            );

            standing = stands_after(standing, opt_in_type);
            let detail = detail_of(
                &case,
                &response["resourcePendingMaintenanceAction"],
                sequence.action,
            );
            assert_stands(&case, standing, &detail);

            // The reader reports what this call reported: the opt-in that stands is the one
            // this call recorded, not the one standing before it.
            let stored = stored_detail(&router, &case, &cluster_arn, sequence.action).await;
            assert_eq!(
                stored, detail,
                "case {case:?}: GetPendingMaintenanceAction must report what the opt-in reported \
                 ({detail}), got {stored}"
            );

            // And the cluster is untouched: no status moved, nothing was consumed, so nothing
            // stands between this call and the next one.
            let after = get_cluster(&router, &case, &cluster_arn).await;
            assert_eq!(
                after, baseline,
                "case {case:?}: an opt-in must leave the stored cluster exactly as it was \
                 ({baseline}), got {after}"
            );
        }
    }
}

/// A call this service serves only from a cluster's settled available status.
#[derive(Debug, Clone, Copy)]
enum Acting {
    /// An opt-in recorded on one of the cluster's pending maintenance actions.
    OptIn,
    /// A modification of the cluster itself.
    Modify,
    /// A snapshot taken of the cluster.
    Snapshot,
}

impl Acting {
    /// Drive this call against `cluster_arn`, whatever it answers. `nonce` names the
    /// resource a minting call creates, so one row's call cannot collide with another's.
    async fn issue(
        self,
        router: &MultiServiceRouter,
        cluster_arn: &str,
        action: &str,
        nonce: &str,
    ) -> (u16, Value) {
        match self {
            Self::OptIn => apply(router, cluster_arn, action, "APPLY_ON").await,
            Self::Modify => {
                let path = format!("/cluster/{}", label(cluster_arn));
                let (status, _, response) =
                    answer(router, "PUT", &path, Some(json!({"shardCapacity": 8}))).await;
                (status, response)
            }
            Self::Snapshot => {
                let body = json!({"clusterArn": cluster_arn, "snapshotName": nonce});
                let (status, _, response) =
                    answer(router, "POST", "/cluster-snapshot", Some(body)).await;
                (status, response)
            }
        }
    }
}

#[tokio::test]
async fn the_status_gate_closes_behind_a_modification_and_not_behind_an_opt_in() {
    let (router, engine) = emulator_with_engine();

    for (index, acting) in [Acting::OptIn, Acting::Modify, Acting::Snapshot]
        .into_iter()
        .enumerate()
    {
        let action = MAINTENANCE_ACTIONS[index % MAINTENANCE_ACTIONS.len()];

        // Behind an accepted opt-in the cluster is still available, so the row's call is
        // accepted: the opt-in scheduled the action and started no change on the cluster.
        let case = format!("{acting:?} behind an opt-in");
        let open = create_cluster(&router, &format!("optinspanopen{index}")).await;
        schedule(&engine, &open, action);
        let (status, recorded) = apply(&router, &open, action, "IMMEDIATE").await;
        assert_eq!(
            status, 200,
            "case {case:?}: the opt-in in front must be accepted, got {status} with {recorded}"
        );
        let (status, accepted) = acting
            .issue(&router, &open, action, &format!("optinspansnapopen{index}"))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a call served from the available status must still be accepted \
             behind an opt-in, got {status} with {accepted}"
        );

        // Behind an accepted modification the very same call meets the closed gate: that
        // call moved the cluster into a transient status for the span its change is in
        // flight, which is what makes two overlapping modifications exactly one.
        let case = format!("{acting:?} behind a modification");
        let closed = create_cluster(&router, &format!("optinspanclosed{index}")).await;
        schedule(&engine, &closed, action);
        let path = format!("/cluster/{}", label(&closed));
        let (status, _, modified) =
            answer(&router, "PUT", &path, Some(json!({"shardCapacity": 4}))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the modification in front must be accepted, got {status} with \
             {modified}"
        );
        assert_eq!(
            modified["cluster"]["status"].as_str(),
            Some(UPDATING),
            "case {case:?}: the accepted modification must report {UPDATING}, got {modified}"
        );
        let (status, refused) = acting
            .issue(&router, &closed, action, &format!("optinspansnapclosed{index}"))
            .await;
        assert_cluster_conflict(&case, status, &refused, &closed);

        // The refused call wrote nothing: the action still carries no opt-in of its own.
        let stored = stored_detail(&router, &case, &closed, action).await;
        assert_stands(&case, None, &stored);
    }
}
