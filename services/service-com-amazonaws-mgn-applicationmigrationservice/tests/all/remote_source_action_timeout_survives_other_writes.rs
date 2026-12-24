// SPDX-License-Identifier: CC0-1.0

//! The script timeout a remote source action holds, as every later READ reports it once
//! OTHER writes have touched the action and the account.
//!
//! THE RULE UNDER TEST: a member a write established on a remote source action is HELD on
//! the action's record, so every later read reports it unchanged until a write that names
//! that member replaces it — a write naming only other members, a write to another action
//! of the account, and a refused write all leave it exactly where it was. The member
//! exercised here is the script timeout, and the read exercised here is the
//! `ListRemoteSourceActions` item selected by the action's own ARN.
//!
//! Grounded in the model: `RemoteSourceAction.timeoutSeconds` targets
//! `RemoteSourceActionTimeoutSeconds`, an integer of `@range` 60..5400 documented "the
//! maximum time, in seconds, that the script can run on each source server"
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#RemoteSourceAction")`), and
//! `ListRemoteSourceActions` reports `items` as a list of that structure
//! (`smithy_query(query="operation",operation="ListRemoteSourceActions")`).
//!
//! `remote_source_action_timeout_is_reported_per_action.rs` pins the member across page
//! sizes, selections and updates that name the member itself, and owns the row table this
//! suite drives; what is pinned HERE is the orthogonal dimension — what every OTHER kind of
//! write to the same account leaves — so a handler that rebuilt the reported record from the
//! last write's members, or that dropped a member no write named, is caught. The harness
//! (`Mgn`, `error_code`) is `application_lifecycle.rs`'s, the paging helpers are
//! `materialised_members_on_every_answer.rs`'s, and the managed parameter prefix is
//! `remote_source_action_parameter_prefix.rs`'s.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn};
use crate::materialised_members_on_every_answer::{answer, arn_of, element_by_arn, page};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;
use crate::remote_source_action_timeout_is_reported_per_action::{
    create_request, held_timeout, reported_timeout, timeout_rows, TIMEOUT_MAX, TIMEOUT_MIN,
};

/// A `remoteSourceActionID` of the modelled form (`^rsa-[0-9a-zA-Z]{17}$`) that no create
/// in this suite mints, for the refused-write rows.
const UNHELD_ACTION_ID: &str = "rsa-00000000000000000";

/// One action under test: the case it stands for, its minted id, its ARN, and the time it
/// holds.
#[derive(Clone)]
struct Action {
    case: &'static str,
    id: String,
    arn: String,
    held: i64,
}

/// An account holding one source action per row of the owning suite's `timeout_rows`.
async fn account_holding_one_action_per_row() -> (Mgn, Vec<Action>) {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let mut actions = Vec::new();
    for (ordinal, (case, requested)) in timeout_rows().into_iter().enumerate() {
        let request = create_request(ordinal, requested);
        let created = answer(&mgn, case, "CreateRemoteSourceAction", &request, 201).await;
        let held = held_timeout(requested);
        assert_eq!(
            reported_timeout(case, "CreateRemoteSourceAction", &created),
            held,
            "case {case:?}: the create must report the held time {held}, got {:?}",
            created["timeoutSeconds"]
        );
        let id = created["remoteSourceActionID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no remoteSourceActionID in {created:?}"))
            .to_string();
        actions.push(Action {
            case,
            id,
            arn: arn_of(case, &created),
            held,
        });
    }
    (mgn, actions)
}

/// Every action's own held time, as a `ListRemoteSourceActions` item selected by that
/// action's ARN reports it after `after`.
async fn assert_each_action_still_reports_its_held_time(
    mgn: &Mgn,
    after: &str,
    actions: &[Action],
) {
    let items = page(mgn, after, "ListRemoteSourceActions", &json!({})).await;
    for action in actions {
        let answered_by = format!("ListRemoteSourceActions after {after}");
        let item = element_by_arn(action.case, &answered_by, &items, &action.arn);
        assert_eq!(
            reported_timeout(action.case, &answered_by, &item),
            action.held,
            "case {case:?}: after {after}, the listed item must still report the held time \
             {held}, got {reported:?}",
            case = action.case,
            held = action.held,
            reported = item["timeoutSeconds"],
        );
    }
}

/// An update naming only members OTHER than the timeout leaves the held time: the update's
/// own answer and every later listing report what the create established.
#[tokio::test]
async fn an_update_of_other_members_leaves_the_held_timeout() {
    let (mgn, actions) = account_holding_one_action_per_row().await;

    // The class of an update that names no timeout: each other member of the record on its
    // own, then all of them at once
    // (`smithy_query(query="operation",operation="UpdateRemoteSourceAction")`).
    #[allow(clippy::type_complexity)]
    let writes: Vec<(&str, Box<dyn Fn(usize) -> Value>)> = vec![
        (
            "a rename",
            Box::new(|ordinal| json!({"name": format!("renamed-row-{ordinal}")})),
        ),
        (
            "a description edit",
            Box::new(|ordinal| json!({"description": format!("row {ordinal}, edited")})),
        ),
        (
            "a re-pointed managed parameter",
            Box::new(|ordinal| {
                json!({"ssmParameterName": format!("{MANAGED_PREFIX}re-pointed-{ordinal}")})
            }),
        ),
        (
            "an operatingSystem change",
            Box::new(|_| json!({"operatingSystem": "windows"})),
        ),
        (
            "every other member at once",
            Box::new(|ordinal| {
                json!({
                    "name": format!("rewritten-row-{ordinal}"),
                    "description": format!("row {ordinal}, rewritten"),
                    "ssmParameterName": format!("{MANAGED_PREFIX}rewritten-{ordinal}"),
                    "operatingSystem": "linux",
                })
            }),
        ),
    ];

    for (write_case, members) in writes {
        for (ordinal, action) in actions.iter().enumerate() {
            let mut request = members(ordinal);
            request["remoteSourceActionID"] = json!(action.id);
            let updated = answer(
                &mgn,
                action.case,
                "UpdateRemoteSourceAction",
                &request,
                200,
            )
            .await;
            assert_eq!(
                reported_timeout(action.case, "UpdateRemoteSourceAction", &updated),
                action.held,
                "case {case:?}: {write_case} must leave the held time {held}, got {reported:?}",
                case = action.case,
                held = action.held,
                reported = updated["timeoutSeconds"],
            );
        }
        assert_each_action_still_reports_its_held_time(&mgn, write_case, &actions).await;
    }
}

/// A write to ANOTHER action of the account leaves every other action's held time: a create
/// of a further action, an update of it, and its deletion.
#[tokio::test]
async fn a_write_to_another_action_leaves_every_held_timeout() {
    let (mgn, actions) = account_holding_one_action_per_row().await;

    let created = answer(
        &mgn,
        "the further action",
        "CreateRemoteSourceAction",
        &json!({
            "name": "the-further-action",
            "ssmParameterName": format!("{MANAGED_PREFIX}the-further-action"),
            "timeoutSeconds": TIMEOUT_MIN,
        }),
        201,
    )
    .await;
    let further_id = created["remoteSourceActionID"]
        .as_str()
        .expect("the create answers a remoteSourceActionID")
        .to_string();
    assert_each_action_still_reports_its_held_time(&mgn, "a further action was created", &actions)
        .await;

    answer(
        &mgn,
        "the further action",
        "UpdateRemoteSourceAction",
        &json!({"remoteSourceActionID": further_id, "timeoutSeconds": TIMEOUT_MAX}),
        200,
    )
    .await;
    assert_each_action_still_reports_its_held_time(
        &mgn,
        "the further action's timeout moved",
        &actions,
    )
    .await;

    let (status, _, body) = mgn
        .call_http_raw(
            "POST",
            "/DeleteRemoteSourceAction",
            Some(&json!({"remoteSourceActionID": further_id})),
        )
        .await;
    assert_eq!(
        status,
        204,
        "DeleteRemoteSourceAction expected 204, got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
    assert_each_action_still_reports_its_held_time(&mgn, "the further action was deleted", &actions)
        .await;
}

/// A REFUSED write establishes nothing: every action keeps the time its create left, and
/// the listing still reports it.
#[tokio::test]
async fn a_refused_write_leaves_every_held_timeout() {
    let (mgn, actions) = account_holding_one_action_per_row().await;
    let first = actions.first().expect("the account holds an action").clone();
    // The name the owning suite's `create_request` gave row 0, for the name-conflict row.
    let held_name = create_request(0, None)["name"]
        .as_str()
        .expect("a create request names the action")
        .to_string();

    // (case, operation, request, the status and the modelled error shape the refusal carries)
    let refusals: Vec<(&str, &str, Value, u16, &str)> = vec![
        (
            "an update naming an action the account does not hold",
            "UpdateRemoteSourceAction",
            json!({"remoteSourceActionID": UNHELD_ACTION_ID, "timeoutSeconds": TIMEOUT_MAX}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an update re-pointing an action at an unmanaged parameter",
            "UpdateRemoteSourceAction",
            json!({
                "remoteSourceActionID": first.id,
                "ssmParameterName": "unmanaged-parameter",
                "timeoutSeconds": TIMEOUT_MAX,
            }),
            400,
            "ValidationException",
        ),
        (
            "a create under a name the account already holds",
            "CreateRemoteSourceAction",
            json!({
                "name": held_name,
                "ssmParameterName": format!("{MANAGED_PREFIX}conflicting"),
                "timeoutSeconds": TIMEOUT_MAX,
            }),
            409,
            "ConflictException",
        ),
        (
            "a create naming an unmanaged parameter",
            "CreateRemoteSourceAction",
            json!({
                "name": "refused-unmanaged",
                "ssmParameterName": "unmanaged-parameter",
                "timeoutSeconds": TIMEOUT_MAX,
            }),
            400,
            "ValidationException",
        ),
    ];

    for (case, operation, request, expected, shape) in refusals {
        let (status, refusal) = mgn.call(operation, &request).await;
        assert_eq!(
            status, expected,
            "case {case:?}: {operation} must be refused with {expected}, got {status} with \
             {refusal:?} ({})",
            error_code(&refusal)
        );
        assert_eq!(
            error_code(&refusal),
            shape,
            "case {case:?}: {operation} must be refused with {shape}, got {:?}",
            refusal
        );
        assert_each_action_still_reports_its_held_time(&mgn, case, &actions).await;
    }

    // The refusals stored no further action, so the account still holds exactly the rows.
    let items = page(&mgn, "after every refusal", "ListRemoteSourceActions", &json!({})).await;
    assert_eq!(
        items.len(),
        actions.len(),
        "a refused write must store no action: expected {} items, got {items:?}",
        actions.len()
    );
}
