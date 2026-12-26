// SPDX-License-Identifier: CC0-1.0

//! How a stage holding SEVERAL approval actions is carried through, and what the history
//! `ListActionExecutions` pages through then reports for the run that was driven — end to
//! end over the wire the service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! Two rules, both read off the execution plane rather than off one recorded run:
//!
//! * a run the caller starts behind another one WAITS for it rather than displacing it:
//!   `PipelineExecution$status` documents `Superseded` as "while this pipeline execution
//!   was waiting for the next stage to be completed, a newer pipeline execution advanced
//!   and continued through the pipeline instead", and a stage runs one run at a time, so
//!   the run that is INSIDE the gate keeps it, while of the runs waiting at a gate held
//!   closed the newest is the one that goes on and every older one is superseded where it
//!   stood, having recorded only the stages it really ran;
//! * within a stage, `ActionDeclaration$runOrder` ("the order in which actions are run")
//!   groups the actions: every action of one group becomes `InProgress` together and an
//!   approval action then publishes the `ActionExecution$token` that `PutApprovalResult`
//!   answers, and the group after it is not reached until every action of the group before
//!   it has settled. One action execution is recorded per action the run REACHES, and
//!   `ListActionExecutions` filtered by that run reports exactly those, ordered by when
//!   each one STARTED rather than by action name.
//!
//! The rows span what the rules generalise over: how many approval actions the gated stage
//! declares, how its run orders group them (one per group, several sharing a group, a
//! single group), and whether the alphabetical order of the action names agrees with the
//! order the run orders put them in or contradicts it.
//!
//! The harness is the execution plane's own (`tests/all/execution_engine.rs`), so every
//! assertion goes through the router the production emulator builds.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, declaration, source_stage, status_of, wait_for_terminal, Emulator, WAIT,
};

/// How long a poll waits before it re-reads what it is waiting for.
const POLL: Duration = Duration::from_millis(25);

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "approval-order-source";

/// The source object's key.
const SOURCE_KEY: &str = "source.zip";

/// The artifact the source action produces.
const ARTIFACT: &str = "SourceOutput";

/// The name of the stage whose approval actions each row drives.
const GATE: &str = "Approve";

/// One declared approval action: the name it is declared under and the `runOrder` it
/// declares.
type Declared = (&'static str, i64);

/// One manual-approval action: it holds its run order until `PutApprovalResult` answers
/// the token it publishes.
fn approval_action(name: &str, run_order: i64) -> Value {
    json!({
        "name": name,
        "runOrder": run_order,
        "actionTypeId": {
            "category": "Approval", "owner": "AWS", "provider": "Manual", "version": "1",
        },
    })
}

/// The `actionStates` of the gated stage, by action name, as `GetPipelineState` reports
/// them.
async fn gate_actions(emulator: &Emulator, pipeline: &str) -> BTreeMap<String, Value> {
    let state = emulator
        .ok("GetPipelineState", &json!({"name": pipeline}))
        .await;
    state["stageStates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|reported| reported["stageName"] == json!(GATE))
        .filter_map(|reported| reported["actionStates"].as_array())
        .flatten()
        .map(|reported| {
            (
                reported["actionName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                reported.clone(),
            )
        })
        .collect()
}

/// Poll until every action of `group` is `InProgress` and carries an approval token,
/// answering the token each one published.
async fn wait_for_tokens(
    emulator: &Emulator,
    pipeline: &str,
    group: &[&str],
    case: &str,
) -> BTreeMap<String, String> {
    let deadline = Instant::now() + WAIT;
    loop {
        let reported = gate_actions(emulator, pipeline).await;
        let tokens: BTreeMap<String, String> = group
            .iter()
            .filter_map(|name| {
                let latest = &reported.get(*name)?["latestExecution"];
                match latest["status"] == json!("InProgress") {
                    true => Some(((*name).to_string(), latest["token"].as_str()?.to_string())),
                    false => None,
                }
            })
            .collect();
        if tokens.len() == group.len() {
            return tokens;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run order {group:?} never published a token for every one \
             of its actions, got {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Answer one approval.
async fn approve(emulator: &Emulator, pipeline: &str, action: &str, token: &str) {
    emulator
        .ok(
            "PutApprovalResult",
            &json!({
                "pipelineName": pipeline,
                "stageName": GATE,
                "actionName": action,
                "token": token,
                "result": {"summary": "approved by the suite", "status": "Approved"},
            }),
        )
        .await;
}

/// The `(actionName, startTime)` of every action execution `ListActionExecutions` reports
/// for one run, in the order it reports them.
async fn history(emulator: &Emulator, pipeline: &str, execution: &str) -> Vec<(String, f64)> {
    let page = emulator
        .ok(
            "ListActionExecutions",
            &json!({
                "pipelineName": pipeline,
                "filter": {"pipelineExecutionId": execution},
            }),
        )
        .await;
    page["actionExecutionDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("a listing reports actionExecutionDetails, got {page}"))
        .iter()
        .map(|detail| {
            (
                detail["actionName"].as_str().unwrap_or_default().to_string(),
                detail["startTime"].as_f64().unwrap_or_else(|| {
                    panic!("an action execution reports when it started, got {detail}")
                }),
            )
        })
        .collect()
}

/// Poll `ListActionExecutions` until the run has recorded `expected` action executions.
async fn wait_for_history(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    expected: usize,
    case: &str,
) -> Vec<(String, f64)> {
    let deadline = Instant::now() + WAIT;
    loop {
        let reported = history(emulator, pipeline, execution).await;
        if reported.len() >= expected {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run recorded fewer than {expected} action executions, got \
             {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Poll until the run the pipeline's CREATION started has been superseded by the run the
/// caller started behind the held boundary, answering its id.
async fn wait_until_the_creation_run_is_superseded(
    emulator: &Emulator,
    pipeline: &str,
    started: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let summaries: Vec<&Value> = listed["pipelineExecutionSummaries"]
            .as_array()
            .into_iter()
            .flatten()
            .collect();
        let creation = summaries
            .iter()
            .find(|summary| summary["pipelineExecutionId"] != json!(started))
            .copied()
            .cloned();
        if let Some(creation) = creation {
            if creation["status"] == json!("Superseded") {
                return creation["pipelineExecutionId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run the creation started was never superseded by the run \
             the caller started, got {listed}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Create a pipeline with an S3 source stage and one gated stage declaring `declared`, hold
/// the gate's inbound transition where `hold`, and start a second run where `second_run` —
/// answering the id that start minted, or `None` where the pipeline's own creation run is
/// the only one.
async fn gated_pipeline(
    emulator: &Emulator,
    pipeline: &str,
    declared: &[Declared],
    hold: bool,
    second_run: bool,
) -> Option<String> {
    emulator.bucket(&artifact_bucket(pipeline)).await;
    emulator.bucket(SOURCE_BUCKET).await;
    emulator
        .put_object(SOURCE_BUCKET, SOURCE_KEY, b"the approval bytes")
        .await;
    let actions: Vec<Value> = declared
        .iter()
        .map(|(name, order)| approval_action(name, *order))
        .collect();
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                json!([
                    source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                    {"name": GATE, "actions": actions},
                ]),
                None,
            ),
        )
        .await;
    // The gate is held so that the run the creation started and the run started next are
    // both at that boundary: of the runs waiting there, the newest is the one that goes on.
    if hold {
        emulator
            .ok(
                "DisableStageTransition",
                &json!({
                    "pipelineName": pipeline,
                    "stageName": GATE,
                    "transitionType": "Inbound",
                    "reason": "holding the gate until both runs have reached it",
                }),
            )
            .await;
    }
    if !second_run {
        return None;
    }
    let started = emulator
        .ok("StartPipelineExecution", &json!({"name": pipeline}))
        .await;
    Some(
        started["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("{pipeline}: the start reports an execution id"))
            .to_string(),
    )
}

/// The declared actions grouped by run order, ascending — the order the stage runs them in.
fn run_order_groups(declared: &[Declared]) -> Vec<(i64, Vec<&'static str>)> {
    let mut groups: BTreeMap<i64, Vec<&'static str>> = BTreeMap::new();
    for (name, order) in declared {
        groups.entry(*order).or_default().push(*name);
    }
    groups.into_iter().collect()
}

#[tokio::test]
async fn a_stage_runs_its_approvals_in_run_order_and_records_one_execution_for_each() {
    let rows: Vec<(&str, Vec<Declared>)> = vec![
        (
            "one approval",
            vec![("ZebraApprove", 1)],
        ),
        (
            "two approvals, one per run order, named against the execution order",
            vec![("ZebraApprove", 1), ("AlphaApprove", 2)],
        ),
        (
            "three approvals, one per run order, named against the execution order",
            vec![("ZuluApprove", 1), ("MikeApprove", 2), ("AlphaApprove", 3)],
        ),
        (
            "two approvals sharing a run order, then a later one",
            vec![("BravoApprove", 1), ("AlphaApprove", 1), ("ZuluApprove", 2)],
        ),
        (
            "run orders need not be contiguous nor start at 1",
            vec![("ZuluApprove", 7), ("AlphaApprove", 9)],
        ),
    ];

    for (row, (case, declared)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("approval-order-{row}");
        let started = gated_pipeline(&emulator, &pipeline, declared, true, true)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the row starts a second run"));

        // The run the caller started is the one that goes on through the held gate.
        let creation =
            wait_until_the_creation_run_is_superseded(&emulator, &pipeline, &started, case).await;
        emulator
            .ok(
                "EnableStageTransition",
                &json!({
                    "pipelineName": pipeline,
                    "stageName": GATE,
                    "transitionType": "Inbound",
                }),
            )
            .await;

        // Group by group, in run order: every action of one group is InProgress with its
        // own token while no action of a later group has started at all.
        let groups = run_order_groups(declared);
        for (position, (order, group)) in groups.iter().enumerate() {
            let tokens = wait_for_tokens(&emulator, &pipeline, group, case).await;
            let reported = gate_actions(&emulator, &pipeline).await;
            for (later_order, later) in &groups[position + 1..] {
                for name in later {
                    assert!(
                        reported[*name].get("latestExecution").is_none(),
                        "case {case:?}: run order {order} is still running, so {name} (run \
                         order {later_order}) must not have started, got {:?}",
                        reported[*name]
                    );
                }
            }
            for (name, token) in &tokens {
                approve(&emulator, &pipeline, name, token).await;
            }
        }

        let answer = wait_for_terminal(&emulator, &pipeline, &started).await;
        assert_eq!(
            answer["pipelineExecution"]["status"].as_str(),
            Some("Succeeded"),
            "case {case:?}: every approval was answered, so the run succeeds, got {answer}"
        );

        // One action execution per action the run REACHED: the source action plus every
        // approval, and nothing else.
        let total = declared.len() + 1;
        let reported = wait_for_history(&emulator, &pipeline, &started, total, case).await;
        assert_eq!(
            reported.len(),
            total,
            "case {case:?}: expected one record per reached action, got {reported:?}"
        );

        // Reported by when each one STARTED, newest first — so the records fall into the
        // run-order groups in reverse, with the source action's record last.
        let starts: Vec<f64> = reported.iter().map(|(_, start)| *start).collect();
        assert!(
            starts.windows(2).all(|pair| pair[0] >= pair[1]),
            "case {case:?}: expected non-increasing startTimes, got {starts:?}"
        );
        let mut expected: Vec<Vec<String>> = vec![vec!["Src".to_string()]];
        for (_, group) in &groups {
            expected.push(group.iter().map(|name| (*name).to_string()).collect());
        }
        expected.reverse();
        let mut remaining: &[(String, f64)] = &reported;
        for group in &expected {
            let (head, tail) = remaining.split_at(group.len());
            let mut names: Vec<String> = head.iter().map(|(name, _)| name.clone()).collect();
            names.sort();
            let mut wanted = group.clone();
            wanted.sort();
            assert_eq!(
                names, wanted,
                "case {case:?}: expected the records of {group:?} next, got {reported:?}"
            );
            remaining = tail;
        }

        // Chronological, NOT alphabetical: the rows name their actions against the order
        // the run orders put them in, so the reported sequence is neither sort of itself.
        let names: Vec<String> = reported.iter().map(|(name, _)| name.clone()).collect();
        let mut ascending = names.clone();
        ascending.sort();
        let descending: Vec<String> = ascending.iter().rev().cloned().collect();
        if names.len() > 1 && groups.len() > 1 {
            assert!(
                names != ascending && names != descending,
                "case {case:?}: the history is ordered chronologically, not by action name, \
                 got {names:?}"
            );
        }

        // And the run that was superseded recorded only what IT reached: its own source
        // action, never an approval of the gate it never entered.
        assert_eq!(
            status_of(&emulator, &pipeline, &creation).await,
            "Superseded",
            "case {case:?}: the superseded run keeps the status it reached"
        );
        let superseded = history(&emulator, &pipeline, &creation).await;
        assert!(
            superseded
                .iter()
                .all(|(name, _)| !declared.iter().any(|(action, _)| action == name)),
            "case {case:?}: the superseded run never entered the gate, so it records no \
             approval, got {superseded:?}"
        );
    }
}

/// Poll `ListPipelineExecutions` until the pipeline reports at least `expected` runs,
/// answering their ids newest first.
///
/// This is the only thing a client knows about the run the pipeline's creation started
/// before it drives the gate: that there is one beside the run it started itself. The wait
/// is for that CONDITION, with a generous deadline.
async fn wait_until_runs_are_listed(
    emulator: &Emulator,
    pipeline: &str,
    expected: usize,
    case: &str,
) -> Vec<String> {
    let deadline = Instant::now() + WAIT;
    loop {
        let listed = emulator
            .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
            .await;
        let ids: Vec<String> = listed["pipelineExecutionSummaries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|summary| summary["pipelineExecutionId"].as_str())
            .map(str::to_string)
            .collect();
        if ids.len() >= expected {
            return ids;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the pipeline never reported {expected} runs, got {listed}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: the run that is INSIDE the gate is the one that drives it, and a run started behind
/// it waits at that boundary — so a pipeline whose only run is the one its creation started
/// drives the gate with that run, while a gate held CLOSED collects both runs at its boundary
/// and the newest of them, the one the CALLER started, drives it once the hold is released,
/// the one it overtook being superseded where it stood. `ListActionExecutions` filtered by
/// the driving run's id then reports one record per action THAT run reached, the source
/// action and every approval, ordered by when each one started.
///
/// This is what a client does when it creates a pipeline and drives its gate: it reads the
/// gate through `GetPipelineState`, answers each token with `PutApprovalResult` and then
/// reads the driving run's own history. The rows span what the rule generalises over: how
/// many approvals the gate declares, how its run orders group them, and whether a second run
/// caught up at a gate held closed — which is what decides which run drives it.
#[tokio::test]
async fn the_run_inside_the_gate_is_the_one_that_runs_it() {
    // (case, the gate's declared approvals, whether the gate is held closed and a second run
    //  started behind the creation's)
    let rows: Vec<(&str, Vec<Declared>, bool)> = vec![
        (
            "two approvals, one per run order, the gate held and a second run behind it",
            vec![("ZebraApprove", 1), ("AlphaApprove", 2)],
            true,
        ),
        (
            "two approvals, one per run order, the creation's run alone at an open gate",
            vec![("ZebraApprove", 1), ("AlphaApprove", 2)],
            false,
        ),
        (
            "three approvals, one per run order, the gate held and a second run behind it",
            vec![("ZuluApprove", 1), ("MikeApprove", 2), ("AlphaApprove", 3)],
            true,
        ),
        (
            "one approval, the creation's run alone at an open gate",
            vec![("ZebraApprove", 1)],
            false,
        ),
    ];

    for (row, (case, declared, hold)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("gate-taken-{row}");
        // A row that holds the gate starts a second run behind the creation's, which is the
        // run that then overtakes it at that closed boundary; a row with an open gate leaves
        // the creation's run to drive the gate it enters on its own.
        let started = gated_pipeline(&emulator, &pipeline, declared, *hold, *hold).await;

        // Which run drives the gate follows from that: held closed, both runs catch up at the
        // boundary and the newest of them goes on once it is released — waited for HERE,
        // because the overtaking is a step the clock owes and releasing the hold before it is
        // observable would leave the turn to how fast the host runs.
        let (driver, overtaken) = match &started {
            Some(started) => {
                let creation = wait_until_the_creation_run_is_superseded(
                    &emulator, &pipeline, started, case,
                )
                .await;
                emulator
                    .ok(
                        "EnableStageTransition",
                        &json!({
                            "pipelineName": pipeline,
                            "stageName": GATE,
                            "transitionType": "Inbound",
                        }),
                    )
                    .await;
                (started.clone(), Some(creation))
            }
            None => {
                let listed = wait_until_runs_are_listed(&emulator, &pipeline, 1, case).await;
                let creation = listed
                    .first()
                    .unwrap_or_else(|| panic!("case {case:?}: the creation started a run"))
                    .clone();
                (creation, None)
            }
        };

        // Group by group, in run order: the tokens the gate publishes belong to the run
        // that is driving it, so answering them settles THAT run.
        let groups = run_order_groups(declared);
        for (_, group) in &groups {
            let tokens = wait_for_tokens(&emulator, &pipeline, group, case).await;
            for (name, token) in &tokens {
                approve(&emulator, &pipeline, name, token).await;
            }
        }

        let answer = wait_for_terminal(&emulator, &pipeline, &driver).await;
        assert_eq!(
            answer["pipelineExecution"]["status"].as_str(),
            Some("Succeeded"),
            "case {case:?}: the run that drove the gate ran it to its end, got {answer}"
        );

        // One record per action THAT run reached — the source action plus every approval —
        // reported by when each one started.
        let total = declared.len() + 1;
        let reported = wait_for_history(&emulator, &pipeline, &driver, total, case).await;
        assert_eq!(
            reported.len(),
            total,
            "case {case:?}: expected one record per reached action, got {reported:?}"
        );
        let starts: Vec<f64> = reported.iter().map(|(_, start)| *start).collect();
        assert!(
            starts.windows(2).all(|pair| pair[0] >= pair[1]),
            "case {case:?}: expected non-increasing startTimes, got {starts:?}"
        );

        // The run the newer one overtook at the held boundary is superseded where it stood,
        // with its own source stage behind it and no approval of the gate it never entered.
        if let Some(overtaken) = &overtaken {
            assert_eq!(
                status_of(&emulator, &pipeline, overtaken).await,
                "Superseded",
                "case {case:?}: the run overtaken at the held gate is superseded"
            );
            let outside = history(&emulator, &pipeline, overtaken).await;
            assert!(
                outside
                    .iter()
                    .all(|(name, _)| !declared.iter().any(|(action, _)| action == name)),
                "case {case:?}: the overtaken run never entered the gate, so it records no \
                 approval, got {outside:?}"
            );
        }
    }
}
