// SPDX-License-Identifier: CC0-1.0

//! The FRAMING of the events a build delivers into its log stream, read back through
//! CloudWatch Logs.
//!
//! RULE under test: a build's log carries two kinds of event, and a client tells them apart by
//! the framing rather than by their wording. Every line the build's own RUNNER wrote — the
//! phase it is in, the phase it entered, the command it is about to run, the state a phase
//! ended in and the context that phase ended with — is delivered as
//! `[Container] YYYY/MM/DD HH:MM:SS.ffffff <text>`, whose instant is the build's own clock;
//! what a COMMAND of the build wrote is delivered exactly as the command wrote it, with no
//! such framing. Either way the event is a LINE: it ends with the newline that terminates it,
//! so a client that reassembles the log out of the event messages reads it back as the build
//! wrote it.
//!
//! The runner's lines are the account of the run in the order it happened: the phase that
//! prepares the build from its source, then each of the four phases whose commands a build
//! runs, each opened by the line naming it and closed by the state it ended in and the context
//! it ended with — empty for a phase that reported nothing, and the failed command's own for a
//! phase a command failed.
//!
//! Three services have to agree for that to hold — CloudWatch Logs holds the events, IAM holds
//! the role whose grants let the build deliver them — so this suite drives the harness
//! `build_log_delivery.rs` already mounts them beside CodeBuild with.
//!
//! The rows differ along what the rule generalises over: which phases of the buildspec declare
//! commands, how many each declares, whether a command writes anything, and whether the phase
//! those commands ran in succeeded or was failed by one of them.

use serde_json::json;

use super::build_log_delivery::{
    codebuild, delivered_messages, emulator, project_body, role_stating, settled_build, LOG_ACTIONS,
};

/// What every line the build's own runner wrote begins with, before the instant it wrote the
/// line at.
const RUNNER_MARKER: &str = "[Container] ";

/// How that instant is written: the calendar date and the time of day to the microsecond.
const RUNNER_INSTANT: &str = "%Y/%m/%d %H:%M:%S%.f";

/// How wide the time of day on a runner line is — `HH:MM:SS.ffffff`, the microsecond field
/// six digits wide.
const RUNNER_TIME_WIDTH: usize = "HH:MM:SS.ffffff".len();

/// How wide the calendar date on a runner line is — `YYYY/MM/DD`.
const RUNNER_DATE_WIDTH: usize = "YYYY/MM/DD".len();

/// The phase a build is in while it is prepared from its source and its specification, which
/// is where its runner's account of the build begins.
const DOWNLOAD_SOURCE: &str = "DOWNLOAD_SOURCE";

/// One event of a build's log, as a client reads it.
#[derive(Debug, Clone)]
enum Logged {
    /// A line the build's own RUNNER wrote, with the instant it carries in epoch milliseconds
    /// and the text that follows the framing.
    Runner { at_millis: i64, text: String },
    /// A line one of the build's COMMANDS wrote, exactly as the command wrote it.
    Output(String),
}

/// Read one delivered event: which of the two kinds of line it is, and what it says.
///
/// Every event is a line of its own, so one that does not end with a newline fails the case
/// here; a line that carries the runner's marker has to carry the runner's instant too.
fn read_event(case: &str, message: &str) -> Logged {
    let line = message.strip_suffix('\n').unwrap_or_else(|| {
        panic!(
            "case {case:?}: every event is a line of its own, so it ends with a newline, \
             got {message:?}"
        )
    });
    let Some(framed) = line.strip_prefix(RUNNER_MARKER) else {
        return Logged::Output(line.to_string());
    };
    let (date, rest) = framed.split_once(' ').unwrap_or_else(|| {
        panic!("case {case:?}: expected the runner's instant after its marker, got {line:?}")
    });
    let (time, text) = rest.split_once(' ').unwrap_or_else(|| {
        panic!("case {case:?}: expected the runner's text after its instant, got {line:?}")
    });
    assert_eq!(
        date.len(),
        RUNNER_DATE_WIDTH,
        "case {case:?}: expected the date written `YYYY/MM/DD`, got {date:?} in {line:?}"
    );
    assert_eq!(
        time.len(),
        RUNNER_TIME_WIDTH,
        "case {case:?}: expected the time written `HH:MM:SS.ffffff`, got {time:?} in {line:?}"
    );
    let at = ::chrono::NaiveDateTime::parse_from_str(&format!("{date} {time}"), RUNNER_INSTANT)
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected a calendar instant on the runner's line, \
                 got {date:?} {time:?} ({error})"
            )
        });
    Logged::Runner {
        at_millis: at.and_utc().timestamp_millis(),
        text: text.to_string(),
    }
}

/// The runner's lines for the phase the build is prepared in, which it STATES rather than
/// enters: that phase is where the runner starts, so there is no phase of its own before it.
fn download_source_lines() -> Vec<String> {
    vec![
        format!("Phase is {DOWNLOAD_SOURCE}"),
        format!("Phase complete: {DOWNLOAD_SOURCE} State: SUCCEEDED"),
        "Phase context status code:  Message: ".to_string(),
    ]
}

/// The runner's lines for one phase whose commands are `commands`: the line naming the phase
/// it entered, the line naming each command it ran there, the state the phase ended in and the
/// context it ended with (`code` and `message`, both empty for a phase that reported nothing).
///
/// A command of `commands` written as `(command, Some(status))` is one that did NOT exit
/// successfully, which the runner writes its own line about where that command answered.
fn phase_lines(
    name: &str,
    commands: &[(&str, Option<i32>)],
    state: &str,
    code: &str,
    message: &str,
) -> Vec<String> {
    let mut lines = vec![format!("Entering phase {name}")];
    for (command, failed) in commands {
        lines.push(format!("Running command {command}"));
        if let Some(status) = failed {
            lines.push(format!(
                "Command did not exit successfully {command} exit status {status}"
            ));
        }
    }
    lines.push(format!("Phase complete: {name} State: {state}"));
    lines.push(format!("Phase context status code: {code} Message: {message}"));
    lines
}

/// The runner's lines for a phase that ran `commands` and succeeded.
fn ran(name: &str, commands: &[&str]) -> Vec<String> {
    let commands: Vec<(&str, Option<i32>)> = commands
        .iter()
        .map(|command| (*command, None))
        .collect();
    phase_lines(name, &commands, "SUCCEEDED", "", "")
}

/// A buildspec declaring `commands` under each phase key it names.
fn buildspec_of(phases: &[(&str, &[&str])]) -> String {
    let mut spec = String::from("version: 0.2\nphases:\n");
    for (key, commands) in phases {
        spec.push_str(&format!("  {key}:\n    commands:\n"));
        for command in *commands {
            spec.push_str(&format!("      - '{command}'\n"));
        }
    }
    spec
}

/// One row: the case, the phases its buildspec declares, the status the build settles at, the
/// runner's lines in the order they must appear, and the lines its commands wrote.
struct Row {
    case: &'static str,
    phases: Vec<(&'static str, &'static [&'static str])>,
    status: &'static str,
    runner: Vec<String>,
    output: Vec<String>,
}

fn rows() -> Vec<Row> {
    let mut rows = Vec::new();

    // One command in the build phase: the phases that declare nothing still open and close.
    let mut runner = download_source_lines();
    runner.extend(ran("INSTALL", &[]));
    runner.extend(ran("PRE_BUILD", &[]));
    runner.extend(ran("BUILD", &["echo one-marker"]));
    runner.extend(ran("POST_BUILD", &[]));
    rows.push(Row {
        case: "one command, in the build phase",
        phases: vec![("build", &["echo one-marker"])],
        status: "SUCCEEDED",
        runner,
        output: vec!["one-marker".to_string()],
    });

    // Commands in three phases, one of them writing nothing at all: every phase is framed the
    // same way, whichever phase it is and whatever its commands wrote.
    let mut runner = download_source_lines();
    runner.extend(ran("INSTALL", &["echo installing"]));
    runner.extend(ran("PRE_BUILD", &["true", "echo preparing"]));
    runner.extend(ran("BUILD", &[]));
    runner.extend(ran("POST_BUILD", &["echo after"]));
    rows.push(Row {
        case: "commands in three phases, one of them writing nothing",
        phases: vec![
            ("install", &["echo installing"]),
            ("pre_build", &["true", "echo preparing"]),
            ("post_build", &["echo after"]),
        ],
        status: "SUCCEEDED",
        runner,
        output: vec![
            "installing".to_string(),
            "preparing".to_string(),
            "after".to_string(),
        ],
    });

    // A command of the build phase that FAILED: that phase ends on the state it failed in and
    // on the context the failing command carries, and the phase after it still runs.
    let mut runner = download_source_lines();
    runner.extend(ran("INSTALL", &[]));
    runner.extend(ran("PRE_BUILD", &[]));
    runner.extend(phase_lines(
        "BUILD",
        &[("exit 3", Some(3))],
        "FAILED",
        "COMMAND_EXECUTION_ERROR",
        "Error while executing command: exit 3. Reason: exit status 3",
    ));
    runner.extend(ran("POST_BUILD", &["echo post-marker"]));
    rows.push(Row {
        case: "a build command that failed, with a phase after it that still ran",
        phases: vec![("build", &["exit 3"]), ("post_build", &["echo post-marker"])],
        status: "FAILED",
        runner,
        output: vec!["post-marker".to_string()],
    });

    // A command of a phase that only PREPARES the build: its failure ends the build there, so
    // the runner's account stops at that phase — and the status it reports is the one that
    // command answered.
    let mut runner = download_source_lines();
    runner.extend(phase_lines(
        "INSTALL",
        &[("exit 7", Some(7))],
        "FAILED",
        "COMMAND_EXECUTION_ERROR",
        "Error while executing command: exit 7. Reason: exit status 7",
    ));
    rows.push(Row {
        case: "an install command that failed, which ended the build there",
        phases: vec![("install", &["exit 7"]), ("build", &["echo never"])],
        status: "FAILED",
        runner,
        output: Vec::new(),
    });

    rows
}

/// RULE: see the module header.
#[tokio::test]
async fn a_builds_log_frames_the_runners_lines_and_leaves_its_commands_output_bare() {
    let router = emulator();
    let role = role_stating(
        &router,
        "codebuild-log-framing-role",
        json!([{"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"}]),
    )
    .await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let project = format!("log-framing-proj-{index}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec_of(&row.phases),
                json!({}),
            ),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        assert_eq!(
            build["buildStatus"],
            json!(row.status),
            "case {case:?}: expected the build to settle {}, got {build}",
            row.status
        );
        let group = build["logs"]["groupName"].as_str().unwrap_or_default();
        let stream = build["logs"]["streamName"].as_str().unwrap_or_default();
        let messages = delivered_messages(&router, group, stream)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: CloudWatch Logs must hold {group}/{stream}, got {build}")
            });
        let events: Vec<Logged> = messages
            .iter()
            .map(|message| read_event(case, message))
            .collect();

        // The runner's own account of the build, in the order it wrote it.
        let runner: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                Logged::Runner { text, .. } => Some(text.clone()),
                Logged::Output(_) => None,
            })
            .collect();
        assert_eq!(
            runner, row.runner,
            "case {case:?}: expected the runner's lines {:?}, got {runner:?} out of {messages:?}",
            row.runner
        );

        // And what the commands wrote, each a line of its own and none of it framed.
        let output: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                Logged::Output(text) => Some(text.clone()),
                Logged::Runner { .. } => None,
            })
            .collect();
        assert_eq!(
            output, row.output,
            "case {case:?}: expected the commands' own lines {:?}, got {output:?} out of \
             {messages:?}",
            row.output
        );

        // Every instant the runner wrote is the BUILD's own clock: inside the window the build
        // reports for itself, and never going backwards along the log.
        let started = build["startTime"].as_f64().unwrap_or_default();
        let ended = build["endTime"].as_f64().unwrap_or_default();
        let mut reached = i64::MIN;
        for event in &events {
            let Logged::Runner { at_millis, text } = event else {
                continue;
            };
            let at_seconds = *at_millis as f64 / 1_000.0;
            assert!(
                at_seconds >= started - 0.001 && at_seconds <= ended + 0.001,
                "case {case:?}: expected {text:?} to be stamped inside the build's own window \
                 {started}..={ended}, got {at_seconds}"
            );
            assert!(
                *at_millis >= reached,
                "case {case:?}: expected the log's instants in order, but {text:?} is stamped \
                 {at_millis} after {reached}"
            );
            reached = *at_millis;
        }
    }
}
