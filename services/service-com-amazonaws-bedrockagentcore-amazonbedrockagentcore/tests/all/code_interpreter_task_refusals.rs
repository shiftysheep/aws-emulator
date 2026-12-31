// SPDX-License-Identifier: CC0-1.0

//! What the code interpreter's TASK tools answer when they cannot do what was asked, and
//! what `stopTask` answers when they can.
//!
//! THE RULES under test:
//!
//! * a tool-level failure rides on a 200 — `isError` true and a text block reading
//!   `Error executing tool <tool>: <reason>` — and the `<tool>` slot is the name the plane
//!   that serves the tool registers it under: for the asynchronous TASK tools that is their
//!   snake_case name (`stopTask` is `stop_task`, `getTask` is `get_task`), not the wire
//!   enum's camelCase spelling the workspace tools' refusals carry (the file tools' lead-in
//!   is asserted in `code_interpreter_tools.rs` / `code_interpreter_runtime.rs`);
//! * `stopTask` on a task that has reached a status nothing moves it out of reports the fixed
//!   reason `Task cannot be canceled (current status: TaskStatus.<STATUS>)`, with the status
//!   slot filled from the TASK's own state and spelled as the `TaskStatus` member — and no
//!   `taskId`, because the reason is about the task's status rather than about its identity;
//! * a task report carries the task's own state — its status, the two streams and the exit
//!   status once its command exited; the `taskId` is reported by the call that MINTED the
//!   task, so a call the caller addressed by that id does not echo it back;
//! * a task tool whose `taskId` was never issued reports the fixed reason
//!   `Task not found: <taskId>`, whose only variable part is the id the REQUEST carried;
//! * a `stopTask` that DID stop a task answers `isError` false with the fixed text
//!   `Successfully canceled a command execution task`, and the task then reports the status the
//!   lifecycle holds for work a caller ended — `canceled`, with both streams empty and with NO
//!   exit status at all, because the task was cancelled rather than ended by a run of its own;
//! * the same holds on the session's OWN clock: a task polled until the session reports it
//!   `working` and then stopped reads back as cancelled work — `canceled`, empty streams, no
//!   exit status, no error flag — rather than as a run that failed, so a client can tell a
//!   deliberate cancellation from a crashed task.
//!
//! `TaskStatus`'s values are `submitted | working | completed | canceled | failed` (source:
//! `smithy_query(query="shape", shape="TaskStatus")`), and the rows below span every status
//! nothing moves a task out of, plus an id no call ever issued.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so what is asserted is the wire behaviour a client sees.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::time::{Duration, Instant};

use super::code_interpreter_tools::{
    emulator, invoke, is_error, result_event, start_session, structured, text_of,
    SYSTEM_INTERPRETER,
};
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// Move a submitted task's due instant, so a case reaches the side of
/// `COMMAND_TASK_SPAN` it is about without waiting on the clock: `due` is when the task's
/// command falls due. This is the test reaching into the store the handlers share, not an
/// emulator behaviour.
fn set_task_due(
    engine: &engine::InMemoryEngine,
    session_id: &str,
    task_id: &str,
    due: ::std::time::SystemTime,
) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let task = store
        .code_interpreters
        .get_mut(SYSTEM_INTERPRETER)
        .and_then(|held| held.sessions.get_mut(session_id))
        .and_then(|session| session.tasks.get_mut(task_id))
        .expect("the task that was just submitted");
    task.due_at = due;
}

/// Hold a task's command well away from falling due, so a stop of it has something to
/// cancel whatever this host's speed.
fn hold_task(engine: &engine::InMemoryEngine, session_id: &str, task_id: &str) {
    let far = ::std::time::SystemTime::now() + Duration::from_secs(3_600);
    set_task_due(engine, session_id, task_id, far);
}

/// Make a task's command fall due, so the next call on the session performs it.
fn make_task_due(engine: &engine::InMemoryEngine, session_id: &str, task_id: &str) {
    let past = ::std::time::SystemTime::now() - Duration::from_secs(1);
    set_task_due(engine, session_id, task_id, past);
}

/// How long a case waits for a clock-owed transition before giving up. Generous: what is
/// asserted is that the transition HAPPENS, never how fast this host is.
const CONVERGENCE_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The `result` of one tool invocation on `session`.
async fn tool(
    router: &MultiServiceRouter,
    case: &str,
    session: &str,
    name: &str,
    arguments: Value,
) -> Value {
    let call = invoke(router, Some(session), name, arguments).await;
    result_event(case, &call)
}

/// The text of `member` in a result's `structuredContent`.
fn structured_text(result: &Value, member: &str) -> String {
    structured(result, member)
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Submit `command` as a task and answer the `taskId` the submission minted.
async fn submit(router: &MultiServiceRouter, case: &str, session: &str, command: &str) -> String {
    let submitted = tool(
        router,
        case,
        session,
        "startCommandExecution",
        json!({"command": command}),
    )
    .await;
    let task_id = structured_text(&submitted, "taskId");
    assert!(
        !task_id.is_empty(),
        "case {case:?}: a submission reports the task it minted, got {submitted}"
    );
    task_id
}

/// Poll `getTask` until the task reaches `wanted`, or the deadline passes.
async fn poll_until(
    router: &MultiServiceRouter,
    case: &str,
    session: &str,
    task_id: &str,
    wanted: &str,
) {
    let started = Instant::now();
    loop {
        let read = tool(router, case, session, "getTask", json!({"taskId": task_id})).await;
        let status = structured_text(&read, "taskStatus");
        if status == wanted {
            return;
        }
        assert!(
            started.elapsed() < CONVERGENCE_DEADLINE,
            "case {case:?}: the task stayed {status:?} rather than reaching {wanted:?}, got {read}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether this session has PERFORMED the task's command yet, read out of the store the
/// handlers share: the clock owes the performing, and a call of the session materialises it,
/// so this is how a case tells a task whose command is being waited out from one whose command
/// has not started. The test reaching into the store, not an emulator behaviour.
fn command_performed(engine: &engine::InMemoryEngine, session_id: &str, task_id: &str) -> bool {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store
        .code_interpreters
        .get(SYSTEM_INTERPRETER)
        .and_then(|held| held.sessions.get(session_id))
        .and_then(|session| session.tasks.get(task_id))
        .expect("the task that was just submitted")
        .outcome
        .is_some()
}

/// Poll the session until it has performed `task_id`'s command, or the deadline passes: each
/// round is a call of the session, which is what materialises the performing the clock owes.
async fn poll_until_performed(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
    session: &str,
    task_id: &str,
) {
    let started = Instant::now();
    loop {
        let read = tool(router, case, session, "getTask", json!({"taskId": task_id})).await;
        if command_performed(engine, session, task_id) {
            return;
        }
        assert!(
            started.elapsed() < CONVERGENCE_DEADLINE,
            "case {case:?}: the session never performed the task's command, got {read}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the table below: a task to stop, and whether the stop is to reach it while its
/// command is being waited out rather than before the command has started at all.
struct Stopped {
    case: &'static str,
    command: &'static str,
    /// `true` to let the session PERFORM the command — one whose own wait keeps it working —
    /// before the stop reaches it, `false` to stop it before its command falls due.
    running: bool,
}

/// RULE: a `stopTask` CANCELS the task rather than letting its command reach an end of its own,
/// so a task a stop ended settles in the status the lifecycle holds for cancelled work —
/// `canceled`, with nothing on either stream and no exit status at all, because the command
/// never reached its own end and nothing of it ever exited.
///
/// Rows span what the rule generalises over: WHERE in its lifecycle the stop reaches the task
/// (one whose command has not fallen due and one whose command is being waited out), the FORM
/// of the command (a chain, a script that writes before its wait, one whose own last word is a
/// non-zero status) and the status the command would have come to had nothing stopped it.
/// Every row is answered the same way, which is what the rule says.
#[tokio::test]
async fn a_stopped_task_reports_the_canceled_status() {
    let (router, engine) = emulator();
    let session = start_session(&router, json!({})).await;

    let rows = [
        Stopped {
            case: "a chain whose command has not fallen due",
            command: "sleep 300 && printf x > twin.txt",
            running: false,
        },
        Stopped {
            case: "a script whose wait keeps it working",
            command: "sh -c 'sleep 300; printf x > waited.txt'",
            running: true,
        },
        Stopped {
            case: "a script that writes before its wait",
            command: "sh -c 'echo early; sleep 300'",
            running: true,
        },
        Stopped {
            case: "a script whose own last word is a non-zero status",
            command: "sh -c 'sleep 300; exit 3'",
            running: false,
        },
    ];

    for Stopped {
        case,
        command,
        running,
    } in rows
    {
        let task_id = submit(&router, case, &session, command).await;
        if running {
            make_task_due(&engine, &session, &task_id);
            poll_until_performed(&router, &engine, case, &session, &task_id).await;
        } else {
            // Held well away from falling due, so the stop reaches a command that has not
            // started whatever this host's speed.
            hold_task(&engine, &session, &task_id);
        }

        let stopped = tool(
            &router,
            case,
            &session,
            "stopTask",
            json!({"taskId": task_id.clone()}),
        )
        .await;
        assert!(
            !is_error(&stopped),
            "case {case:?}: a stop that ended a task is not an error result, got {stopped}"
        );
        assert_eq!(
            text_of(&stopped),
            "Successfully canceled a command execution task",
            "case {case:?}: expected the fixed success sentence, got {:?}",
            text_of(&stopped)
        );

        // The stop and every later read of the task agree: one cancelled task, reported the
        // same way by the call that ended it and by the call that reads it back.
        let read_back = tool(
            &router,
            case,
            &session,
            "getTask",
            json!({"taskId": task_id.clone()}),
        )
        .await;
        for (reported_by, report) in [("the stop", &stopped), ("a later read", &read_back)] {
            assert_eq!(
                (
                    structured_text(report, "taskStatus"),
                    structured(report, "exitCode").clone(),
                    structured_text(report, "stdout"),
                    structured_text(report, "stderr"),
                    structured(report, "executionTime").clone(),
                ),
                (
                    "canceled".to_string(),
                    Value::Null,
                    String::new(),
                    String::new(),
                    Value::Null,
                ),
                "case {case:?}: {reported_by} must report the task as cancelled work, got \
                 {report}"
            );
            assert!(
                !is_error(report),
                "case {case:?}: {reported_by} reports a task nothing failed, got {report}"
            );
        }
    }

    // The chain the first row's stop reached before its command started wrote nothing: the
    // command never ran, so the file it would have written is not in the workspace.
    let marker = tool(
        &router,
        "the-held-chain's-file",
        &session,
        "executeCommand",
        json!({"command": "cat twin.txt"}),
    )
    .await;
    assert_ne!(
        structured(&marker, "exitCode").as_i64(),
        Some(0),
        "a command a stop reached before it started must never have run, got {marker}"
    );
}

/// RULE: the terminal state a caller's stop produces is CANCELLED work, never work a run
/// failed at — so a task that reached `working` on the session's OWN clock and was then
/// stopped reports `canceled` with both streams empty and no exit status, on a result that
/// is not flagged as an error, whatever end its command would have come to had nothing
/// stopped it.
///
/// This row set drives the whole sequence through the untouched clock — submit, poll until
/// the session reports the task as `working`, stop, read back — so nothing here moves a
/// task's due instant: what is asserted is what a client that cancels a long-running task
/// and reads it back sees. The rows differ along the end the cancel pre-empted (a command
/// that would have exited zero after its wait, one whose own last word is a non-zero status,
/// one that would have written a file after its wait) and along the FORM of the command line
/// (a sequence, a chain, a nested shell). Every row is answered the same way, which is the
/// rule.
#[tokio::test]
async fn a_stop_of_a_task_working_on_the_sessions_own_clock_reports_cancelled_work() {
    let (router, _engine) = emulator();
    let session = start_session(&router, json!({})).await;

    // (case, the command the task carries)
    let rows: [(&str, &str); 4] = [
        ("a sequence that would have printed after its wait", "sleep 120; echo late"),
        ("a chain that would have printed after its wait", "sleep 120 && echo late"),
        (
            "a nested shell whose own last word is a non-zero status",
            "sh -c 'sleep 120; exit 7'",
        ),
        (
            "a nested shell that would have written a file after its wait",
            "sh -c 'sleep 120; printf late > late.txt'",
        ),
    ];

    for (case, command) in rows {
        let task_id = submit(&router, case, &session, command).await;
        // The session's own pickup span, polled for rather than waited out: the stop reaches
        // a task the session itself reports as working.
        poll_until(&router, case, &session, &task_id, "working").await;

        let stopped = tool(
            &router,
            case,
            &session,
            "stopTask",
            json!({"taskId": task_id.clone()}),
        )
        .await;
        assert!(
            !is_error(&stopped),
            "case {case:?}: a stop that ended a working task is not an error result, got \
             {stopped}"
        );
        assert_eq!(
            text_of(&stopped),
            "Successfully canceled a command execution task",
            "case {case:?}: expected the fixed success sentence, got {:?}",
            text_of(&stopped)
        );

        let read_back = tool(
            &router,
            case,
            &session,
            "getTask",
            json!({"taskId": task_id.clone()}),
        )
        .await;
        assert!(
            !is_error(&read_back),
            "case {case:?}: a read of a cancelled task reports no failure, got {read_back}"
        );
        assert_eq!(
            (
                structured_text(&read_back, "taskStatus"),
                structured_text(&read_back, "stdout"),
                structured_text(&read_back, "stderr"),
                structured(&read_back, "exitCode").clone(),
                structured(&read_back, "executionTime").clone(),
            ),
            (
                "canceled".to_string(),
                String::new(),
                String::new(),
                Value::Null,
                Value::Null,
            ),
            "case {case:?}: a cancelled task is cancelled work — no output, no exit status \
             and no execution time — rather than a failed run, got {read_back}"
        );

        // The cancelled status is what gates the follow-up refusal, so it is observable
        // there too: a second stop names the status the first one left.
        let again = tool(
            &router,
            case,
            &session,
            "stopTask",
            json!({"taskId": task_id.clone()}),
        )
        .await;
        assert_eq!(
            text_of(&again),
            "Error executing tool stop_task: Task cannot be canceled (current status: \
             TaskStatus.CANCELED)",
            "case {case:?}: expected the fixed reason naming the cancelled status, got {:?}",
            text_of(&again)
        );
    }
}

/// RULE: a `stopTask` that stops a task answers the tool plane's fixed success sentence,
/// and the stopped task then reports the status cancelled work settles in — `canceled`, with no
/// exit status and no execution time, because its command never reached its own end.
#[tokio::test]
async fn a_stop_that_cancels_answers_the_fixed_success_sentence() {
    let (router, engine) = emulator();
    let session = start_session(&router, json!({})).await;
    let task_id = submit(
        &router,
        "submit-a-task-to-cancel",
        &session,
        "sh -c 'echo cancelled > marker.txt'",
    )
    .await;
    hold_task(&engine, &session, &task_id);

    let stopped = tool(
        &router,
        "stop-the-task",
        &session,
        "stopTask",
        json!({"taskId": task_id}),
    )
    .await;
    assert!(
        !is_error(&stopped),
        "a stop that stopped a task is not an error result, got {stopped}"
    );
    assert_eq!(
        text_of(&stopped),
        "Successfully canceled a command execution task",
        "expected the fixed success sentence, got {:?}",
        text_of(&stopped)
    );
    assert_eq!(
        structured_text(&stopped, "taskStatus"),
        "canceled",
        "expected the status cancelled work settles in, got {stopped}"
    );
    assert_eq!(
        (
            structured(&stopped, "exitCode").clone(),
            structured(&stopped, "executionTime").clone()
        ),
        (Value::Null, Value::Null),
        "a cancelled task exited with no status at all and spent no time a completed run would \
         be timed by, got {stopped}"
    );
    assert_eq!(
        (
            structured_text(&stopped, "stdout"),
            structured_text(&stopped, "stderr")
        ),
        (String::new(), String::new()),
        "a stopped task's command wrote to neither stream, got {stopped}"
    );
    assert_eq!(
        structured(&stopped, "taskId"),
        &Value::Null,
        "the id is reported by the call that minted the task, not echoed back to the call that \
         named it, got {stopped}"
    );

    // A later read of the same task agrees with the stop: the status and the two empty streams
    // are the task's own, not the stop call's wording — and the read reads as the task's own
    // run does, which for a cancelled task is no error, because nothing of it exited at all.
    let read_back = tool(
        &router,
        "read-the-stopped-task",
        &session,
        "getTask",
        json!({"taskId": task_id.clone()}),
    )
    .await;
    assert!(
        !is_error(&read_back),
        "a read of a cancelled task is no error result, got {read_back}"
    );
    assert_eq!(
        (
            structured_text(&read_back, "taskStatus"),
            structured_text(&read_back, "stdout"),
            structured_text(&read_back, "stderr"),
            structured(&read_back, "exitCode").clone(),
            structured(&read_back, "executionTime").clone(),
            structured(&read_back, "taskId").clone(),
        ),
        (
            "canceled".to_string(),
            String::new(),
            String::new(),
            Value::Null,
            Value::Null,
            Value::Null
        ),
        "expected the cancelled task's own report, got {read_back}"
    );
}

/// RULE: `stopTask` on a task in a status nothing moves it out of reports the fixed
/// cannot-be-canceled reason with that status in it, under the `stop_task` lead-in.
///
/// The table's rows are the two statuses a command's own run settles in — one that ran to
/// success and one that ended non-zero — and the status a stop of its own arrives at, a task
/// an earlier stop already killed, follows the table, because reaching it takes a stop.
#[tokio::test]
async fn a_stop_of_a_settled_task_names_the_status_it_is_in() {
    let (router, engine) = emulator();
    let session = start_session(&router, json!({})).await;

    // (case, the command the task carries, the status it settles in)
    let rows: [(&str, &str, &str); 2] = [
        ("a command that succeeded", "echo done", "completed"),
        ("a command that failed", "sh -c 'exit 3'", "failed"),
    ];
    for (case, command, settled) in rows {
        let task_id = submit(&router, case, &session, command).await;
        make_task_due(&engine, &session, &task_id);
        poll_until(&router, case, &session, &task_id, settled).await;
        let refused = tool(
            &router,
            case,
            &session,
            "stopTask",
            json!({"taskId": task_id.clone()}),
        )
        .await;
        assert!(
            is_error(&refused),
            "case {case:?}: a settled task cannot be stopped, got {refused}"
        );
        assert_eq!(
            text_of(&refused),
            format!(
                "Error executing tool stop_task: Task cannot be canceled (current status: \
                 TaskStatus.{})",
                settled.to_uppercase()
            ),
            "case {case:?}: expected the fixed reason with the task's own status, got {:?}",
            text_of(&refused)
        );
        assert!(
            !text_of(&refused).contains(&task_id),
            "case {case:?}: the cannot-be-canceled reason carries no task id, got {:?}",
            text_of(&refused)
        );
    }

    // A task an earlier stop ENDED is in the same position: the second stop has nothing
    // left to stop, and the status it names is the one the first stop left the task in.
    let case = "a task an earlier stop ended";
    let task_id = submit(&router, case, &session, "echo twice").await;
    hold_task(&engine, &session, &task_id);
    let first = tool(
        &router,
        case,
        &session,
        "stopTask",
        json!({"taskId": task_id.clone()}),
    )
    .await;
    assert!(
        !is_error(&first),
        "case {case:?}: the first stop ends the task, got {first}"
    );
    let second = tool(
        &router,
        case,
        &session,
        "stopTask",
        json!({"taskId": task_id}),
    )
    .await;
    assert_eq!(
        text_of(&second),
        "Error executing tool stop_task: Task cannot be canceled (current status: \
         TaskStatus.CANCELED)",
        "case {case:?}: expected the fixed reason naming the status the stop left, got {:?}",
        text_of(&second)
    );
    assert!(
        is_error(&second),
        "case {case:?}: a second stop is an error result, got {second}"
    );
}

/// RULE: a task tool whose `taskId` names no task of this session reports the fixed
/// not-found reason, with the id the request carried as its only variable part — under each
/// task tool's own lead-in.
///
/// Rows differ along which task tool was invoked and along the id's form, which the model
/// leaves free (`ToolArguments$taskId` targets a plain `String`, source:
/// `smithy_query(query="shape", shape="ToolArguments")`).
#[tokio::test]
async fn an_id_no_call_issued_is_reported_as_not_found() {
    let (router, _engine) = emulator();
    let session = start_session(&router, json!({})).await;
    // One real task, so the session holds tasks and the miss is about the ID alone.
    let held = submit(&router, "a-held-task", &session, "echo held").await;

    // (case, the tool invoked, the tool plane's name for it)
    let tools: [(&str, &str, &str); 2] = [
        ("stop", "stopTask", "stop_task"),
        ("get", "getTask", "get_task"),
    ];
    // The ids no call ever issued: a well-formed UUID, a short label and one with the shape
    // of a task id of another session.
    let ids = [
        "00000000-0000-4000-8000-000000000099",
        "no-such-task",
        "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
    ];
    for (case, wire_name, plane_name) in tools {
        for id in ids {
            let case = format!("{case}-{id}");
            assert_ne!(id, held, "case {case:?}: the fixture id must be unheld");
            let refused = tool(
                &router,
                &case,
                &session,
                wire_name,
                json!({"taskId": id}),
            )
            .await;
            assert!(
                is_error(&refused),
                "case {case:?}: an id no call issued is an error result, got {refused}"
            );
            assert_eq!(
                text_of(&refused),
                format!("Error executing tool {plane_name}: Task not found: {id}"),
                "case {case:?}: expected the fixed not-found reason, got {:?}",
                text_of(&refused)
            );
        }
    }
}
