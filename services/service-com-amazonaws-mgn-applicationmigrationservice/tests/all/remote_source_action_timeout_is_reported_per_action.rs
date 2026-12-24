// SPDX-License-Identifier: CC0-1.0

//! The script timeout a remote source action holds, as every answer that carries the
//! action reports it.
//!
//! THE RULE UNDER TEST: a source action holds the script timeout its last write
//! established — the time the request named, or the service's default where it named none
//! — and EVERY answer carrying that action reports that action's OWN held time: the
//! create, the update, and each item of a `ListRemoteSourceActions` page, whatever the
//! page size, whichever page the action lands on, and whichever selection reached it.
//!
//! Grounded in the model: `RemoteSourceAction.timeoutSeconds` targets
//! `RemoteSourceActionTimeoutSeconds`, an integer of `@range` 60..5400, documented "the
//! maximum time, in seconds, that the script can run on each source server"
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#RemoteSourceAction")`), and
//! `CreateRemoteSourceAction` / `UpdateRemoteSourceAction` carry the same member under the
//! same constraint.
//!
//! `remote_source_actions.rs` pins the create/update/list round trip for ONE action at a
//! time; this suite pins the member across an account holding SEVERAL actions whose held
//! times all differ, so a listing that reported one shared time — or dropped the member
//! past the first page — is caught. The paging helpers are the ones
//! `materialised_members_on_every_answer.rs` defines; the harness (`Mgn`, `error_code`) is
//! `application_lifecycle.rs`'s, and the managed parameter prefix is
//! `remote_source_action_parameter_prefix.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS;

use crate::application_lifecycle::{error_code, Mgn};
use crate::materialised_members_on_every_answer::{
    answer, arn_of, element_by_arn, every_page, page,
};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;

/// The published bounds of the model's `RemoteSourceActionTimeoutSeconds`
/// (`smithy_query(query="shape",shape="com.amazonaws.mgn#RemoteSourceActionTimeoutSeconds")`:
/// `@range` min 60, max 5400).
pub(crate) const TIMEOUT_MIN: i64 = 60;
pub(crate) const TIMEOUT_MAX: i64 = 5400;

/// The class a create's `timeoutSeconds` spans: each published bound of the range, one
/// step inside each bound, a time between them, and a request naming no time at all —
/// which holds the service's default.
pub(crate) fn timeout_rows() -> Vec<(&'static str, Option<i64>)> {
    vec![
        ("the published minimum", Some(TIMEOUT_MIN)),
        ("one second inside the minimum", Some(TIMEOUT_MIN + 1)),
        ("a time between the bounds", Some(1_800)),
        ("one second inside the maximum", Some(TIMEOUT_MAX - 1)),
        ("the published maximum", Some(TIMEOUT_MAX)),
        ("no timeoutSeconds member at all", None),
    ]
}

/// The time a create or update naming `requested` leaves on the action.
pub(crate) fn held_timeout(requested: Option<i64>) -> i64 {
    requested.unwrap_or(i64::from(DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS))
}

/// A `CreateRemoteSourceAction` body for row `ordinal`, naming `requested` only when the
/// row names a time. Every name and parameter is distinct, so the account holds one action
/// per row.
pub(crate) fn create_request(ordinal: usize, requested: Option<i64>) -> Value {
    let mut body = json!({
        "name": format!("timeout-row-{ordinal}"),
        "ssmParameterName": format!("{MANAGED_PREFIX}timeout-row-{ordinal}"),
    });
    if let Some(seconds) = requested {
        body["timeoutSeconds"] = json!(seconds);
    }
    body
}

/// The `timeoutSeconds` an answered record reports.
pub(crate) fn reported_timeout(case: &str, answered_by: &str, record: &Value) -> i64 {
    record["timeoutSeconds"].as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: {answered_by} reported no timeoutSeconds: {record:?}")
    })
}

/// Every action of an account holding one per row reports its OWN held time, on the create
/// that established it and on every item of every `ListRemoteSourceActions` page that
/// carries it.
#[tokio::test]
async fn every_listed_action_reports_its_own_held_timeout() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // (case, id, arn, the time the action holds)
    let mut actions: Vec<(&str, String, String, i64)> = Vec::new();
    for (ordinal, (case, requested)) in timeout_rows().into_iter().enumerate() {
        let request = create_request(ordinal, requested);
        let created = answer(&mgn, case, "CreateRemoteSourceAction", &request, 201).await;
        let owed = held_timeout(requested);
        assert_eq!(
            reported_timeout(case, "CreateRemoteSourceAction", &created),
            owed,
            "case {case:?}: the create must report the held time {owed}, got {:?}",
            created["timeoutSeconds"]
        );
        assert!(
            (TIMEOUT_MIN..=TIMEOUT_MAX).contains(&owed),
            "case {case:?}: the held time must lie inside the modelled range \
             {TIMEOUT_MIN}..{TIMEOUT_MAX}, got {owed}"
        );
        let id = created["remoteSourceActionID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no remoteSourceActionID in {created:?}"))
            .to_string();
        actions.push((case, id, arn_of(case, &created), owed));
    }

    let ids: Vec<String> = actions.iter().map(|(_, id, _, _)| id.clone()).collect();
    let selections = vec![
        ("unfiltered".to_string(), json!({})),
        (
            "filtered by remoteSourceActionIDs".to_string(),
            json!({"filters": {"remoteSourceActionIDs": ids.clone()}}),
        ),
    ];
    for (how, request) in selections {
        let mut reached = vec![(
            how.clone(),
            page(&mgn, &how, "ListRemoteSourceActions", &request).await,
        )];
        for size in [1usize, 2, actions.len(), actions.len() + 1] {
            reached.push((
                format!("{how}, pages of {size}"),
                every_page(&mgn, &how, "ListRemoteSourceActions", &request, size).await,
            ));
        }
        for (how_reached, items) in reached {
            assert_eq!(
                items.len(),
                actions.len(),
                "case {how_reached:?}: the listing must carry every action, got {items:?}"
            );
            for (case, _, arn, owed) in &actions {
                let item = element_by_arn(case, &how_reached, &items, arn);
                let answered_by = format!("ListRemoteSourceActions ({how_reached})");
                assert_eq!(
                    reported_timeout(case, &answered_by, &item),
                    *owed,
                    "case {case:?}: {answered_by} must report the held time {owed}, got {:?}",
                    item["timeoutSeconds"]
                );
            }
        }
    }

    // A listing selecting ONE action reports that action's own time too.
    for (case, id, arn, owed) in &actions {
        let items = page(
            &mgn,
            case,
            "ListRemoteSourceActions",
            &json!({"filters": {"remoteSourceActionIDs": [id]}}),
        )
        .await;
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: a filter naming one action selects it alone, got {items:?}"
        );
        let item = element_by_arn(case, "ListRemoteSourceActions (one id)", &items, arn);
        assert_eq!(
            reported_timeout(case, "ListRemoteSourceActions (one id)", &item),
            *owed,
            "case {case:?}: the selected action must report the held time {owed}, got {:?}",
            item["timeoutSeconds"]
        );
    }
}

/// An update establishes a new held time only where it names one, and only on the action
/// it names: what it leaves is what the listing reports for that action, while every other
/// action keeps the time its own create established.
#[tokio::test]
async fn an_update_moves_only_the_named_actions_held_timeout() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let rows = timeout_rows();
    let mut actions: Vec<(&str, String, String, i64)> = Vec::new();
    for (ordinal, (case, requested)) in rows.iter().copied().enumerate() {
        let created = answer(
            &mgn,
            case,
            "CreateRemoteSourceAction",
            &create_request(ordinal, requested),
            201,
        )
        .await;
        let id = created["remoteSourceActionID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no remoteSourceActionID in {created:?}"))
            .to_string();
        actions.push((case, id, arn_of(case, &created), held_timeout(requested)));
    }

    // Each action in turn: an update naming only the description leaves its time where the
    // create put it, and one naming a time moves it — to the NEXT row's value, so an answer
    // carrying some other action's time is caught.
    for index in 0..actions.len() {
        let (case, id, arn, held) = actions[index].clone();

        let described = answer(
            &mgn,
            case,
            "UpdateRemoteSourceAction",
            &json!({"remoteSourceActionID": id, "description": "edited, no timeout named"}),
            200,
        )
        .await;
        assert_eq!(
            reported_timeout(case, "UpdateRemoteSourceAction (no timeout named)", &described),
            held,
            "case {case:?}: an update naming no time must leave the held time {held}, got {:?}",
            described["timeoutSeconds"]
        );

        let moved_to = held_timeout(rows[(index + 1) % rows.len()].1);
        let updated = answer(
            &mgn,
            case,
            "UpdateRemoteSourceAction",
            &json!({"remoteSourceActionID": id, "timeoutSeconds": moved_to}),
            200,
        )
        .await;
        assert_eq!(
            reported_timeout(case, "UpdateRemoteSourceAction (timeout named)", &updated),
            moved_to,
            "case {case:?}: an update naming {moved_to} must establish it, got {:?}",
            updated["timeoutSeconds"]
        );
        actions[index] = (case, id, arn, moved_to);

        // Every action's time, as the listing reports it after this update.
        let items = page(&mgn, case, "ListRemoteSourceActions", &json!({})).await;
        for (other_case, _, other_arn, owed) in &actions {
            let item = element_by_arn(other_case, "ListRemoteSourceActions", &items, other_arn);
            assert_eq!(
                reported_timeout(other_case, "ListRemoteSourceActions", &item),
                *owed,
                "case {case:?}: after the update, {other_case:?} must still report {owed}, got \
                 {:?}",
                item["timeoutSeconds"]
            );
        }
    }
}

/// A `timeoutSeconds` past a published bound never establishes a held time: the request is
/// refused with 400 and the account's actions keep the times they held.
///
/// The CODE such a body-constraint refusal carries is the front end's own, which
/// `request_body_validation.rs` states; what this suite pins is that no held time moved.
#[tokio::test]
async fn a_timeout_past_a_published_bound_establishes_nothing() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let created = answer(
        &mgn,
        "the action under test",
        "CreateRemoteSourceAction",
        &create_request(0, Some(1_800)),
        201,
    )
    .await;
    let id = created["remoteSourceActionID"]
        .as_str()
        .expect("the create answers a remoteSourceActionID")
        .to_string();
    let arn = arn_of("the action under test", &created);
    let held = held_timeout(Some(1_800));

    // One step past each published bound, and values far outside it on either side.
    for (case, seconds) in [
        ("one second below the published minimum", TIMEOUT_MIN - 1),
        ("one second above the published maximum", TIMEOUT_MAX + 1),
        ("no time at all", 0),
        ("a negative time", -1),
        ("far above the published maximum", TIMEOUT_MAX * 10),
    ] {
        let (status, refusal) = mgn
            .call(
                "CreateRemoteSourceAction",
                &json!({
                    "name": format!("refused-{seconds}"),
                    "ssmParameterName": format!("{MANAGED_PREFIX}refused"),
                    "timeoutSeconds": seconds,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a create naming {seconds} must be refused with 400, got {status} \
             with {refusal:?} ({})",
            error_code(&refusal)
        );

        let (status, refusal) = mgn
            .call(
                "UpdateRemoteSourceAction",
                &json!({"remoteSourceActionID": id, "timeoutSeconds": seconds}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an update naming {seconds} must be refused with 400, got {status} \
             with {refusal:?} ({})",
            error_code(&refusal)
        );

        // Nothing was stored, and the action under test still holds what its create left.
        let items = page(&mgn, case, "ListRemoteSourceActions", &json!({})).await;
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: a refused create must store no action, got {items:?}"
        );
        let item = element_by_arn(case, "ListRemoteSourceActions", &items, &arn);
        assert_eq!(
            reported_timeout(case, "ListRemoteSourceActions", &item),
            held,
            "case {case:?}: a refused write must leave the held time {held}, got {:?}",
            item["timeoutSeconds"]
        );
    }
}
