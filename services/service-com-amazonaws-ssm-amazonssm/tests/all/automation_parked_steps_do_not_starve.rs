// SPDX-License-Identifier: CC0-1.0

//! What ONE execution's parked step does to the OTHER executions in flight beside it.
//!
//! RULE under test: **a step the walk has parked at that cannot be decided yet — an
//! `aws:waitForAwsResourceProperty` whose property is not at a desired value — is owed another
//! read, and being owed one does not take the service's attention away from any OTHER
//! execution's owed run: every execution parked for a run is carried on, so a wait whose
//! property is ALREADY at a desired value is decided by the read it makes, inside the window
//! its own `timeoutSeconds` gave it, however many undecided waits sit beside it.**
//!
//! Why it matters: a client starts the same gating runbook for several resources at once, or
//! leaves one long wait running while it starts other work. If an undecided wait stops the
//! service performing the runs it owes the rest, every other execution stands still until that
//! wait is decided — a step whose condition already holds is never read at all and ends
//! `TimedOut` when its own window closes, which is a status for a verification nothing
//! performed.
//!
//! The rows differ along what the rule generalises over: how many undecided waits are in
//! flight beside the execution whose work is due — including more of them than one pass of the
//! service's clock performs runs for — and whether they were taken up before or after it (the
//! executions of a Region are held in order of their ids, and a start names its own id through
//! its `ClientToken`, so each row fixes that order rather than leaving it to whichever id was
//! minted).
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — and reads the executions
//! back through `GetAutomationExecution`. Nothing here touches the service's state: the pickup
//! each start is owed and every step the walk parks at are the service's own to perform, and
//! the loops below wait for the STATUS rather than for a span.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{read, runbook, started, step, text, TERMINAL_STATUSES};
use crate::parameter_store::{call, router};

/// The parameter a satisfied wait reads, and the value that satisfies it.
const SATISFIED_PARAMETER: &str = "/starve/ready";

/// The parameter an undecided wait reads, and the value that leaves it undecided.
const UNDECIDED_PARAMETER: &str = "/starve/pending";

/// The value every wait below accepts.
const DESIRED: &str = "ready";

/// The value that is not it.
const WITHHELD: &str = "pending";

/// How long a case looks for a terminal status before failing.
///
/// Generous on purpose: the loop waits for the STATUS, looked for again until it is terminal,
/// and nothing a case asserts rests on how fast the host runs — this deadline only bounds an
/// execution that is never carried on at all.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look of that loop waits before looking again, so it costs nothing while the
/// service gets on with the work.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// Store `value` in `name`, asserting the write succeeded.
async fn put(router: &MultiServiceRouter, name: &str, value: &str) {
    let (status, stored) = call(
        router,
        "PutParameter",
        &json!({"Name": name, "Value": value, "Type": "String", "Overwrite": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the parameter {name} must be stored first, got {status} with {stored:?}"
    );
}

/// A runbook whose single critical step waits for the parameter its `Watched` parameter names
/// to read [`DESIRED`], inside the window `window` gives it.
fn gate_runbook(window: i64) -> Value {
    json!({
        "schemaVersion": "0.3",
        "parameters": {"Watched": {"type": "String"}},
        "mainSteps": [{
            "name": "awaitReady",
            "action": "aws:waitForAwsResourceProperty",
            "timeoutSeconds": window,
            "inputs": {
                "Service": "ssm",
                "Api": "GetParameter",
                "Name": "{{ Watched }}",
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": [DESIRED],
            },
        }],
    })
}

/// Start the gating runbook for `watched`, under the id `token` names.
///
/// "The token must be unique, is case insensitive, enforces the UUID format"
/// (`StartAutomationExecution$ClientToken`): the token is the started execution's own id, which
/// is what lets a case fix the order the Region holds its executions in.
async fn start_gate(
    router: &MultiServiceRouter,
    case: &str,
    document: &str,
    watched: &str,
    token: &str,
) -> String {
    let id = started(
        router,
        case,
        &json!({
            "DocumentName": document,
            "Parameters": {"Watched": [watched]},
            "ClientToken": token,
        }),
    )
    .await;
    assert_eq!(
        id, token,
        "case {case:?}: expected the start to be identified by the token it carried"
    );
    id
}

/// Read `execution_id` until it has come to rest, and answer what it came to rest as.
async fn at_rest(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let execution = read(router, case, execution_id).await;
        let status = text(&execution, "AutomationExecutionStatus");
        if TERMINAL_STATUSES.contains(&status.as_str()) {
            return execution;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service to carry this execution to a terminal status \
             within {SETTLE_DEADLINE:?}, and it is still {status:?}: {execution}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// An id of the shape `ClientToken` takes (exactly 36 characters, hyphenated), ordered by
/// `rank`: the executions of a Region are held in order of their ids, so a lower rank is taken
/// up before a higher one.
fn ranked_id(rank: u8) -> String {
    format!("{rank:08}-0000-4000-8000-000000000000")
}

/// RULE: an undecided wait beside an execution does not keep that execution's own owed read
/// from being performed, so a wait whose property already reads a desired value ends `Success`
/// inside its own window.
#[tokio::test]
async fn an_undecided_wait_does_not_starve_another_executions_owed_read() {
    // (case, how many undecided waits are in flight, the rank of the satisfied execution among
    // them)
    let rows: Vec<(&str, u8, u8)> = vec![
        ("one undecided wait taken up before it", 1, 99),
        ("three undecided waits taken up before it", 3, 99),
        // More undecided waits than one pass of the clock performs runs for
        // (`automation::actions::MAX_ACTIONS_PER_CALL`), so the runs have to come round to this
        // execution rather than being spent on the same waits every pass.
        ("more undecided waits than one pass runs", 10, 99),
        ("one undecided wait taken up after it", 1, 0),
    ];

    for (case, undecided, satisfied_rank) in rows {
        let router = router();
        put(&router, SATISFIED_PARAMETER, DESIRED).await;
        put(&router, UNDECIDED_PARAMETER, WITHHELD).await;
        // A window far wider than the read it has to make, so what the case asserts is that
        // the read HAPPENS rather than how fast this host is.
        let document = "Starve-Gate";
        runbook(&router, document, &gate_runbook(600)).await;

        for rank in 1..=undecided {
            start_gate(
                &router,
                case,
                document,
                UNDECIDED_PARAMETER,
                &ranked_id(rank),
            )
            .await;
        }
        let satisfied = start_gate(
            &router,
            case,
            document,
            SATISFIED_PARAMETER,
            &ranked_id(satisfied_rank),
        )
        .await;

        let execution = at_rest(&router, case, &satisfied).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the satisfied wait to be decided by its own read, got \
             {execution}"
        );
        assert_eq!(
            text(&step(&execution, "awaitReady"), "StepStatus"),
            "Success",
            "case {case:?}: expected the satisfied wait step itself to succeed, got {execution}"
        );
    }
}

/// RULE, the other half: two runs of ONE gating runbook diverge purely on the value the
/// parameter each of them watches holds — the satisfied one ends `Success` and the undecided
/// one ends `TimedOut` when the window its own `timeoutSeconds` gave it closes, with its single
/// critical step reporting `TimedOut` too.
#[tokio::test]
async fn two_runs_of_one_gating_runbook_diverge_on_the_value_each_watches() {
    let case = "one runbook watching two parameters";
    let router = router();
    put(&router, SATISFIED_PARAMETER, DESIRED).await;
    put(&router, UNDECIDED_PARAMETER, WITHHELD).await;
    // The window is what the undecided run is held to, so it is the one span this case states;
    // it is also far wider than the one read the satisfied run has to make.
    let document = "Starve-Window";
    runbook(&router, document, &gate_runbook(10)).await;

    let undecided = start_gate(
        &router,
        case,
        document,
        UNDECIDED_PARAMETER,
        &ranked_id(1),
    )
    .await;
    let satisfied = start_gate(&router, case, document, SATISFIED_PARAMETER, &ranked_id(9)).await;

    let decided = at_rest(&router, case, &satisfied).await;
    assert_eq!(
        text(&decided, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected the run whose parameter already reads the desired value to \
         succeed, got {decided}"
    );

    let outlasted = at_rest(&router, case, &undecided).await;
    assert_eq!(
        (
            text(&outlasted, "AutomationExecutionStatus"),
            text(&step(&outlasted, "awaitReady"), "StepStatus"),
        ),
        ("TimedOut".to_string(), "TimedOut".to_string()),
        "case {case:?}: expected the run whose parameter never reads the desired value to end \
         TimedOut with its step, got {outlasted}"
    );
}
