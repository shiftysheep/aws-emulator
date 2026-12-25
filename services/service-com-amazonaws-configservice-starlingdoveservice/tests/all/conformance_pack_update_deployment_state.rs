// SPDX-License-Identifier: CC0-1.0

//! WHICH deployment of a conformance pack `DescribeConformancePackStatus` reports, and
//! how that deployment settled, end to end over the wire.
//!
//! The rule pinned here: a pack's status row reports the outcome of the deployment that
//! is actually running on it. A pack's FIRST deployment is its creation, so it moves
//! through the creation states (`CREATE_IN_PROGRESS`, then `CREATE_COMPLETE` or
//! `CREATE_FAILED`); a deployment requested for a pack this account already holds updates
//! that pack — "`PutConformancePack` is an idempotent API. Subsequent requests won't
//! create a duplicate resource if one was already created" — so it moves through the
//! update states (`UPDATE_IN_PROGRESS`, then `UPDATE_COMPLETE` or `UPDATE_FAILED`), which
//! is what the model's own `ConformancePackState` doc states
//! (`smithy_query(query="doc", shape="ConformancePackStatusDetail",
//! member="ConformancePackState")`: "UPDATE_COMPLETE when a conformance pack has been
//! successfully updated in your account", "UPDATE_FAILED when a conformance pack update
//! failed in your account"). Whichever deployment it is, the `ConformancePackStatusReason`
//! is carried exactly where that deployment FAILED, and `StackArn` exactly where a
//! CloudFormation stack backs the pack — a pack whose creation failed has none until a
//! deployment of it is performed, and one that has a stack keeps it.
//!
//! The rows differ along what the rule generalises over: what the pack's creation settled
//! to and what the deployment that follows it settles to, over both outcomes of each, with
//! the reason for the failure differing too (a declared rule the account could not create,
//! and one Config could not name). Every case drives the emulator the way a client does —
//! an `awsJson1_1` `POST /` through the same `MultiServiceRouter` the production router
//! builds, using the `Emulator` harness `config_setup_and_rule_loop` defines — and every
//! wait is for the CONDITION a deployment settling is, polled by the one helper every
//! suite here shares.

use serde_json::Value;
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    CONFORMANCE_PACK_STATE_CREATE_COMPLETE, CONFORMANCE_PACK_STATE_CREATE_FAILED,
    CONFORMANCE_PACK_STATE_CREATE_IN_PROGRESS, CONFORMANCE_PACK_STATE_UPDATE_COMPLETE,
    CONFORMANCE_PACK_STATE_UPDATE_FAILED, CONFORMANCE_PACK_STATE_UPDATE_IN_PROGRESS,
    CONFORMANCE_PACK_TYPE_CUSTOM, GENERATED_CONFIG_RULE_NAME_MAX_LENGTH,
};

use crate::config_setup_and_rule_loop::Emulator;
use crate::conformance_pack_type_and_stack_identity::{settled, status};
use crate::conformance_packs::{both_dimensions_template, pack_from_body};

/// A template declaring one Config rule per name in `declared`, built by the ONE
/// conformance pack template builder this crate's suites share
/// ([`crate::conformance_pack_compliance::template`]).
fn template(declared: &[impl AsRef<str>]) -> String {
    let names: Vec<&str> = declared.iter().map(AsRef::as_ref).collect();
    crate::conformance_pack_compliance::template(&names)
}

/// One row: the case, the template the pack is CREATED from with the state that creation
/// settles at, and the template it is then redeployed from with the state that deployment
/// settles at.
struct Row {
    case: &'static str,
    created_from: String,
    creation_settles_at: &'static str,
    updated_from: String,
    update_settles_at: &'static str,
}

/// The deployments this suite reads back: both outcomes of a creation, each followed by
/// both outcomes of an update.
fn rows() -> Vec<Row> {
    // A template whose declared rule is one no `PutConfigRule` would accept — it is
    // scoped by both a resource and a tag — so the deployment that would create it cannot
    // be performed; and one whose declared name is past the published bound on a Config
    // rule's name, so Config cannot name the rule at all.
    let unusable = || both_dimensions_template("both-dimensions-rule");
    let unnameable = || template(&["n".repeat(GENERATED_CONFIG_RULE_NAME_MAX_LENGTH + 1)]);
    vec![
        Row {
            case: "a created pack updated from a template Config can deploy",
            created_from: template(&["first-rule"]),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
            updated_from: template(&["second-rule"]),
            update_settles_at: CONFORMANCE_PACK_STATE_UPDATE_COMPLETE,
        },
        Row {
            case: "a created pack updated from a template declaring a rule it cannot create",
            created_from: template(&["first-rule"]),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
            updated_from: unusable(),
            update_settles_at: CONFORMANCE_PACK_STATE_UPDATE_FAILED,
        },
        Row {
            case: "a pack whose creation failed, updated from a template it can deploy",
            created_from: unusable(),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_FAILED,
            updated_from: template(&["second-rule"]),
            update_settles_at: CONFORMANCE_PACK_STATE_UPDATE_COMPLETE,
        },
        Row {
            case: "a pack whose creation failed and whose update cannot be performed either",
            created_from: unusable(),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_FAILED,
            updated_from: unnameable(),
            update_settles_at: CONFORMANCE_PACK_STATE_UPDATE_FAILED,
        },
    ]
}

/// Whether `state` is one of the states a deployment that FAILED settles at.
fn failed(state: &str) -> bool {
    state == CONFORMANCE_PACK_STATE_CREATE_FAILED || state == CONFORMANCE_PACK_STATE_UPDATE_FAILED
}

/// What a status row says about the deployment it reports: its state, whether it carries a
/// failure reason, and whether it names a CloudFormation stack.
fn reported(case: &str, detail: &Value) -> (String, bool, bool) {
    let state = detail["ConformancePackState"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ConformancePackState, got {detail}"))
        .to_string();
    (
        state,
        detail
            .get("ConformancePackStatusReason")
            .is_some_and(|reason| reason.as_str().is_some_and(|text| !text.is_empty())),
        detail.get("StackArn").is_some(),
    )
}

#[tokio::test]
async fn a_redeployed_pack_reports_the_update_it_is_running_and_what_that_update_settled_to() {
    for row in rows() {
        let Row {
            case,
            created_from,
            creation_settles_at,
            updated_from,
            update_settles_at,
        } = row;
        let emulator = Emulator::new();
        let name = "redeployed-pack";

        emulator
            .ok("PutConformancePack", &pack_from_body(name, &created_from))
            .await;
        let created = settled(case, &emulator, name).await;
        let (state, carries_reason, carries_stack) = reported(case, &created);
        assert_eq!(
            state, creation_settles_at,
            "case {case:?}: expected the pack's first deployment to settle at \
             {creation_settles_at}, got {created}"
        );
        let creation_performed = creation_settles_at == CONFORMANCE_PACK_STATE_CREATE_COMPLETE;
        assert_eq!(
            carries_reason,
            !creation_performed,
            "case {case:?}: the reason is carried exactly where the deployment failed, got \
             {created}"
        );
        assert_eq!(
            carries_stack, creation_performed,
            "case {case:?}: a stack is named exactly where the deployment created one, got \
             {created}"
        );
        let identity = (
            created["ConformancePackId"].clone(),
            created["ConformancePackArn"].clone(),
        );
        let stack_of_creation = created.get("StackArn").cloned();

        // The second call deploys the SAME pack, so it updates it. Whatever this read
        // catches — the update still running, or the state it settled at — it is the
        // UPDATE's, never a creation's.
        emulator
            .ok("PutConformancePack", &pack_from_body(name, &updated_from))
            .await;
        let in_flight = status(case, &emulator, name).await;
        let (running, _, _) = reported(case, &in_flight);
        assert!(
            running == CONFORMANCE_PACK_STATE_UPDATE_IN_PROGRESS || running == update_settles_at,
            "case {case:?}: expected the redeployed pack to report \
             {CONFORMANCE_PACK_STATE_UPDATE_IN_PROGRESS} or {update_settles_at}, got {in_flight}"
        );
        assert_ne!(
            running, CONFORMANCE_PACK_STATE_CREATE_IN_PROGRESS,
            "case {case:?}: a pack this account already holds is not being created, got \
             {in_flight}"
        );

        let updated = settled(case, &emulator, name).await;
        let (state, carries_reason, carries_stack) = reported(case, &updated);
        assert_eq!(
            state, update_settles_at,
            "case {case:?}: expected the update to settle at {update_settles_at}, got {updated}"
        );
        assert_eq!(
            carries_reason,
            failed(update_settles_at),
            "case {case:?}: the reason is carried exactly where the update failed, got {updated}"
        );
        // A pack that had a stack keeps it; a pack that had none is given one exactly by a
        // deployment that is performed.
        let update_performed = update_settles_at == CONFORMANCE_PACK_STATE_UPDATE_COMPLETE;
        assert_eq!(
            carries_stack,
            creation_performed || update_performed,
            "case {case:?}: a pack names a stack exactly where one backs it, got {updated}"
        );
        if creation_performed {
            assert_eq!(
                updated.get("StackArn").cloned(),
                stack_of_creation,
                "case {case:?}: a redeploy keeps the stack the pack was created as, got {updated}"
            );
        }
        // The pack is the SAME pack throughout: the update changes what it reports about
        // its deployment, not which resource it is.
        assert_eq!(
            (
                updated["ConformancePackId"].clone(),
                updated["ConformancePackArn"].clone(),
            ),
            identity,
            "case {case:?}: expected the pack's identity to be unchanged, got {updated}"
        );
        assert_eq!(
            updated["Type"].as_str(),
            Some(CONFORMANCE_PACK_TYPE_CUSTOM),
            "case {case:?}: the redeployed pack is still the account's own, got {updated}"
        );
    }
}
