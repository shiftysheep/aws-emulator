// SPDX-License-Identifier: CC0-1.0

//! The FRAMING of a build's log: which of its lines the build's own RUNNER wrote, and how one
//! line of it is delivered as a log event.
//!
//! # The rule this module implements
//!
//! A build's log carries two kinds of line, and a client tells them apart by the framing
//! rather than by their wording. Every line the runner that performs the build writes itself
//! — the phase it is in, the phase it entered, the command it is about to run, the status a
//! command that failed answered and the state and context a phase ended with — is written as
//! `[Container] YYYY/MM/DD HH:MM:SS.ffffff <text>`, so the marker and the instant are the
//! fixed parts and the date and time come from the build's own clock
//! (`super::buildspec`'s `BuildClock`). What a COMMAND of the build wrote is the command's
//! own output and carries no such framing: it is delivered exactly as the command wrote it,
//! which is what lets a consumer split the runner's account of the build from the output of
//! the programs it ran.
//!
//! Each line is one log event, and a log event is a LINE: it is delivered terminated by the
//! newline that ends it ([`delivered_events`]), so a consumer that reassembles the build's log
//! by joining the event messages gets the log back rather than every line run together.
//!
//! # What writes them
//!
//! The runner's phase lines are written by the run itself (`super::buildspec`'s
//! `run_commands`), in the order the build reaches the phases, and the line naming each
//! command is written by the session that runs it (`super::build_shell`) in front of what that
//! command wrote. Both go through this module, so the two cannot be framed differently.

use crate::ops::types::PhaseContext;

/// What every line the build's RUNNER wrote itself begins with, before the instant it wrote
/// it at: the marker a client splits the runner's own account of the build from the output of
/// the commands it ran by (recorded behaviour; the build-phase view AWS documents reads it).
const RUNNER_MARKER: &str = "[Container] ";

/// How the instant on a runner line is written: the calendar date and the time of day to the
/// microsecond, as the runner writes them.
const RUNNER_INSTANT: &str = "%Y/%m/%d %H:%M:%S%.6f";

/// One line of a build's log that the RUNNER wrote, at the instant `at_millis` on the build's
/// own clock (epoch milliseconds).
///
/// An instant outside the civil calendar is not reachable from a build's clock, which is
/// derived from the store's own; such a line carries no instant rather than being dropped,
/// since the text of the line is still the account of the build.
pub(super) fn runner_line(at_millis: i64, text: &str) -> String {
    let instant = ::chrono::DateTime::from_timestamp_millis(at_millis)
        .map(|at| at.format(RUNNER_INSTANT).to_string())
        .unwrap_or_default();
    format!("{RUNNER_MARKER}{instant} {text}")
}

/// The runner's line for the phase it STARTS in: it states the phase it is IN rather than one
/// it entered, because that phase is where the runner starts — the phases before it happen
/// before the build environment exists.
pub(super) fn phase_is(at_millis: i64, phase_type: &str) -> String {
    runner_line(at_millis, &format!("Phase is {phase_type}"))
}

/// The runner's line for a phase it ENTERED, written before that phase's first command.
pub(super) fn entering_phase(at_millis: i64, phase_type: &str) -> String {
    runner_line(at_millis, &format!("Entering phase {phase_type}"))
}

/// The runner's line for a phase that ENDED, naming the state it ended in.
pub(super) fn phase_complete(at_millis: i64, phase_type: &str, state: &str) -> String {
    runner_line(
        at_millis,
        &format!("Phase complete: {phase_type} State: {state}"),
    )
}

/// The TEXT of the runner's line about a command that did NOT exit successfully: the command
/// as the buildspec wrote it, and the status the shell answered for it.
///
/// The runner writes it where the command answered, between what that command wrote and the
/// end of the phase it ran in, which is what says WHICH command of the phase failed and what
/// it answered — the phase's own context then states what the phase came to. The session that
/// runs the command is what keeps it there (`super::build_shell::BuildShell::keep_runner`),
/// framed as every other runner line is ([`runner_line`]).
pub(super) fn command_failed_text(command: &str, status: i32) -> String {
    format!("Command did not exit successfully {command} exit status {status}")
}

/// The runner's line for the CONTEXT a phase ended with: the status code and the message that
/// context states, both empty for a phase that ended with nothing to report.
///
/// Written for every phase, whatever it came to: the line is the runner's account of what the
/// phase ended with, and "nothing" is an account of it.
pub(super) fn phase_context(at_millis: i64, context: Option<&PhaseContext>) -> String {
    let status_code = context
        .and_then(|context| context.status_code.as_deref())
        .unwrap_or_default();
    let message = context
        .and_then(|context| context.message.as_deref())
        .unwrap_or_default();
    runner_line(
        at_millis,
        &format!("Phase context status code: {status_code} Message: {message}"),
    )
}

/// `records` as the log EVENTS they are delivered as: one event per line, terminated by the
/// newline that ends it.
pub(super) fn delivered_events(records: &[String]) -> Vec<String> {
    records
        .iter()
        .map(|record| format!("{record}\n"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant every row below is written at: 2026-12-30T01:29:49.123Z on the civil
    /// calendar, in epoch milliseconds.
    const AT_MILLIS: i64 = 1_798_594_189_123;

    /// How that instant is written on a runner line.
    const AT_WRITTEN: &str = "2026/12/30 01:29:49.123000";

    /// RULE: every line the runner wrote carries the marker and the instant it wrote it at,
    /// and the text of the line follows them.
    ///
    /// The rows differ along what the rule generalises over: which line of the runner's
    /// account it is, which phase it is about, the state a phase ended in, and whether the
    /// context that phase carries states anything.
    #[test]
    fn a_runner_line_carries_the_marker_and_the_instant() {
        let failed = PhaseContext {
            status_code: Some("COMMAND_EXECUTION_ERROR".to_string()),
            message: Some("Error while executing command: exit 3. Reason: exit status 3".to_string()),
        };
        // (case, the line, the text it must carry after the framing)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "the phase the runner starts in",
                phase_is(AT_MILLIS, "DOWNLOAD_SOURCE"),
                "Phase is DOWNLOAD_SOURCE".to_string(),
            ),
            (
                "a phase the runner entered",
                entering_phase(AT_MILLIS, "INSTALL"),
                "Entering phase INSTALL".to_string(),
            ),
            (
                "a phase that ended in success",
                phase_complete(AT_MILLIS, "POST_BUILD", "SUCCEEDED"),
                "Phase complete: POST_BUILD State: SUCCEEDED".to_string(),
            ),
            (
                "a phase that ended in failure",
                phase_complete(AT_MILLIS, "BUILD", "FAILED"),
                "Phase complete: BUILD State: FAILED".to_string(),
            ),
            (
                "the command that did not exit successfully",
                runner_line(AT_MILLIS, &command_failed_text("exit 3", 3)),
                "Command did not exit successfully exit 3 exit status 3".to_string(),
            ),
            (
                "the context of a phase that reported nothing",
                phase_context(AT_MILLIS, None),
                "Phase context status code:  Message: ".to_string(),
            ),
            (
                "the context of a phase whose command failed",
                phase_context(AT_MILLIS, Some(&failed)),
                "Phase context status code: COMMAND_EXECUTION_ERROR Message: Error while \
                 executing command: exit 3. Reason: exit status 3"
                    .to_string(),
            ),
        ];

        for (case, line, text) in rows {
            assert_eq!(
                line,
                format!("[Container] {AT_WRITTEN} {text}"),
                "case {case:?}: expected the marker, the instant and {text:?}, got {line:?}"
            );
        }
    }

    /// RULE: a log event is a LINE — the record terminated by the newline that ends it —
    /// whether the runner wrote it or a command of the build did.
    #[test]
    fn every_delivered_event_is_a_line_of_its_own() {
        // (case, the records delivered)
        let rows: Vec<(&str, Vec<String>)> = vec![
            ("nothing to deliver", Vec::new()),
            (
                "a command's own output",
                vec!["the marker line".to_string(), String::new()],
            ),
            (
                "the runner's own lines",
                vec![
                    phase_is(AT_MILLIS, "DOWNLOAD_SOURCE"),
                    phase_context(AT_MILLIS, None),
                ],
            ),
        ];

        for (case, records) in rows {
            let events = delivered_events(&records);
            assert_eq!(
                events.len(),
                records.len(),
                "case {case:?}: expected one event per record, got {events:?}"
            );
            for (record, event) in records.iter().zip(&events) {
                assert_eq!(
                    event,
                    &format!("{record}\n"),
                    "case {case:?}: expected {record:?} terminated by a newline, got {event:?}"
                );
            }
        }
    }
}
