// SPDX-License-Identifier: CC0-1.0

//! The EXECUTIONS of a model monitor configuration — the runs its own schedule makes due — as
//! `ListModelMonitorExecutions` reports them.
//!
//! One submodule rather than more lines in [`super::model_monitor`], because this is the
//! configuration's own RUN HISTORY with its own schedule reading, its own statuses, its own
//! clock spans and its own retention: the configuration record carries the history and the
//! cursor, and everything that decides what is in them lives here.
//!
//! # What an execution IS
//!
//! "Lists the executions of a model monitor configuration, newest first"
//! (`ListModelMonitorExecutions`), and an execution is identified by "the date and time that
//! the execution was scheduled to run" (`GetModelMonitorExecution$ScheduledAt`,
//! `ModelMonitorExecutionSummary$ScheduledAt`), which is also how `GetModelMonitorExecution`
//! addresses one. So an execution is not something a caller creates: it is one occurrence of
//! the configuration's own `ScheduleConfig`, and the set of them follows from the schedule, the
//! instant the configuration started running and the clock.
//!
//! Which is why the executions are MATERIALISED rather than invented: each run was due at the
//! instant its schedule named whether or not anybody called, so a reporting operation may
//! record the ones already due ([`ModelMonitorConfig::settle_executions`]) and what a later
//! caller sees is unchanged by the earlier call. A run not yet due is not recorded, so a
//! caller never reads a run that has not happened.
//!
//! # What a run of this emulator COMPUTES
//!
//! A run reads the traces its target produced and scores them. This service holds no trace of
//! a monitored target — nothing in it records one — so a run samples none, and the modelled
//! answer for a run that produced no scored result is exactly that: `NoTraffic`, "the reason
//! that the execution produced no scored result" (`ModelMonitorExecutionReasonCode`). The
//! counts a run reports are therefore zero because the store holds nothing to count, never
//! because a count was left out ([`ModelMonitorExecution::traces_sampled`]).
//!
//! # WHAT BOUNDS IT
//!
//! A configuration keeps at most [`MODEL_MONITOR_EXECUTION_HISTORY`] runs, the newest, and one
//! call materialises at most [`MODEL_MONITOR_EXECUTION_CATCHUP_LIMIT`] of them, so neither the
//! store nor the work one report does grows with how long the emulator has been running.

use super::*;

use ::chrono::{DateTime, Utc};
use ::service_common::schedule_expression::ScheduleExpression;

/// `ModelMonitorExecutionStatus`'s members this slice reaches. The three it does not —
/// `Failed`, `Stopping` and `Stopped` (`smithy_query(query="shape",
/// shape="ModelMonitorExecutionStatus")`) — belong to a run that failed or that something
/// stopped, and this emulator's model monitor API binds no operation that stops one. Named
/// once here so no handler compares a bare string literal.
pub const MODEL_MONITOR_EXECUTION_STATUS_PENDING: &str = "Pending";
/// See [`MODEL_MONITOR_EXECUTION_STATUS_PENDING`]: "The execution is in progress."
pub const MODEL_MONITOR_EXECUTION_STATUS_IN_PROGRESS: &str = "InProgress";
/// See [`MODEL_MONITOR_EXECUTION_STATUS_PENDING`]: "The execution completed."
pub const MODEL_MONITOR_EXECUTION_STATUS_COMPLETED: &str = "Completed";

/// The `ModelMonitorExecutionReasonCode` a run that scored nothing reports: "NoTraffic", the
/// member standing for a target that produced nothing for the run to evaluate.
pub const MODEL_MONITOR_EXECUTION_REASON_NO_TRAFFIC: &str = "NoTraffic";

/// How long after the instant it was scheduled at a run starts.
///
/// The emulator's OWN span, not a duration AWS documents: the model states none for this
/// family, and the `Pending` status exists, so the span is compressed and never zero — a
/// caller reading straight after the run fell due still observes `Pending`. Stored as the
/// scheduled instant and never slept on ([`ModelMonitorExecution::started_at`]).
pub const MODEL_MONITOR_EXECUTION_STARTS_AFTER: Duration = Duration::from_secs(3);

/// How long after it started a run ends, on the same terms as
/// [`MODEL_MONITOR_EXECUTION_STARTS_AFTER`]: a caller reading while it runs observes
/// `InProgress`, and one that waits observes `Completed`.
pub const MODEL_MONITOR_EXECUTION_ENDS_AFTER: Duration = Duration::from_secs(3);

/// How many runs one configuration keeps — the newest, the ones a listing reports first.
///
/// The emulator's own ceiling on the run history, so a configuration left running does not
/// grow the store without end. Above the page a listing can serve
/// ([`MAX_PAGE_SIZE`]), so a caller still pages through more than one page of runs.
pub const MODEL_MONITOR_EXECUTION_HISTORY: usize = 100;

/// The most schedule instants ONE report walks while catching a configuration up with the
/// clock, so a configuration whose schedule has named very many instants since it was last
/// read costs a bounded amount of work; the rest are caught up by the next report.
pub const MODEL_MONITOR_EXECUTION_CATCHUP_LIMIT: usize = 500;

/// One execution of a model monitor configuration: the instant its schedule made it due, and
/// the version of the configuration that was in force then.
///
/// The statuses and the two instants it reports are READ OFF the scheduled instant rather than
/// stored beside it ([`Self::status`]), so the record cannot disagree with the clock and
/// nothing has to be settled a second time.
#[derive(Debug, Clone)]
pub struct ModelMonitorExecution {
    /// "The date and time that the execution was scheduled to run" — the instant the
    /// configuration's own schedule named, which is what identifies this run.
    pub scheduled_at: SystemTime,
    /// "The version of the model monitor configuration that the execution used"
    /// (`GetModelMonitorExecution$ConfigVersion`): the version the configuration carried when
    /// the run was materialised. A run is materialised by the first report at or after it fell
    /// due, so a run caught up after an update carries the version in force then — no handler
    /// settles the runs owed before it bumps [`ModelMonitorConfig::version`].
    pub config_version: i64,
}

impl ModelMonitorExecution {
    /// When the run starts, i.e. the instant the clock owes its `Pending` -> `InProgress`
    /// move.
    pub fn started_at(&self) -> SystemTime {
        self.scheduled_at + MODEL_MONITOR_EXECUTION_STARTS_AFTER
    }

    /// When the run ends, i.e. the instant the clock owes its `InProgress` -> `Completed`
    /// move.
    pub fn ended_at(&self) -> SystemTime {
        self.started_at() + MODEL_MONITOR_EXECUTION_ENDS_AFTER
    }

    /// The status this run carries at `now`.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if now >= self.ended_at() {
            MODEL_MONITOR_EXECUTION_STATUS_COMPLETED
        } else if now >= self.started_at() {
            MODEL_MONITOR_EXECUTION_STATUS_IN_PROGRESS
        } else {
            MODEL_MONITOR_EXECUTION_STATUS_PENDING
        }
    }

    /// The traces this run has sampled, or `None` while it has not started: a run reports no
    /// count before it is running.
    ///
    /// A run samples the traces the monitored target produced. This service holds no trace of
    /// one — nothing in it records a trace — so the count is zero because there is nothing to
    /// count, and [`Self::reason_code`] is what reports that to the caller.
    pub fn traces_sampled(&self, now: SystemTime) -> Option<i64> {
        (now >= self.started_at()).then_some(0)
    }

    /// "The reason that the execution produced no scored result. This field is absent when the
    /// execution produced a scored result" — so it is reported for a run that has ENDED having
    /// sampled nothing, and left out while the run has not ended yet.
    pub fn reason_code(&self, now: SystemTime) -> Option<&'static str> {
        (self.status(now) == MODEL_MONITOR_EXECUTION_STATUS_COMPLETED
            && self.traces_sampled(now) == Some(0))
        .then_some(MODEL_MONITOR_EXECUTION_REASON_NO_TRAFFIC)
    }

    /// This run as a page boundary — the scheduled instant, which identifies one run of one
    /// configuration, rendered at the resolution this service reports a timestamp at.
    ///
    /// What [`encode_page_token`] names the boundary of a page of runs by, so a `NextToken`
    /// resolves against a freshly computed result set the way every other paginated listing of
    /// this service resolves one.
    pub fn page_boundary(&self) -> String {
        let at = timestamp(self.scheduled_at);
        format!("{}.{:09}", at.secs(), at.subsec_nanos())
    }
}

/// The schedule a model monitor configuration runs on: the reading of its
/// `ScheduleConfig.ScheduleExpression`.
///
/// The expression is read with the ONE reading of a caller-supplied schedule this workspace
/// has (`service_common::schedule_expression`), so the forms this family's schedules are
/// written in — the `cron(…)` expressions SageMaker's monitoring schedules document, and the
/// `rate(…)` form the same grammar carries — are read by the maintained parser rather than by
/// a grammar written here.
#[derive(Debug, Clone)]
pub struct ModelMonitorSchedule(ScheduleExpression);

impl ModelMonitorSchedule {
    /// Read `expression`, or `None` when it is not a schedule this workspace reads. A
    /// configuration whose expression names no instant owes no run at all.
    pub fn read(expression: &str) -> Option<Self> {
        ::service_common::schedule_expression::parse(expression)
            .ok()
            .map(Self)
    }

    /// The first instant this schedule names strictly after `anchor`, or `None` when it names
    /// none — a one-shot expression already past, or a calendar whose year field is behind.
    pub fn next_after(&self, anchor: SystemTime) -> Option<SystemTime> {
        match &self.0 {
            // A one-shot expression names its instant and no other, so it is a further run
            // only while it is still ahead of the anchor.
            ScheduleExpression::At(at) => {
                let at = system_time_of(at.and_utc());
                (at > anchor).then_some(at)
            }
            ScheduleExpression::Rate {
                value,
                unit_seconds,
            } => value
                .checked_mul(*unit_seconds)
                .and_then(|seconds| anchor.checked_add(Duration::from_secs(seconds))),
            ScheduleExpression::Cron(calendar) => calendar
                .after(&DateTime::<Utc>::from(anchor))
                .next()
                .map(system_time_of),
        }
    }
}

/// A calendar instant as the instant this service stores, read in UTC: the schedules of this
/// family name no time zone of their own, so the expression is evaluated where every other
/// instant in this service is.
fn system_time_of(at: DateTime<Utc>) -> SystemTime {
    SystemTime::from(at)
}

impl ModelMonitorConfig {
    /// Materialise every execution this configuration's schedule has ALREADY made due, and
    /// answer how many runs that recorded.
    ///
    /// The one write a reporting operation may make about a run: each one fell due at the
    /// instant the schedule named whether or not anybody called, so recording it leaves what a
    /// later caller sees unchanged, and a run still ahead of `now` is not recorded at all.
    ///
    /// "The configuration is enabled and runs on its schedule" (`Active`) against "The
    /// configuration is paused. Its schedule is kept, but the configuration doesn't run"
    /// (`Inactive`): a configuration that is not `Active` runs nothing, so an instant that
    /// falls while it is paused is passed over rather than recorded — its schedule is kept, so
    /// the cursor moves on and the configuration resumes on the same grid. Settle the
    /// configuration's own status before calling this ([`ModelMonitorConfig::settle_status`]),
    /// so a configuration whose stand-up the clock already completed runs from the instant it
    /// became `Active`.
    pub fn settle_executions(&mut self, now: SystemTime) -> usize {
        let Some(schedule) = ModelMonitorSchedule::read(&self.schedule_config.schedule_expression)
        else {
            return 0;
        };
        let running = self.status == MODEL_MONITOR_CONFIG_STATUS_ACTIVE;
        let mut recorded = 0;
        for _ in 0..MODEL_MONITOR_EXECUTION_CATCHUP_LIMIT {
            let Some(due) = self.next_run_due_at.filter(|due| *due <= now) else {
                break;
            };
            self.next_run_due_at = schedule.next_after(due);
            if running {
                self.executions.push(ModelMonitorExecution {
                    scheduled_at: due,
                    config_version: self.version,
                });
                recorded += 1;
            }
        }
        // The history is bounded and holds the NEWEST runs, so what a listing reports first is
        // what is kept.
        if let Some(over) = self
            .executions
            .len()
            .checked_sub(MODEL_MONITOR_EXECUTION_HISTORY)
            .filter(|over| *over > 0)
        {
            self.executions.drain(..over);
        }
        recorded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{BedrockModelSource, ModelMonitorScheduleConfig, MonitoringSource};

    /// An instant on a whole minute, so a `cron(…)` grid and a `rate(…)` span can be stated
    /// against the same anchor.
    const ANCHOR: Duration = Duration::from_secs(1_700_000_040);

    /// A configuration that became `Active` at `active_at` and runs on `expression`, as
    /// `CreateModelMonitorConfig` writes one and the clock then stands it up.
    fn config(expression: &str, active_at: SystemTime) -> ModelMonitorConfig {
        ModelMonitorConfig {
            name: "monitor".to_string(),
            arn: resource_arn("us-east-1", MODEL_MONITOR_CONFIG_KIND, "monitor"),
            monitoring_source: MonitoringSource::BedrockModel(BedrockModelSource {
                model_id: "anthropic.claude-v2".to_string(),
                request_metadata: None,
            }),
            evaluation_config: None,
            schedule_config: ModelMonitorScheduleConfig {
                schedule_expression: expression.to_string(),
            },
            role_arn: format!(
                "arn:aws:iam::{}:role/service-role/monitor",
                ::engine::EMULATOR_ACCOUNT_ID
            ),
            tags: Vec::new(),
            client_token: None,
            status: MODEL_MONITOR_CONFIG_STATUS_ACTIVE.to_string(),
            status_reason: None,
            version: MODEL_MONITOR_CONFIG_FIRST_VERSION,
            created_at: active_at - MODEL_MONITOR_CONFIG_ACTIVE_AFTER,
            updated_at: active_at - MODEL_MONITOR_CONFIG_ACTIVE_AFTER,
            active_due_at: active_at,
            release_due_at: None,
            update_client_token: None,
            executions: Vec::new(),
            next_run_due_at: Some(active_at),
        }
    }

    /// The scheduled instants of a configuration's runs, as seconds since the epoch, oldest
    /// first — the order the history is kept in.
    fn scheduled_seconds(config: &ModelMonitorConfig) -> Vec<u64> {
        config
            .executions
            .iter()
            .map(|execution| {
                execution
                    .scheduled_at
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .expect("the fixture's instants are after the epoch")
                    .as_secs()
            })
            .collect()
    }

    /// RULE: a configuration runs at the instants its own schedule names, from the instant it
    /// started running, and a reporting call records exactly the runs the clock has already
    /// made due.
    #[test]
    fn runs_fall_on_the_instants_the_schedule_names() {
        let active_at = SystemTime::UNIX_EPOCH + ANCHOR;
        // Rows differ along the FORM of the expression and the cadence it names: a rate in
        // each of the two units this family's schedules are written in, the hourly and the
        // daily `cron(…)` expressions SageMaker's monitoring schedules document
        // (`smithy_query(query="doc",shape="ScheduleConfig",member="ScheduleExpression")`), a
        // one-shot `at(…)`, and a value that is not a schedule at all.
        let cases: Vec<(&str, &str, Duration, Vec<u64>)> = vec![
            (
                "a rate in hours, read two hours later",
                "rate(1 hour)",
                Duration::from_secs(2 * 3_600),
                vec![
                    ANCHOR.as_secs(),
                    ANCHOR.as_secs() + 3_600,
                    ANCHOR.as_secs() + 7_200,
                ],
            ),
            (
                "a rate in minutes, read an hour later",
                "rate(30 minutes)",
                Duration::from_secs(3_600),
                vec![
                    ANCHOR.as_secs(),
                    ANCHOR.as_secs() + 1_800,
                    ANCHOR.as_secs() + 3_600,
                ],
            ),
            (
                "the documented hourly cron, read 90 minutes later",
                "cron(0 * ? * * *)",
                Duration::from_secs(5_400),
                // The first run falls when the configuration starts running (22:14:00Z); every
                // later one falls on the expression's own grid, i.e. the next hour (23:00:00Z).
                vec![ANCHOR.as_secs(), 1_700_002_800],
            ),
            (
                "the documented daily cron at noon, read two days later",
                "cron(0 12 ? * * *)",
                Duration::from_secs(2 * 86_400),
                vec![ANCHOR.as_secs(), 1_700_049_600, 1_700_136_000],
            ),
            (
                "a one-shot expression, read a day later",
                "at(2023-11-14T22:20:00)",
                Duration::from_secs(86_400),
                // The instant the configuration started running, and then the single instant
                // the expression names.
                vec![ANCHOR.as_secs(), 1_700_000_400],
            ),
            (
                "a value that is not a schedule",
                "every now and then",
                Duration::from_secs(86_400),
                Vec::new(),
            ),
        ];

        for (case, expression, elapsed, expected) in cases {
            let mut subject = config(expression, active_at);
            let recorded = subject.settle_executions(active_at + elapsed);
            assert_eq!(
                scheduled_seconds(&subject),
                expected,
                "case {case:?}: expected runs at {expected:?}, got {:?}",
                scheduled_seconds(&subject)
            );
            assert_eq!(
                recorded,
                expected.len(),
                "case {case:?}: expected {} run(s) to be recorded, got {recorded}",
                expected.len()
            );
            // Settling again at the same instant records nothing more, so one report never
            // changes what the next one sees.
            assert_eq!(
                subject.settle_executions(active_at + elapsed),
                0,
                "case {case:?}: a second settle at the same instant recorded another run"
            );
        }
    }

    /// RULE: a run's status and the two instants it reports are owed by the CLOCK — it is
    /// `Pending` until it starts, `InProgress` until it ends, `Completed` after that — and a
    /// run that produced no scored result reports why.
    #[test]
    fn a_run_moves_through_its_statuses_as_the_clock_falls_due() {
        let scheduled_at = SystemTime::UNIX_EPOCH + ANCHOR;
        let execution = ModelMonitorExecution {
            scheduled_at,
            config_version: MODEL_MONITOR_CONFIG_FIRST_VERSION,
        };
        let starts = MODEL_MONITOR_EXECUTION_STARTS_AFTER;
        let ends = starts + MODEL_MONITOR_EXECUTION_ENDS_AFTER;
        // Each row is how long after the scheduled instant the read arrives, and what the run
        // reports then: each span's two sides and a read far past the end.
        let cases = [
            (Duration::ZERO, MODEL_MONITOR_EXECUTION_STATUS_PENDING),
            (starts / 2, MODEL_MONITOR_EXECUTION_STATUS_PENDING),
            (
                starts - Duration::from_millis(1),
                MODEL_MONITOR_EXECUTION_STATUS_PENDING,
            ),
            (starts, MODEL_MONITOR_EXECUTION_STATUS_IN_PROGRESS),
            (
                ends - Duration::from_millis(1),
                MODEL_MONITOR_EXECUTION_STATUS_IN_PROGRESS,
            ),
            (ends, MODEL_MONITOR_EXECUTION_STATUS_COMPLETED),
            (
                ends + Duration::from_secs(86_400),
                MODEL_MONITOR_EXECUTION_STATUS_COMPLETED,
            ),
        ];
        for (elapsed, expected) in cases {
            let now = scheduled_at + elapsed;
            let status = execution.status(now);
            assert_eq!(
                status, expected,
                "case {elapsed:?} after the scheduled instant: expected {expected}, got {status}"
            );
            let has_started = expected != MODEL_MONITOR_EXECUTION_STATUS_PENDING;
            assert_eq!(
                execution.traces_sampled(now).is_some(),
                has_started,
                "case {elapsed:?} after the scheduled instant: expected a sampled-trace count \
                 only once the run started, got {:?}",
                execution.traces_sampled(now)
            );
            assert_eq!(
                execution.reason_code(now),
                (expected == MODEL_MONITOR_EXECUTION_STATUS_COMPLETED)
                    .then_some(MODEL_MONITOR_EXECUTION_REASON_NO_TRAFFIC),
                "case {elapsed:?} after the scheduled instant: expected the reason for no \
                 scored result only on a run that ended, got {:?}",
                execution.reason_code(now)
            );
        }
        assert_eq!(
            execution.started_at(),
            scheduled_at + starts,
            "the run starts one span after the instant it was scheduled at"
        );
        assert_eq!(
            execution.ended_at(),
            scheduled_at + ends,
            "the run ends one span after it started"
        );
    }

    /// RULE: a paused configuration keeps its schedule but runs nothing, so an instant that
    /// falls while it is paused produces no execution and the configuration resumes on the
    /// same grid.
    #[test]
    fn a_paused_configuration_runs_nothing_and_keeps_its_schedule() {
        let active_at = SystemTime::UNIX_EPOCH + ANCHOR;
        let mut subject = config("rate(1 hour)", active_at);
        subject.status = MODEL_MONITOR_CONFIG_STATUS_INACTIVE.to_string();
        let recorded = subject.settle_executions(active_at + Duration::from_secs(2 * 3_600));
        assert_eq!(
            (recorded, scheduled_seconds(&subject)),
            (0, Vec::new()),
            "case \"paused\": expected no run at all, got {recorded} and {:?}",
            scheduled_seconds(&subject)
        );

        subject.status = MODEL_MONITOR_CONFIG_STATUS_ACTIVE.to_string();
        subject.settle_executions(active_at + Duration::from_secs(4 * 3_600));
        assert_eq!(
            scheduled_seconds(&subject),
            vec![ANCHOR.as_secs() + 3 * 3_600, ANCHOR.as_secs() + 4 * 3_600],
            "case \"resumed\": expected the runs from the instants due after the pause, on the \
             same grid, got {:?}",
            scheduled_seconds(&subject)
        );
    }

    /// RULE: the run history one configuration keeps is bounded, and what it keeps is the
    /// NEWEST runs — the ones a listing reports first.
    #[test]
    fn the_history_a_configuration_keeps_is_bounded() {
        let active_at = SystemTime::UNIX_EPOCH + ANCHOR;
        let mut subject = config("rate(1 minute)", active_at);
        let kept = MODEL_MONITOR_EXECUTION_HISTORY as u64;
        // Two more instants than the history keeps have fallen due.
        let elapsed = Duration::from_secs((kept + 1) * 60);
        subject.settle_executions(active_at + elapsed);
        let scheduled = scheduled_seconds(&subject);
        assert_eq!(
            scheduled.len(),
            MODEL_MONITOR_EXECUTION_HISTORY,
            "expected the history to be capped at {MODEL_MONITOR_EXECUTION_HISTORY}, got {}",
            scheduled.len()
        );
        assert_eq!(
            (scheduled.first().copied(), scheduled.last().copied()),
            (
                Some(ANCHOR.as_secs() + 2 * 60),
                Some(ANCHOR.as_secs() + (kept + 1) * 60)
            ),
            "expected the newest {MODEL_MONITOR_EXECUTION_HISTORY} runs to be the ones kept, \
             got {scheduled:?}"
        );
    }
}
