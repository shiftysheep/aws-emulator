// SPDX-License-Identifier: CC0-1.0

//! What `DescribeConformancePackStatus` reports for a pack that is DEPLOYED AGAIN, end to
//! end over the wire.
//!
//! The rule pinned here: a conformance pack reports its CREATION states for every
//! deployment of it — the one that created it and every later one a `PutConformancePack`
//! for the same name re-requests — so the state is `CREATE_IN_PROGRESS` while a deployment
//! runs and then `CREATE_COMPLETE`, or `CREATE_FAILED` where that deployment could not
//! create what the template declares; what reports that a re-requested deployment RAN is
//! `LastUpdateCompletedTime` advancing ("last time when conformation pack creation and
//! update was successful"), never the state being relabelled as an update's. Recorded
//! behaviour: the model's `ConformancePackState` enumerates `UPDATE_IN_PROGRESS`,
//! `UPDATE_COMPLETE` and `UPDATE_FAILED` among the values the member may carry, and the
//! recording of a redeploy shows this path does not reach them. Whichever deployment it
//! is, the `ConformancePackStatusReason` is carried exactly where that deployment FAILED,
//! and `StackArn` exactly where a CloudFormation stack backs the pack — a pack whose
//! creation failed has none until a deployment of it is performed, and one that has a
//! stack keeps it.
//!
//! Why it matters: a client's wait-for-pack-ready loop polls this read for
//! `CREATE_COMPLETE` or `CREATE_FAILED` and treats every other value as not settled yet,
//! so a pack parked in a state outside that set never lets such a loop terminate. Every
//! wait here IS that loop.
//!
//! The rows differ along what the rule generalises over: what the pack's creation settled
//! to and what the deployment that follows it settles to, over both outcomes of each, with
//! the reason for the failure differing too (a declared rule the account could not create,
//! and one Config could not name), and each row then deploys the pack a THIRD time, so the
//! rule is read over a second-and-later deployment rather than only over the first
//! redeploy. Every case drives the emulator the way a client does — an `awsJson1_1`
//! `POST /` through the same `MultiServiceRouter` the production router builds, using the
//! `Emulator` harness `config_setup_and_rule_loop` defines — and every wait is for the
//! CONDITION a deployment settling is.

use std::time::{Duration, Instant};

use serde_json::Value;
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    CONFORMANCE_PACK_STATE_CREATE_COMPLETE, CONFORMANCE_PACK_STATE_CREATE_FAILED,
    CONFORMANCE_PACK_STATE_CREATE_IN_PROGRESS, CONFORMANCE_PACK_TYPE_CUSTOM,
    GENERATED_CONFIG_RULE_NAME_MAX_LENGTH,
};

use crate::config_setup_and_rule_loop::Emulator;
use crate::conformance_pack_type_and_stack_identity::status;
use crate::conformance_packs::{both_dimensions_template, pack_from_body};

/// How long a deployment is given to settle before the test gives up on it: far more than
/// the span the service owes one, so no case here depends on how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How often the pack's status is looked at again while a deployment is still running.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The states a client's wait-for-pack-ready loop treats as settled: the terminal states of
/// a pack's deployment.
const TERMINAL_STATES: [&str; 2] = [
    CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
    CONFORMANCE_PACK_STATE_CREATE_FAILED,
];

/// The `ConformancePackState` values an UPDATE of a pack would be reported in, from the
/// member's own model doc (`smithy_query(query="doc",
/// shape="ConformancePackStatusDetail", member="ConformancePackState")`: "UPDATE_IN_PROGRESS
/// when a conformance pack update is in progress for an account", "UPDATE_COMPLETE when a
/// conformance pack has been successfully updated in your account", "UPDATE_FAILED when a
/// conformance pack update failed in your account"). Written out here rather than read from
/// the service's own constants so this suite PINS that a redeploy reaches none of them.
const UPDATE_STATES: [&str; 3] = ["UPDATE_IN_PROGRESS", "UPDATE_COMPLETE", "UPDATE_FAILED"];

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
    redeployed_from: String,
    redeployment_settles_at: &'static str,
}

/// The deployments this suite reads back: both outcomes of a creation, each followed by
/// both outcomes of a redeploy.
fn rows() -> Vec<Row> {
    // A template whose declared rule is one no `PutConfigRule` would accept — it is
    // scoped by both a resource and a tag — so the deployment that would create it cannot
    // be performed; and one whose declared name is past the published bound on a Config
    // rule's name, so Config cannot name the rule at all.
    let unusable = || both_dimensions_template("both-dimensions-rule");
    let unnameable = || template(&["n".repeat(GENERATED_CONFIG_RULE_NAME_MAX_LENGTH + 1)]);
    vec![
        Row {
            case: "a created pack redeployed from a template Config can deploy",
            created_from: template(&["first-rule"]),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
            redeployed_from: template(&["second-rule"]),
            redeployment_settles_at: CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
        },
        Row {
            case: "a created pack redeployed from a template declaring a rule it cannot create",
            created_from: template(&["first-rule"]),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
            redeployed_from: unusable(),
            redeployment_settles_at: CONFORMANCE_PACK_STATE_CREATE_FAILED,
        },
        Row {
            case: "a pack whose creation failed, redeployed from a template it can deploy",
            created_from: unusable(),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_FAILED,
            redeployed_from: template(&["second-rule"]),
            redeployment_settles_at: CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
        },
        Row {
            case: "a pack whose creation failed and whose redeploy cannot be performed either",
            created_from: unusable(),
            creation_settles_at: CONFORMANCE_PACK_STATE_CREATE_FAILED,
            redeployed_from: unnameable(),
            redeployment_settles_at: CONFORMANCE_PACK_STATE_CREATE_FAILED,
        },
    ]
}

/// What a status row says about the deployment it reports: its state, whether it carries a
/// failure reason, and whether it names a CloudFormation stack.
fn reported(case: &str, detail: &Value) -> (String, bool, bool) {
    let state = detail["ConformancePackState"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ConformancePackState, got {detail}"))
        .to_string();
    assert!(
        !UPDATE_STATES.contains(&state.as_str()),
        "case {case:?}: a deployment of a pack is reported in the pack's creation states, \
         never in one of {UPDATE_STATES:?}, got {detail}"
    );
    (
        state,
        detail
            .get("ConformancePackStatusReason")
            .is_some_and(|reason| reason.as_str().is_some_and(|text| !text.is_empty())),
        detail.get("StackArn").is_some(),
    )
}

/// The instant a status detail reports its pack's last finished deployment finished at,
/// where it reports one.
fn completed_at(detail: &Value) -> Option<f64> {
    detail["LastUpdateCompletedTime"].as_f64()
}

/// Wait the way a client waits for a pack to be ready after deploying it: look at the
/// status again until it reports a TERMINAL state together with a
/// `LastUpdateCompletedTime` past `after`, and answer that status detail.
///
/// A CONDITION, polled: the span a deployment takes belongs to the service, so no case
/// here may depend on how fast the host runs. `after` is `None` for the pack's first
/// deployment, which has no earlier finish instant to pass.
async fn ready(case: &str, emulator: &Emulator, name: &str, after: Option<f64>) -> Value {
    let give_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let detail = status(case, emulator, name).await;
        let state = detail["ConformancePackState"].as_str().unwrap_or_default();
        let advanced = match after {
            None => completed_at(&detail).is_some(),
            Some(after) => completed_at(&detail).is_some_and(|at| at > after),
        };
        if TERMINAL_STATES.contains(&state) && advanced {
            return detail;
        }
        assert!(
            Instant::now() < give_up_at,
            "case {case:?}: the deployment of {name:?} never reported one of {TERMINAL_STATES:?} \
             with a finish instant past {after:?}, last status {detail}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Assert the pack's finish instant advanced past `previous` and answer the new one.
fn advanced(case: &str, detail: &Value, previous: Option<f64>) -> f64 {
    let completed = completed_at(detail).unwrap_or_else(|| {
        panic!("case {case:?}: a deployment that settled reports when it finished, got {detail}")
    });
    if let Some(previous) = previous {
        assert!(
            completed > previous,
            "case {case:?}: expected the re-requested deployment to advance the finish instant \
             past {previous}, got {completed} in {detail}"
        );
    }
    completed
}

#[tokio::test]
async fn a_redeployed_pack_keeps_reporting_its_creation_states_and_advances_its_finish_instant() {
    for row in rows() {
        let Row {
            case,
            created_from,
            creation_settles_at,
            redeployed_from,
            redeployment_settles_at,
        } = row;
        let emulator = Emulator::new();
        let name = "redeployed-pack";

        emulator
            .ok("PutConformancePack", &pack_from_body(name, &created_from))
            .await;
        let created = ready(case, &emulator, name, None).await;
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
        let creation_finished_at = advanced(case, &created, None);

        // The second call deploys the SAME pack. Whatever this read catches — the
        // deployment still running, or the state it settled at — it is one of the pack's
        // CREATION states, and while that deployment runs the finish instant the pack
        // reports is still the one before it.
        emulator
            .ok("PutConformancePack", &pack_from_body(name, &redeployed_from))
            .await;
        let in_flight = status(case, &emulator, name).await;
        let (running, _, _) = reported(case, &in_flight);
        assert!(
            running == CONFORMANCE_PACK_STATE_CREATE_IN_PROGRESS
                || running == redeployment_settles_at,
            "case {case:?}: expected the redeployed pack to report \
             {CONFORMANCE_PACK_STATE_CREATE_IN_PROGRESS} or {redeployment_settles_at}, got \
             {in_flight}"
        );

        let redeployed = ready(case, &emulator, name, Some(creation_finished_at)).await;
        let (state, carries_reason, carries_stack) = reported(case, &redeployed);
        assert_eq!(
            state, redeployment_settles_at,
            "case {case:?}: expected the redeploy to settle at {redeployment_settles_at}, got \
             {redeployed}"
        );
        assert_eq!(
            carries_reason,
            redeployment_settles_at == CONFORMANCE_PACK_STATE_CREATE_FAILED,
            "case {case:?}: the reason is carried exactly where the redeploy failed, got \
             {redeployed}"
        );
        // A pack that had a stack keeps it; a pack that had none is given one exactly by a
        // deployment that is performed.
        let redeployment_performed =
            redeployment_settles_at == CONFORMANCE_PACK_STATE_CREATE_COMPLETE;
        assert_eq!(
            carries_stack,
            creation_performed || redeployment_performed,
            "case {case:?}: a pack names a stack exactly where one backs it, got {redeployed}"
        );
        if creation_performed {
            assert_eq!(
                redeployed.get("StackArn").cloned(),
                stack_of_creation,
                "case {case:?}: a redeploy keeps the stack the pack was created as, got \
                 {redeployed}"
            );
        }
        // The pack is the SAME pack throughout: a redeploy changes what it reports about
        // its deployment, not which resource it is.
        assert_eq!(
            (
                redeployed["ConformancePackId"].clone(),
                redeployed["ConformancePackArn"].clone(),
            ),
            identity,
            "case {case:?}: expected the pack's identity to be unchanged, got {redeployed}"
        );
        assert_eq!(
            redeployed["Type"].as_str(),
            Some(CONFORMANCE_PACK_TYPE_CUSTOM),
            "case {case:?}: the redeployed pack is still the account's own, got {redeployed}"
        );
        let redeployment_finished_at = advanced(case, &redeployed, Some(creation_finished_at));

        // And a THIRD deployment of the same pack is no different: the second-and-later
        // deployment is reported the same way the first redeploy was.
        emulator
            .ok("PutConformancePack", &pack_from_body(name, &created_from))
            .await;
        let again = ready(case, &emulator, name, Some(redeployment_finished_at)).await;
        let (state, _, _) = reported(case, &again);
        assert_eq!(
            state, creation_settles_at,
            "case {case:?}: expected the third deployment to settle at {creation_settles_at}, \
             got {again}"
        );
        advanced(case, &again, Some(redeployment_finished_at));
    }
}
