// SPDX-License-Identifier: CC0-1.0

//! The TASK SCALE-IN PROTECTION ENDPOINT read and written from inside the task, driven end to
//! end over an execute-command session's own data channel.
//!
//! # The rule under test
//!
//! > `UpdateTaskProtection` is how a client protects a task from a scale-in event, and its own
//! > doc names where a program inside the task does the same: "If you prefer to set task
//! > protection from within the container, we recommend using the Task scale-in protection
//! > endpoint." That endpoint is reached under the address every container's environment
//! > carries in `ECS_AGENT_URI`: a `PUT` of `/task-protection/v1/state` under it SETS the
//! > protection the request states and a `GET` of it REPORTS the protection the task holds, and
//! > both are the ONE protection the API reads and writes — so a period a program sets inside
//! > the task is what `GetTaskProtection` answers for that task, and a period outside the range
//! > `expiresInMinutes` publishes ("You can specify a value from 1 minute to up to 2,880
//! > minutes (48 hours)") is refused by the endpoint in the sentence the API refuses it in,
//! > leaving the protection the task already held exactly where it was.
//!
//! # What the rows span
//!
//! The PERIOD the request names, across the published range: each of its two bounds, the value
//! one past the top of it, the value one short of its bottom, and a request that names no
//! period at all (which takes the documented default of 120 minutes). Beside them the two
//! values of the flag — protection turned on, and protection cleared — and a `GET` after each
//! write, which has to report what the write left.
//!
//! Nothing is asserted off a state struct: the cluster, the revision and the service are
//! created through the ECS front door, every byte of the endpoint's answers is read off a real
//! connection to the session's announced data channel, and every protection asserted is also
//! read back through Amazon ECS's own `GetTaskProtection`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, string, ACCOUNT,
};
use crate::exec_session_data_channel::{agent_status, dial, long_running_container, session_of, Channel};
use crate::task_metadata_readings::{document, line_after, RUNNING};

/// The cluster this suite's service runs in.
const CLUSTER: &str = "taskprotectionagent";

/// The task-definition family it runs, and the one container that family declares.
const FAMILY: &str = "taskprotectionagentfamily";
const CONTAINER: &str = "app";

/// The service that keeps one task of it running: a task-protection call is "only supported for
/// tasks belonging to an Amazon ECS service".
const SERVICE: &str = "taskprotectionagentservice";

/// The status a connected execute-command agent reports, which a session is opened on.
const AGENT_RUNNING: &str = "RUNNING";

/// The shell `ExecuteCommand` is asked for.
const SHELL: &str = "/bin/sh";

/// The variable Amazon ECS injects the address of the agent's own API into, and the path that
/// API answers task protection at. Written here rather than imported from the service, so a
/// wrong address or path in the implementation cannot make a case pass.
const AGENT_URI_VARIABLE: &str = "ECS_AGENT_URI";
const PROTECTION_PATH: &str = "/task-protection/v1/state";

/// The members of the documents the endpoint answers.
const PROTECTION_MEMBER: &str = "protection";
const PROTECTION_ENABLED_MEMBER: &str = "ProtectionEnabled";
const EXPIRATION_DATE_MEMBER: &str = "ExpirationDate";
const ERROR_MEMBER: &str = "Error";
const ERROR_CODE_MEMBER: &str = "Code";
const ERROR_MESSAGE_MEMBER: &str = "Message";

/// The bounds `UpdateTaskProtection$expiresInMinutes` publishes: "You can specify a value from
/// 1 minute to up to 2,880 minutes (48 hours)."
const SHORTEST_PERIOD: i64 = 1;
const LONGEST_PERIOD: i64 = 2_880;

/// The error a period outside that range is refused with, as the API models and words it:
/// `InvalidParameterException`, naming the member and the one bound the value crossed.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The sentence a period past the top of the range is refused with.
fn above_the_range() -> String {
    format!("expiresInMinutes must be at most {LONGEST_PERIOD}")
}

/// The sentence a period short of its bottom is refused with.
fn below_the_range() -> String {
    format!("expiresInMinutes must be at least {SHORTEST_PERIOD}")
}

/// A router holding one cluster, one Fargate revision of [`FAMILY`] declaring a task role — an
/// exec-enabled launch needs one — and the service that keeps one task of it running.
async fn fixture(case: &str) -> MultiServiceRouter {
    let router = crate::ecs_wire::service();
    create_cluster(&router, CLUSTER, case).await;
    let mut container = long_running_container(CONTAINER);
    container["essential"] = json!(true);
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "taskRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/taskProtectionAgentRole"),
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "enableExecuteCommand": true,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    router
}

/// The ARN of the service's one task, once it is `RUNNING` with its execute-command agent
/// connected — the condition a session is opened on, waited for rather than slept through.
async fn running_task(router: &MultiServiceRouter, case: &str) -> String {
    let listed = poll_until(
        case,
        "the service to place one task",
        || {
            ok(
                router,
                "ListTasks",
                json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
                case,
            )
        },
        |body| list(body, "taskArns", case).len() == 1,
    )
    .await;
    let task_arn = listed["taskArns"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task's ARN, got {listed}"))
        .to_string();
    poll_until(
        case,
        "the task to report RUNNING with a connected execute-command agent",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn.as_str()] }),
                case,
            )
        },
        |body| {
            let task = &body["tasks"][0];
            task["lastStatus"].as_str() == Some(RUNNING)
                && agent_status(task, CONTAINER, case).as_deref() == Some(AGENT_RUNNING)
        },
    )
    .await;
    task_arn
}

/// A session on the task's one container, opened through `ExecuteCommand`'s own wire call and
/// dialled on the data channel it announced.
async fn session(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Channel {
    let answer = ok(
        router,
        "ExecuteCommand",
        json!({
            "cluster": CLUSTER,
            "task": task_arn,
            "container": CONTAINER,
            "command": SHELL,
            "interactive": true,
        }),
        case,
    )
    .await;
    let (_, stream_url, token) = session_of(&answer, case);
    dial(case, &stream_url, &token)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the session's channel must carry it"))
}

/// Type ONE request to the endpoint into the session and answer the document it was answered
/// with.
///
/// The document is written under `prefix` and the client's own exit status after it, as the
/// value of a variable the program expands — so the line a terminal echoes back for the command
/// can never be read as the command's own output, and the case waits for the STATUS line rather
/// than for a span.
async fn asked(channel: &mut Channel, case: &str, prefix: &str, request: &str) -> Value {
    let uri = format!("\"${AGENT_URI_VARIABLE}{PROTECTION_PATH}\"");
    channel
        .type_line(
            case,
            &format!("printf '{prefix}='; curl -s {request} {uri}; S=$?; echo; echo {prefix}-status=$S"),
        )
        .await;
    let read = channel.read_until(case, &format!("{prefix}-status=0")).await;
    let lines: Vec<String> = read
        .lines()
        .map(|line| line.trim_end_matches('\r').to_string())
        .collect();
    document(&line_after(&lines, &format!("{prefix}="), case), case)
}

/// A `PUT` of the protection state, as the endpoint's own request body states it.
fn put(body: &str) -> String {
    format!("-X PUT -d '{body}'")
}

/// The `protectedTasks` entry `GetTaskProtection` answers for the task — what a CLIENT reads of
/// the protection a program inside the task set.
async fn reported(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "GetTaskProtection",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected no failure for a service task, got {body}"
    );
    list(&body, "protectedTasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task's protection, got {body}"))
}

/// The protection a document reports: whether it is on, and the expiry text where it carries
/// one.
fn stated(answered: &Value) -> (Option<bool>, Option<String>) {
    let protection = &answered[PROTECTION_MEMBER];
    (
        protection[PROTECTION_ENABLED_MEMBER].as_bool(),
        protection[EXPIRATION_DATE_MEMBER]
            .as_str()
            .map(ToString::to_string),
    )
}

/// The code and the sentence a document refuses a request with.
fn refused(answered: &Value, case: &str) -> (String, String) {
    let error = &answered[ERROR_MEMBER];
    (
        string(error, ERROR_CODE_MEMBER, case),
        string(error, ERROR_MESSAGE_MEMBER, case),
    )
}

#[tokio::test]
async fn a_program_inside_the_task_reads_and_sets_its_own_tasks_protection() {
    let case = "the task of an exec-enabled service, protected from inside it";
    let router = fixture(case).await;
    let task_arn = running_task(&router, case).await;
    let mut channel = session(&router, &task_arn, case).await;

    // A task nobody has protected reads unprotected, with no expiry at all.
    let unprotected = asked(&mut channel, case, "unprotected", "").await;
    assert_eq!(
        stated(&unprotected),
        (Some(false), None),
        "case {case:?}: expected a never-protected task to read unprotected, got {unprotected}"
    );

    // The TOP of the published range is accepted, and what the program set is what a client
    // reads back through the API.
    let longest = asked(
        &mut channel,
        case,
        "longest",
        &put(&format!(
            r#"{{"ProtectionEnabled":true,"ExpiresInMinutes":{LONGEST_PERIOD}}}"#
        )),
    )
    .await;
    let (enabled, expiry) = stated(&longest);
    assert_eq!(
        enabled,
        Some(true),
        "case {case:?}: expected the task to read protected, got {longest}"
    );
    let expiry = expiry.unwrap_or_else(|| {
        panic!("case {case:?}: expected an expiry on a protected task, got {longest}")
    });
    let client_reads = reported(&router, &task_arn, case).await;
    assert_eq!(
        client_reads["protectionEnabled"].as_bool(),
        Some(true),
        "case {case:?}: expected the API to report the protection the program set, got \
         {client_reads}"
    );
    let stamped = client_reads["expirationDate"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an expirationDate on a protected task, got {client_reads}")
    });

    // A GET reports what the PUT left, and reports it unchanged however often it is asked.
    for read in 0..2 {
        let held = asked(&mut channel, case, &format!("held{read}"), "").await;
        assert_eq!(
            stated(&held),
            (Some(true), Some(expiry.clone())),
            "case {case:?}: expected read {read} to report the stored window {expiry:?}, got \
             {held}"
        );
    }

    // ONE PAST the top of the range is refused in the API's own sentence, and the refused
    // request leaves the protection the task already held exactly where it was.
    let past_the_top = asked(
        &mut channel,
        case,
        "pastthetop",
        &put(&format!(
            r#"{{"ProtectionEnabled":true,"ExpiresInMinutes":{}}}"#,
            LONGEST_PERIOD + 1
        )),
    )
    .await;
    assert_eq!(
        refused(&past_the_top, case),
        (INVALID_PARAMETER.to_string(), above_the_range()),
        "case {case:?}: expected the period past the range refused as the API refuses it, got \
         {past_the_top}"
    );
    let after_refusal = asked(&mut channel, case, "afterrefusal", "").await;
    assert_eq!(
        stated(&after_refusal),
        (Some(true), Some(expiry.clone())),
        "case {case:?}: expected the refused request to leave the window {expiry:?}, got \
         {after_refusal}"
    );
    let still_reads = reported(&router, &task_arn, case).await;
    assert_eq!(
        (
            still_reads["protectionEnabled"].as_bool(),
            still_reads["expirationDate"].as_f64()
        ),
        (Some(true), Some(stamped)),
        "case {case:?}: expected the API to report the untouched window, got {still_reads}"
    );

    // ONE SHORT of the bottom of the range is refused in the same shape, naming the bound it
    // crossed.
    let below_the_bottom = asked(
        &mut channel,
        case,
        "belowthebottom",
        &put(&format!(
            r#"{{"ProtectionEnabled":true,"ExpiresInMinutes":{}}}"#,
            SHORTEST_PERIOD - 1
        )),
    )
    .await;
    assert_eq!(
        refused(&below_the_bottom, case),
        (INVALID_PARAMETER.to_string(), below_the_range()),
        "case {case:?}: expected the period below the range refused naming that bound, got \
         {below_the_bottom}"
    );

    // The BOTTOM of the range is accepted, and it RESETS the window the task was holding: "The
    // expiresInMinutes property is always reset when you invoke this operation for a task that
    // already has protectionEnabled set to true."
    let shortest = asked(
        &mut channel,
        case,
        "shortest",
        &put(&format!(
            r#"{{"ProtectionEnabled":true,"ExpiresInMinutes":{SHORTEST_PERIOD}}}"#
        )),
    )
    .await;
    let (enabled, reset) = stated(&shortest);
    assert_eq!(
        enabled,
        Some(true),
        "case {case:?}: expected the shortest window accepted, got {shortest}"
    );
    assert_ne!(
        reset,
        Some(expiry.clone()),
        "case {case:?}: expected the shortest window to reset the longest one, got {shortest}"
    );

    // A request naming NO period at all protects the task for the period the member documents
    // ("If you don't specify the time, then the task is automatically protected for 120
    // minutes"), which is inside the range and so is never refused.
    let defaulted = asked(
        &mut channel,
        case,
        "defaulted",
        &put(r#"{"ProtectionEnabled":true}"#),
    )
    .await;
    let (enabled, defaulted_expiry) = stated(&defaulted);
    assert_eq!(
        enabled,
        Some(true),
        "case {case:?}: expected a request naming no period to protect the task, got {defaulted}"
    );
    assert!(
        defaulted_expiry.is_some(),
        "case {case:?}: expected the documented default window, got {defaulted}"
    );

    // And protection CLEARED leaves no expiry at all, as the API reports the same clearing.
    let cleared = asked(
        &mut channel,
        case,
        "cleared",
        &put(r#"{"ProtectionEnabled":false}"#),
    )
    .await;
    assert_eq!(
        stated(&cleared),
        (Some(false), None),
        "case {case:?}: expected the cleared protection to report no expiry, got {cleared}"
    );
    let client_reads = reported(&router, &task_arn, case).await;
    assert_eq!(
        client_reads["protectionEnabled"].as_bool(),
        Some(false),
        "case {case:?}: expected the API to report the protection cleared, got {client_reads}"
    );
    assert!(
        client_reads
            .get("expirationDate")
            .is_none_or(Value::is_null),
        "case {case:?}: expected no expirationDate once protection is cleared, got \
         {client_reads}"
    );
}
