// SPDX-License-Identifier: CC0-1.0

//! The script timeout a remote source action holds, as `ListRemoteSourceActions` reports it
//! for an account that is NOT the one the request is signed for.
//!
//! THE RULE UNDER TEST: a listed record reports the members its own last write established,
//! and the account a record lives in partitions the store — so every item of a
//! `ListRemoteSourceActions` page reports the timeout that action's own write left,
//! whichever account holds it, whichever account the read is served for, and whichever page
//! the action lands on; an action of another account is never listed, and a write in one
//! account moves no time in another.
//!
//! Grounded in the model: `RemoteSourceAction.timeoutSeconds` targets
//! `RemoteSourceActionTimeoutSeconds`, an integer of `@range` 60..5400 documented "the
//! maximum time, in seconds, that the script can run on each source server", and
//! `ListRemoteSourceActions` reports `items` as a list of that structure under an optional
//! `accountID` (`smithy_query(query="operation",operation="ListRemoteSourceActions")`).
//!
//! `remote_source_action_timeout_is_reported_per_action.rs` pins the member across page
//! sizes, selections and updates for the signed-for account, and owns the row table this
//! suite drives; `remote_source_action_timeout_survives_other_writes.rs` pins what other
//! writes to the SAME account leave. What is pinned HERE is the orthogonal account
//! dimension, so a listing that reported another account's record — or dropped the member
//! for a record read under an explicit `accountID` — is caught. The harness (`Mgn`, the
//! account constants) is `application_lifecycle.rs`'s, the paging helpers are
//! `materialised_members_on_every_answer.rs`'s, and the managed parameter prefix is
//! `remote_source_action_parameter_prefix.rs`'s.

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};
use crate::materialised_members_on_every_answer::{
    answer, arn_of, element_by_arn, every_page, page,
};
use crate::remote_source_action_timeout_is_reported_per_action::{
    create_request, held_timeout, reported_timeout, timeout_rows,
};

/// One action under test: the row it stands for, the account holding it, its minted id, its
/// ARN and the time it holds.
#[derive(Clone)]
struct Action {
    case: String,
    account: &'static str,
    id: String,
    arn: String,
    held: i64,
}

/// The two accounts this suite partitions across: the one the request is signed for, and
/// one reached only by naming `accountID`.
fn accounts() -> [&'static str; 2] {
    [EMULATOR_ACCOUNT, OTHER_ACCOUNT]
}

/// An onboarded service holding one source action per row in EACH account, the rows rotated
/// per account so the same ordinal holds a DIFFERENT time in each — an answer carrying the
/// other account's record is then visible in the reported time, not only in the count.
async fn two_accounts_holding_one_action_per_row() -> (Mgn, Vec<Action>) {
    let mgn = Mgn::new();
    mgn.initialize().await;
    // `InitializeService` onboards only the account its caller is signed for, so the second
    // account is onboarded in the store directly, as the cross-account rows of
    // `remote_source_action_not_found_wording.rs` do.
    assert!(
        mgn.store().lock().initialize_account(OTHER_ACCOUNT),
        "the second account must be onboarded for the cross-account rows"
    );

    let rows = timeout_rows();
    let mut actions = Vec::new();
    for (rotation, account) in accounts().into_iter().enumerate() {
        for ordinal in 0..rows.len() {
            let (row, requested) = rows[(ordinal + rotation) % rows.len()];
            // The same names and parameters in both accounts: a name identifies an action
            // WITHIN one account, so the listing must select by the action's own ARN.
            let mut request = create_request(ordinal, requested);
            request["accountID"] = json!(account);
            let case = format!("{row}, account {account}");
            let created = answer(&mgn, &case, "CreateRemoteSourceAction", &request, 201).await;
            let held = held_timeout(requested);
            assert_eq!(
                reported_timeout(&case, "CreateRemoteSourceAction", &created),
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
                account,
                id,
                arn: arn_of("the created action", &created),
                held,
            });
        }
    }
    (mgn, actions)
}

/// Every item of every page an account's listing answers reports that action's own held
/// time, and carries no action of the other account.
async fn assert_each_account_lists_its_own_held_times(mgn: &Mgn, after: &str, actions: &[Action]) {
    for account in accounts() {
        let owed: Vec<&Action> = actions.iter().filter(|a| a.account == account).collect();
        let request = json!({"accountID": account});
        let how = format!("account {account} after {after}");
        let mut reached = vec![(
            how.clone(),
            page(mgn, &how, "ListRemoteSourceActions", &request).await,
        )];
        for size in [1usize, 2, owed.len()] {
            reached.push((
                format!("{how}, pages of {size}"),
                every_page(mgn, &how, "ListRemoteSourceActions", &request, size).await,
            ));
        }
        for (how_reached, items) in reached {
            assert_eq!(
                items.len(),
                owed.len(),
                "case {how_reached:?}: the listing must carry this account's actions alone, got \
                 {items:?}"
            );
            for action in &owed {
                let answered_by = format!("ListRemoteSourceActions ({how_reached})");
                let item = element_by_arn(&action.case, &answered_by, &items, &action.arn);
                assert_eq!(
                    reported_timeout(&action.case, &answered_by, &item),
                    action.held,
                    "case {case:?}: {answered_by} must report the held time {held}, got {:?}",
                    item["timeoutSeconds"],
                    case = action.case,
                    held = action.held,
                );
            }
            let foreign: Vec<&Value> = items
                .iter()
                .filter(|item| {
                    let arn = item["arn"].as_str().unwrap_or_default();
                    !owed.iter().any(|action| action.arn == arn)
                })
                .collect();
            assert!(
                foreign.is_empty(),
                "case {how_reached:?}: the listing must carry no action of another account, got \
                 {foreign:?}"
            );
        }
    }
}

/// The signed-for account's listing is the same whether the request names `accountID` or
/// leaves it to the account the request is signed for.
#[tokio::test]
async fn the_signed_for_account_reads_the_same_held_times_either_way() {
    let (mgn, actions) = two_accounts_holding_one_action_per_row().await;

    let implicit = page(&mgn, "no accountID member", "ListRemoteSourceActions", &json!({})).await;
    let named = page(
        &mgn,
        "the own account named",
        "ListRemoteSourceActions",
        &json!({"accountID": EMULATOR_ACCOUNT}),
    )
    .await;
    assert_eq!(
        implicit, named,
        "the signed-for account's listing must not depend on whether accountID names it: \
         {implicit:?} vs {named:?}"
    );
    for action in actions.iter().filter(|a| a.account == EMULATOR_ACCOUNT) {
        let item = element_by_arn(&action.case, "ListRemoteSourceActions", &implicit, &action.arn);
        assert_eq!(
            reported_timeout(&action.case, "ListRemoteSourceActions", &item),
            action.held,
            "case {case:?}: the listing must report the held time {held}, got {:?}",
            item["timeoutSeconds"],
            case = action.case,
            held = action.held,
        );
    }
}

/// Each account's listing reports its own actions' held times, across page sizes and
/// resumed pages, and a write in one account moves no time in the other.
#[tokio::test]
async fn each_account_lists_its_own_actions_held_timeouts() {
    let (mgn, mut actions) = two_accounts_holding_one_action_per_row().await;
    assert_each_account_lists_its_own_held_times(&mgn, "the creates", &actions).await;

    // An update in each account in turn: the time it names is established on THAT account's
    // action alone, and the identically named action of the other account keeps its own.
    let rows = timeout_rows();
    for index in 0..actions.len() {
        let action = actions[index].clone();
        let moved_to = held_timeout(rows[(index + 2) % rows.len()].1);
        let updated = answer(
            &mgn,
            &action.case,
            "UpdateRemoteSourceAction",
            &json!({
                "remoteSourceActionID": action.id,
                "accountID": action.account,
                "timeoutSeconds": moved_to,
            }),
            200,
        )
        .await;
        assert_eq!(
            reported_timeout(&action.case, "UpdateRemoteSourceAction", &updated),
            moved_to,
            "case {case:?}: an update naming {moved_to} must establish it, got {:?}",
            updated["timeoutSeconds"],
            case = action.case,
        );
        actions[index].held = moved_to;
        assert_each_account_lists_its_own_held_times(&mgn, &action.case, &actions).await;
    }
}

/// A source action of another account is not reachable from this one: an update naming it
/// is refused, and every held time stays where its own account's write left it.
#[tokio::test]
async fn a_write_aimed_at_another_accounts_action_moves_no_held_time() {
    let (mgn, actions) = two_accounts_holding_one_action_per_row().await;

    for action in &actions {
        // The SAME id, read in the other account: the store is partitioned by account, so
        // the id names nothing there.
        let elsewhere = accounts()
            .into_iter()
            .find(|account| *account != action.account)
            .expect("the suite spans two accounts");
        let (status, refusal) = mgn
            .call(
                "UpdateRemoteSourceAction",
                &json!({
                    "remoteSourceActionID": action.id,
                    "accountID": elsewhere,
                    "timeoutSeconds": 3_600,
                }),
            )
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: an update served for {elsewhere} must not reach the action, got \
             {status} with {refusal:?}",
            case = action.case,
        );
    }

    assert_each_account_lists_its_own_held_times(&mgn, "the cross-account refusals", &actions).await;
}
