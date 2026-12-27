// SPDX-License-Identifier: CC0-1.0

//! What a REDIRECTION written on a COMPOUND command does, and the `read` that walks the input it
//! opened — driven end to end through `RegisterTaskDefinition`, `RunTask` and `DescribeTasks`.
//!
//! The rule under test, over the whole class rather than one program:
//!
//! > A redirection may be written on a compound command as well as on a simple one, and it then
//! > belongs to the whole of it: "the redirection shall apply to the whole compound command"
//! > (POSIX, *Redirection*), so the commands inside it read the input it opened — one stream
//! > between them — and write to the file it names. The utility that walks such a stream is
//! > `read`, which "shall read a single line from standard input", splits it into fields "as in
//! > the shell", assigns "the remaining fields, including the field separators … to the last
//! > variable", and answers a status "greater than zero … when end-of-file was detected", which
//! > is what ends the loop around it. `Container$exitCode` is "the exit code returned from the
//! > container" for such a program as for any other.
//!
//! Why it matters: `while read …; do …; done < file` is the documented way a shell program walks
//! a file, and a container whose program is written that way produces no status at all if the
//! form is not performed — so a client that launches a one-shot task and waits for a terminal
//! `lastStatus` waits for ever.
//!
//! The rows differ along what the rule generalises over: WHICH compound command carries the
//! redirection (a `while` loop, a brace group, an `if`, a `for`, a subshell), WHICH descriptor it
//! redirects (standard input, standard output, standard error), where the input comes from (a file
//! the program wrote, a file the kernel publishes, a here-document written inside the command),
//! what the program then computes from it, and which forms are NESTED inside the redirected
//! command (a pipeline, whose stages feed each other, and a command substitution, which takes its
//! own command's output).
//!
//! Nothing here reaches into a state struct: every value asserted is read back through
//! `DescribeTasks`, and every wait polls for its CONDITION until a generous deadline passes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, container_of, create_cluster, list, ok, poll_until, service,
    string,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "redirectedcompounds";

/// The image every container names.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The one container of every row.
const CONTAINER: &str = "probe";

/// One row: the program its container runs and the status that program must end with.
struct Row {
    case: &'static str,
    family: &'static str,
    program: String,
    exit_status: i64,
}

/// The rows, each its own task-definition family and its own standalone task.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a while loop reading a file the program itself wrote",
            family: "redirwhilefile",
            program: "printf 'a\\nb\\nc\\n' > /tmp/lines; n=0; \
                      while read -r line; do n=$((n+1)); done < /tmp/lines; exit $n"
                .to_string(),
            // Every line once: the stream is consumed by the reads that walk it.
            exit_status: 3,
        },
        Row {
            case: "a while loop reading the status file the kernel publishes, into two names",
            family: "redirwhileprocfs",
            // The last field goes to the last name, which is how the value of one procfs row is
            // read off it.
            program: "eff=; while read -r key val; do [ \"$key\" = CapEff: ] && eff=$val; \
                      done < /proc/self/status; [ -n \"$eff\" ] && exit 21; exit 22"
                .to_string(),
            exit_status: 21,
        },
        Row {
            case: "a while loop reading a here-document written inside the command",
            family: "redirwhilehere",
            program: "n=0; while read -r line; do n=$((n+1)); done <<DOC\nx\ny\nDOC\nexit $n"
                .to_string(),
            exit_status: 2,
        },
        Row {
            case: "a brace group whose output goes to the file it redirects to",
            family: "redirbracegroup",
            program: "{ echo one; echo two; } > /tmp/group; exit $(grep -c . /tmp/group)"
                .to_string(),
            exit_status: 2,
        },
        Row {
            case: "an if whose command reads the whole stream the redirection opened",
            family: "redirifstream",
            program: "printf '1\\n2\\n3\\n4\\n' > /tmp/four; \
                      exit $(if true; then grep -c .; fi < /tmp/four)"
                .to_string(),
            exit_status: 4,
        },
        Row {
            case: "a for loop whose output goes to the file it redirects to",
            family: "redirforloop",
            program: "for word in alpha beta gamma; do echo $word; done > /tmp/loop; \
                      exit $(grep -c . /tmp/loop)"
                .to_string(),
            exit_status: 3,
        },
        Row {
            case: "a subshell whose diagnostics go to the file it redirects them to",
            family: "redirsubshell",
            program: "( echo oops 1>&2 ) 2> /tmp/err; exit $(grep -c oops /tmp/err)".to_string(),
            exit_status: 1,
        },
        Row {
            // The forms NESTED inside a redirected compound command: each collects what IT is
            // waiting for, so a stage's output reaches the next stage rather than the file.
            case: "a pipeline inside a redirected brace group, whose stages feed each other",
            family: "redirpipeline",
            program: "{ printf 'a\\nb\\nc\\n' | grep -c .; } > /tmp/piped; \
                      exit $(cat /tmp/piped)"
                .to_string(),
            // The counting stage read the three lines the stage before it wrote — not nothing —
            // and the file holds that count alone.
            exit_status: 3,
        },
        Row {
            case: "a command substitution inside a redirected brace group",
            family: "redirsubstitution",
            program: "{ held=$(echo hi); echo \"$held\"; } > /tmp/held; \
                      [ \"$(cat /tmp/held)\" = hi ] && exit 7; exit 8"
                .to_string(),
            // The substitution's own output went to the substitution, so the variable holds it
            // and the file holds what the command after it wrote.
            exit_status: 7,
        },
        Row {
            case: "a read whose line is continued at the very end of its input",
            family: "redirreadcontinued",
            // "A <newline> preceded by a backslash shall be treated as a line continuation":
            // nothing follows this one, so the line ends where it does and the backslash is gone.
            program: "read x <<< 'a\\'; [ \"$x\" = a ] && exit 9; exit 10".to_string(),
            exit_status: 9,
        },
        Row {
            case: "a read at the end of its input, which is what ends the loop",
            family: "redirreadeof",
            // The file holds one line, so the second read answers end of input: the loop runs
            // once and the status after it says so.
            program: "printf 'only\\n' > /tmp/one; n=0; \
                      while read -r line; do n=$((n+1)); done < /tmp/one; \
                      read -r after < /dev/null; [ $? -ne 0 ] && exit $((n + 40)); exit 1"
                .to_string(),
            exit_status: 41,
        },
    ]
}

/// Register one row's Fargate revision and place one standalone task of it, answering its ARN.
async fn place(router: &MultiServiceRouter, row: &Row) -> String {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // The smallest documented Fargate task size.
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", row.program],
            }],
        }),
        row.case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": row.family,
            "count": 1,
            "launchType": "FARGATE",
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        row.case,
    )
    .await;
    let tasks = list(&placed, "tasks", row.case);
    assert_eq!(
        tasks.len(),
        1,
        "case {:?}: expected RunTask to place one task, got {placed}",
        row.case
    );
    string(&tasks[0], "taskArn", row.case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// RULE: a redirection written on a compound command applies to the whole of it, and `read`
/// walks the stream it opened one line at a time — so a program written that way runs to its own
/// end and the container reports the status it computed.
#[tokio::test]
async fn a_redirection_on_a_compound_command_feeds_the_commands_inside_it() {
    let router = service();
    create_cluster(&router, CLUSTER, "the cluster every row's task runs in").await;

    let rows = rows();
    // Every row's task is placed up front, so the runs happen beside one another.
    let mut placed: Vec<String> = Vec::new();
    for row in &rows {
        placed.push(place(&router, row).await);
    }

    for (row, task_arn) in rows.iter().zip(&placed) {
        let case = row.case;
        let task = poll_until(
            case,
            "the task to stop",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!("STOPPED"),
        )
        .await;
        let container = container_of(&task, CONTAINER, case);
        assert_eq!(
            container["exitCode"],
            json!(row.exit_status),
            "case {case:?}: expected the container to exit with {} for the program {:?}, got \
             {container}",
            row.exit_status,
            row.program
        );
    }
}
