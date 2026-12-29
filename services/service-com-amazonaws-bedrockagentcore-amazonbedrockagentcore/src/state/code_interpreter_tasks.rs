// SPDX-License-Identifier: CC0-1.0

//! The ASYNCHRONOUS half of a code interpreter session's command plane: the tasks
//! `startCommandExecution` submits, `getTask` reports and `stopTask` ends.
//!
//! `startCommandExecution` answers at once with a task id and a non-terminal status, so the
//! command it names is work the session OWES rather than work it has already done. That is
//! what this module holds: one record per submitted task, carrying the command line, the
//! instant its run falls due, and — once it has been performed — the two streams and the
//! status it ended with.
//!
//! The command is performed when it falls DUE, by the next call this session serves
//! ([`CommandTaskRecord::due_at`]): there is nothing else in this emulator to run it, so a
//! task converges the way every other clock-owed transition here does, materialised by the
//! first caller to look after the instant it was owed. Its effect on the workspace lands with
//! it, so a file the task's command wrote is one the session's file tools read from that
//! instant on. A `stopTask` CANCELS the task ([`CommandTaskRecord::stop`]): the command never
//! reaches its own end, so the task settles in the status the lifecycle holds for work a caller
//! ended — `canceled` ([`TASK_STATUS_CANCELED`]) — reporting nothing on either stream, because
//! the output of a command cut short never arrived, and no exit status at all, because no
//! command of it ever exited.
//!
//! `TaskStatus`'s values are the whole lifecycle (source: smithy_query query="shape"
//! shape="TaskStatus", values submitted | working | completed | canceled | failed) and
//! [`CommandTaskRecord::status_as_of`] is the one place a task's own state and the clock are
//! read into one of them.

use std::time::{Duration, SystemTime};

/// `TaskStatus` for a task whose command has not been started yet.
pub const TASK_STATUS_SUBMITTED: &str = "submitted";
/// `TaskStatus` for a task whose command is being performed.
pub const TASK_STATUS_WORKING: &str = "working";
/// `TaskStatus` for a task whose command ran to success.
pub const TASK_STATUS_COMPLETED: &str = "completed";
/// `TaskStatus` for a task whose command ran and ended with a non-zero status.
pub const TASK_STATUS_FAILED: &str = "failed";

/// `TaskStatus` for a task a `stopTask` ENDED: the value the lifecycle holds for work that was
/// cancelled rather than for work that ran to an end of its own (source: smithy_query
/// query="shape" shape="TaskStatus", values submitted | working | completed | canceled |
/// failed).
///
/// A task reaches it only through a caller's stop: nothing the clock does to a task of its own
/// cancels it, and a command that reached its own end reports the status that run came to
/// instead ([`TASK_STATUS_COMPLETED`], [`TASK_STATUS_FAILED`]).
pub const TASK_STATUS_CANCELED: &str = "canceled";

/// How long after it is submitted a task's command falls due.
///
/// An EMULATOR span, not a documented AWS duration: AWS starts the command on a worker of
/// its own and the time it takes is the command's. What this span states is that a submitted
/// task is NOT already finished — a caller that polls straight after submitting one sees the
/// non-terminal status AWS answers with, and a `stopTask` sent then has something to cancel
/// — while still converging inside one interaction.
pub const COMMAND_TASK_SPAN: Duration = Duration::from_secs(3);

/// How long after it is submitted a task is reported as `working` rather than `submitted`:
/// the first half of [`COMMAND_TASK_SPAN`], so both non-terminal statuses of the lifecycle
/// are observable.
const COMMAND_TASK_PICKUP: Duration = Duration::from_secs(1);

/// The most tasks one session's record keeps. An EMULATOR ceiling: a caller chooses how many
/// tasks it submits and how long each command line is, so a submission past it is refused
/// once the tasks that have reached a terminal status have been pruned
/// (`CodeInterpreterSessionRecord::room_for_a_task`), and the oldest task gives way if a
/// record ever passes it anyway.
pub const MAX_SESSION_TASKS: usize = 64;

/// The most bytes of command line one task or one synchronous command carries.
///
/// An EMULATOR ceiling, not a modelled one: `ToolArguments$command` targets `MaxLenString`,
/// which admits 100 MB (source: smithy_query query="shape" shape="ToolArguments"), and a
/// submitted task HOLDS its command until it is performed — so this is what keeps what one
/// session stores proportional to the calls it served rather than to a caller-chosen size.
pub const MAX_COMMAND_BYTES: usize = 64 * 1024;

/// The most tasks ONE call performs when it finds several of them due.
///
/// An EMULATOR ceiling, for the same reason: how many tasks are due at one instant follows
/// from how many an earlier caller submitted, and the work of one tool call stays
/// proportional to that call — the tasks past it are performed by the calls after it, which
/// is what their own due instants already allow for.
pub const MAX_DUE_TASKS_PER_CALL: usize = 4;

/// What performing one task's command came to.
#[derive(Debug, Clone)]
pub struct CommandTaskOutcome {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
    /// How long the shell spent on the command, reported as the result's `executionTime`.
    pub elapsed: Duration,
    /// When the command was performed.
    pub performed_at: SystemTime,
    /// When this task's work is over: [`Self::performed_at`] plus the time the command
    /// itself stated it took (`CommandRun::slept`). A task whose command waits is `working`
    /// until then, which is what makes it take the time its own program asked for.
    pub finishes_at: SystemTime,
}

/// One task of a code interpreter session: the command it was submitted with and everything
/// a later `getTask` reports about it.
#[derive(Debug, Clone)]
pub struct CommandTaskRecord {
    /// Minted by [`mint_command_task_id`]; never client-supplied.
    pub task_id: String,
    /// The command line this task performs, as the submitting call named it.
    pub command: String,
    pub submitted_at: SystemTime,
    /// When this task's command falls due, which is [`COMMAND_TASK_SPAN`] after it was
    /// submitted.
    pub due_at: SystemTime,
    /// When a `stopTask` call stopped this task, or `None` while none has. A task this is set
    /// on was CANCELLED: its status is read off the stop rather than off any run of its own
    /// ([`Self::stop`]).
    pub stopped_at: Option<SystemTime>,
    /// What performing the command came to, or `None` while it has not been performed.
    pub outcome: Option<CommandTaskOutcome>,
    /// Set while a call is performing this task's command, so two calls that look at the
    /// same due task do not both run it.
    pub performing: bool,
    /// The value [`super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::next_seq`]
    /// handed this task: its eviction order inside the session.
    pub seq: u64,
}

impl CommandTaskRecord {
    /// A task as the `startCommandExecution` call that submits it leaves it: nothing
    /// performed, and its command due [`COMMAND_TASK_SPAN`] from `now`.
    #[must_use]
    pub fn submitted(seq: u64, command: String, now: SystemTime) -> Self {
        Self {
            task_id: mint_command_task_id(seq),
            command,
            submitted_at: now,
            due_at: now.checked_add(COMMAND_TASK_SPAN).unwrap_or(now),
            stopped_at: None,
            outcome: None,
            performing: false,
            seq,
        }
    }

    /// This task's `TaskStatus` at `now`, read off its own state and the clock.
    #[must_use]
    pub fn status_as_of(&self, now: SystemTime) -> &'static str {
        // A task a stop ENDED was cancelled, whatever the clock would otherwise have made of
        // it: its command never reached an end of its own, so the task settles in the status
        // the lifecycle holds for work a caller ended rather than in one a run came to.
        if self.stopped_at.is_some() {
            return TASK_STATUS_CANCELED;
        }
        match &self.outcome {
            // A command that has been performed but whose own program asked to take longer
            // is still working: what it waited for has not passed yet.
            Some(outcome) if now < outcome.finishes_at => TASK_STATUS_WORKING,
            Some(outcome) if outcome.exit_code == 0 => TASK_STATUS_COMPLETED,
            Some(_) => TASK_STATUS_FAILED,
            None => {
                let picked_up = self
                    .submitted_at
                    .checked_add(COMMAND_TASK_PICKUP)
                    .unwrap_or(self.submitted_at);
                if self.performing || now >= picked_up {
                    TASK_STATUS_WORKING
                } else {
                    TASK_STATUS_SUBMITTED
                }
            }
        }
    }

    /// Whether this task's command falls due at `now` and nothing is performing it yet:
    /// what the call that materialises it looks for.
    #[must_use]
    pub fn due_at_instant(&self, now: SystemTime) -> bool {
        self.stopped_at.is_none()
            && self.outcome.is_none()
            && !self.performing
            && now >= self.due_at
    }

    /// Whether this task has reached a status nothing moves it out of.
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        self.stopped_at.is_some() || self.outcome.is_some()
    }

    /// What this task reports as the time its command took: the shell's own time on it and
    /// the time the command stated it waited, which is the span a caller observed.
    #[must_use]
    pub fn reported_duration(&self) -> Option<Duration> {
        let outcome = self.outcome.as_ref()?;
        let waited = outcome
            .finishes_at
            .duration_since(outcome.performed_at)
            .unwrap_or(Duration::ZERO);
        Some(outcome.elapsed.saturating_add(waited))
    }

    /// STOP this task at `now`, as `stopTask` does, answering whether there was anything to
    /// stop: a task that has reached a status nothing moves it out of — one whose command has
    /// already run, or one an earlier stop already ended — has not.
    ///
    /// The stop CANCELS the task, so it settles in [`TASK_STATUS_CANCELED`]: the command never
    /// reaches its own end, so it wrote nothing on either stream, exited with no status at all
    /// and spent no time a completed run would be timed by, and every later read of the task
    /// reports it that way.
    pub fn stop(&mut self, now: SystemTime) -> bool {
        if matches!(
            self.status_as_of(now),
            TASK_STATUS_COMPLETED | TASK_STATUS_FAILED | TASK_STATUS_CANCELED
        ) {
            return false;
        }
        self.stopped_at = Some(now);
        true
    }
}

/// Mint a task id.
///
/// `ToolResultStructuredContent$taskId` targets a plain `String` with no pattern (source:
/// smithy_query query="shape" shape="ToolResultStructuredContent"); RECORDED, AWS answers a
/// `startCommandExecution` with a lowercase UUID and no prefix, which is what this mints —
/// in this tree's one rendering of sixteen bytes in that form
/// ([`::service_common::uuid_from_random_bytes`]).
///
/// The sixteen bytes are the engine-wide sequence this call was handed, so two tasks
/// submitted in one millisecond are still two ids and none repeats.
#[must_use]
pub fn mint_command_task_id(seq: u64) -> String {
    let mut bytes = [0u8; 16];
    bytes[8..].copy_from_slice(&seq.to_be_bytes());
    ::service_common::uuid_from_random_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::{
        CommandTaskOutcome, CommandTaskRecord, COMMAND_TASK_PICKUP, COMMAND_TASK_SPAN,
        TASK_STATUS_CANCELED, TASK_STATUS_COMPLETED, TASK_STATUS_FAILED, TASK_STATUS_SUBMITTED,
        TASK_STATUS_WORKING,
    };
    use std::time::{Duration, SystemTime};

    /// A fixed instant every row of these tables is measured from, so no row depends on how
    /// fast the host runs.
    fn submitted_at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// A task whose command has been performed and ended with `exit_code`, with no wait of its
    /// own left.
    fn performed(exit_code: i32, at: SystemTime) -> CommandTaskOutcome {
        CommandTaskOutcome {
            stdout: "out".to_string(),
            stderr: String::new(),
            exit_code,
            elapsed: Duration::from_millis(5),
            performed_at: at,
            finishes_at: at,
        }
    }

    /// RULE: a task a `stopTask` ENDED reports the status the lifecycle holds for cancelled
    /// work, wherever in its lifecycle the stop reached it.
    ///
    /// The rows differ along WHERE the stop lands: before the command falls due, while the
    /// task is being picked up, while a performed command's own wait keeps it working, and
    /// past the span the command was due in — every one of them is a task nothing has run to
    /// an end of its own, so each is cancelled rather than left in a status a run came to.
    #[test]
    fn a_stop_cancels_a_task_wherever_it_reaches_it() {
        let start = submitted_at();
        let rows: Vec<(&str, CommandTaskRecord, SystemTime)> = vec![
            (
                "before its command falls due",
                CommandTaskRecord::submitted(1, "echo one".to_string(), start),
                start,
            ),
            (
                "once it has been picked up",
                CommandTaskRecord::submitted(2, "echo two".to_string(), start),
                start + COMMAND_TASK_PICKUP,
            ),
            (
                "past the span its command was due in",
                CommandTaskRecord::submitted(3, "echo three".to_string(), start),
                start + COMMAND_TASK_SPAN + Duration::from_secs(600),
            ),
            (
                "while a performed command's own wait keeps it working",
                CommandTaskRecord {
                    outcome: Some(CommandTaskOutcome {
                        finishes_at: start + Duration::from_secs(300),
                        ..performed(0, start)
                    }),
                    ..CommandTaskRecord::submitted(4, "sleep 300".to_string(), start)
                },
                start + Duration::from_secs(1),
            ),
        ];
        for (case, mut task, stopped_at) in rows {
            assert!(
                task.stop(stopped_at),
                "case {case:?}: a task nothing ran to an end of its own has something to stop, \
                 got status {:?}",
                task.status_as_of(stopped_at)
            );
            // The status holds from the stop on: reading it later never moves it anywhere else.
            for (when, now) in [
                ("at the stop", stopped_at),
                ("an hour later", stopped_at + Duration::from_secs(3_600)),
            ] {
                assert_eq!(
                    task.status_as_of(now),
                    TASK_STATUS_CANCELED,
                    "case {case:?} read {when}: expected the cancelled status, got {:?}",
                    task.status_as_of(now)
                );
            }
            // A second stop has nothing left to stop, so it answers that nothing was stopped
            // and leaves the status the first one left.
            assert!(
                !task.stop(stopped_at + Duration::from_secs(1)),
                "case {case:?}: a cancelled task cannot be cancelled again"
            );
            assert_eq!(
                task.status_as_of(stopped_at + Duration::from_secs(1)),
                TASK_STATUS_CANCELED,
                "case {case:?}: a refused second stop leaves the status the first one left"
            );
        }
    }

    /// RULE: every other status is read off the task's own run and the clock — so a task that
    /// reached an end of its own is never reported as cancelled, and cannot be stopped.
    #[test]
    fn a_task_that_reached_its_own_end_keeps_the_status_that_run_came_to() {
        let start = submitted_at();
        let due = start + COMMAND_TASK_SPAN;
        // (case, the task, when it is read, the status it reports, whether a stop finds
        // anything to stop)
        let rows: Vec<(&str, CommandTaskRecord, SystemTime, &str, bool)> = vec![
            (
                "submitted and not picked up",
                CommandTaskRecord::submitted(5, "echo five".to_string(), start),
                start,
                TASK_STATUS_SUBMITTED,
                true,
            ),
            (
                "picked up and not performed",
                CommandTaskRecord::submitted(6, "echo six".to_string(), start),
                start + COMMAND_TASK_PICKUP,
                TASK_STATUS_WORKING,
                true,
            ),
            (
                "a command that exited zero",
                CommandTaskRecord {
                    outcome: Some(performed(0, due)),
                    ..CommandTaskRecord::submitted(7, "echo seven".to_string(), start)
                },
                due,
                TASK_STATUS_COMPLETED,
                false,
            ),
            (
                "a command that exited non-zero",
                CommandTaskRecord {
                    outcome: Some(performed(3, due)),
                    ..CommandTaskRecord::submitted(8, "exit 3".to_string(), start)
                },
                due,
                TASK_STATUS_FAILED,
                false,
            ),
        ];
        for (case, mut task, now, expected, stoppable) in rows {
            assert_eq!(
                task.status_as_of(now),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                task.status_as_of(now)
            );
            assert_eq!(
                task.stop(now),
                stoppable,
                "case {case:?}: expected a stop to find {}, got the other",
                if stoppable {
                    "something to stop"
                } else {
                    "nothing to stop"
                }
            );
        }
    }
}
