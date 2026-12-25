// SPDX-License-Identifier: CC0-1.0

//! WHERE a Spark session's driver output goes: the CloudWatch Logs group its monitoring
//! configuration names, in the two streams that session's driver writes.
//!
//! `MonitoringConfiguration$CloudWatchLoggingConfiguration` is "Configuration settings for
//! delivering logs to Amazon CloudWatch log groups", whose `LogGroup` is "the name of the log
//! group in Amazon CloudWatch Logs where you want to publish your logs" — so naming a group is
//! not a value to echo back out of `GetSession`: it makes the session's driver output EXIST in
//! that group, which is the documented way a client monitors and debugs a session. Until it
//! does, a client that starts a session and tails the group reads an empty group whatever the
//! session ran.
//!
//! # What is delivered, and where
//!
//! * the GROUP and the stream PREFIX are the ones the session's own configuration names,
//!   resolved ONCE when the session was started
//!   ([`session_monitoring_configuration`]) and read off the session's record from then on
//!   ([`session_log_delivery`]). So delivery is BOUND AT START: a workgroup whose default
//!   logging is moved to another group afterwards does not move a session already running —
//!   that session keeps writing to the group it started with, and a session started after the
//!   move writes to the new one.
//! * the STREAM is keyed by the workgroup, the session and the driver's console stream —
//!   `<LogStreamNamePrefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/stdout`
//!   and the same with `stderr` ([`driver_log_stream`]). The model states no stream scheme, so
//!   this is the recorded keying; the session id is always part of it, which is what tells one
//!   session's driver output from another's in a group many sessions write to.
//! * WHICH of the two streams is delivered is `LogTypes`, "the types of logs that you want to
//!   publish to CloudWatch", keyed by worker type exactly as the other Spark services of this
//!   workspace key it ([`delivers`]); a configuration naming none publishes the driver's
//!   standard output and standard error ([`DEFAULT_DRIVER_LOG_TYPES`]).
//! * each log event is the container's line as a JSON object carrying it under
//!   [`LOG_RECORD_LINE_MEMBER`], beside the console stream that wrote it and the instant
//!   ([`log_record`]), which is the form the driver's container log is delivered in.
//!
//! # What the lines ARE
//!
//! Two things, and nothing besides:
//!
//! * the driver's own records of the session coming up, which are the Apache Spark framework's
//!   OWN logging ([`crate::state::spark_driver_log`]) — the release the driver runs, the
//!   application it was submitted as, the executors it registered with their data processing
//!   units, the concurrency its engine configuration gave it, its warehouse path and the
//!   notebook it serves, each record named with the `org.apache.spark` logger of the component
//!   it happened in. Every one of them is read off the session's own record, so a record in the
//!   group states something that really happened to that session, in the same relation to it as
//!   the platform records a function's run leaves in its own log group.
//! * what a CALCULATION submitted into the session really WROTE
//!   ([`crate::state::calculation_engine`] runs the code block): its standard output goes to the
//!   driver's `stdout` stream and its standard error to the `stderr` one, line for line. Nothing
//!   is composed for it — a cell that printed nothing leaves no event, and a cell that raised
//!   leaves its own traceback.
//!
//! The write itself is the one vended-logs write of this workspace
//! ([`::service_common::cloudwatch_logs::delivered_into_held_group_over`]): the stream is
//! created and the events are put through CloudWatch Logs' OWN ingest path, so a delivered line
//! and `DescribeLogStreams`, `GetLogEvents` and `FilterLogEvents` cannot disagree about it. The
//! GROUP is one the ACCOUNT holds — the session was POINTED AT it — so none is created and
//! nothing about the group itself (its encryption key among it) is touched by a delivery: a
//! configuration naming a group nothing holds loses the lines, which is what a client reading
//! that group back finds.
//!
//! It is BEST EFFORT, as every vended-logs destination's write is: the session has already been
//! started, so a group the account has since deleted — or an emulator assembled without
//! CloudWatch Logs to write to — loses the lines and is traced rather than failing the call.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::*;

/// The worker type a Spark session's DRIVER runs as, which is the segment its streams carry.
///
/// RECORDED: the model's `LogTypesMap` keys are open strings, and this is the worker type the
/// driver of a Spark session is keyed by across this workspace's Spark services.
pub const SPARK_DRIVER_WORKER_TYPE: &str = "SPARK_DRIVER";

/// The driver's standard output, as the last segment of the stream it is delivered to.
pub const DRIVER_STDOUT_LOG_TYPE: &str = "stdout";

/// The driver's standard error; see [`DRIVER_STDOUT_LOG_TYPE`].
pub const DRIVER_STDERR_LOG_TYPE: &str = "stderr";

/// The console streams a configuration that names no `LogTypes` publishes: both of the
/// driver's own.
pub const DEFAULT_DRIVER_LOG_TYPES: &[&str] = &[DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE];

/// The segment of a driver stream's name that names the WORKGROUP the session runs in.
///
/// Shared with the keying the same output's objects carry where a session publishes them to
/// Amazon S3 ([`super::session_s3_logs`]), so one session's driver output is keyed by the same
/// segments wherever it is delivered.
pub(crate) const WORK_GROUPS_SEGMENT: &str = "workgroups";

/// The segment that names the SESSION, see [`WORK_GROUPS_SEGMENT`].
pub(crate) const SESSIONS_SEGMENT: &str = "sessions";

/// The member one delivered log event carries the container's line under: the line is the
/// `log` of the record, which is how the container's output is delivered.
pub const LOG_RECORD_LINE_MEMBER: &str = "log";

/// The member naming WHICH of the container's two streams wrote the line
/// ([`DRIVER_STDOUT_LOG_TYPE`], [`DRIVER_STDERR_LOG_TYPE`]).
pub const LOG_RECORD_STREAM_MEMBER: &str = "stream";

/// The member carrying the instant the line was read off the container.
pub const LOG_RECORD_TIME_MEMBER: &str = "time";

/// WHERE one session's driver output is delivered, resolved from the configuration the session
/// was STARTED under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionLogDelivery {
    /// The group the output is delivered to — `CloudWatchLoggingConfiguration$LogGroup`.
    pub log_group: String,
    /// `LogStreamNamePrefix`, which every stream of this session's driver is named under, or
    /// `None` for a configuration that names none.
    pub stream_prefix: Option<String>,
    /// The workgroup the session runs in, which its streams are keyed by.
    pub work_group: String,
    /// The session itself, which its streams are keyed by.
    pub session_id: String,
    /// The `LogTypes` the configuration asks for, keyed by worker type, or `None` for one that
    /// names none ([`DEFAULT_DRIVER_LOG_TYPES`]).
    pub log_types: Option<BTreeMap<String, Vec<String>>>,
}

/// Where `session`'s driver output is delivered, or `None` for a session nothing asked
/// CloudWatch delivery of.
///
/// Read off the session's STORED monitoring configuration, which the start resolved once from
/// the request and the workgroup ([`session_monitoring_configuration`]) — so the destination is
/// the one the session was started with whatever the workgroup says now. A configuration whose
/// `Enabled` is false asks for no delivery ("Enables CloudWatch logging"), and one that names
/// no group names no destination to deliver to.
#[must_use]
pub fn session_log_delivery(session: &SessionRecord) -> Option<SessionLogDelivery> {
    let configured = session
        .monitoring_configuration
        .as_ref()?
        .cloud_watch_logging_configuration
        .as_ref()?;
    if !configured.enabled {
        return None;
    }
    let log_group = configured
        .log_group
        .as_deref()
        .map(str::trim)
        // `LogGroup` carries CloudWatch Logs' own `@pattern` and `@length`, so the framework
        // refuses a value no group could carry before it reaches here; the reading is kept
        // because a value outside that domain names no group a line could be written to.
        .filter(|name| ::service_common::cloudwatch_logs::is_log_group_name(name))?
        .to_string();
    Some(SessionLogDelivery {
        log_group,
        stream_prefix: configured
            .log_stream_name_prefix
            .as_deref()
            .filter(|prefix| !prefix.is_empty())
            .map(str::to_string),
        work_group: session.work_group.clone(),
        session_id: session.id.clone(),
        log_types: configured.log_types.as_ref().and_then(|asked| {
            let held: BTreeMap<String, Vec<String>> = asked
                .iter()
                .map(|(worker_type, log_types)| (worker_type.clone(), log_types.clone()))
                .collect();
            (!held.is_empty()).then_some(held)
        }),
    })
}

/// The stream `log_type` of this session's driver is delivered to:
/// `<LogStreamNamePrefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/<log type>`.
///
/// RECORDED keying — the model states no stream scheme — and the session id is always part of
/// it, so one session's driver output is found by name alone in a group many sessions write to.
/// A configuration that named no prefix is keyed by the session alone.
#[must_use]
pub fn driver_log_stream(delivery: &SessionLogDelivery, log_type: &str) -> String {
    let keyed = format!(
        "{WORK_GROUPS_SEGMENT}/{}/{SESSIONS_SEGMENT}/{}/{SPARK_DRIVER_WORKER_TYPE}/{log_type}",
        delivery.work_group, delivery.session_id
    );
    match delivery.stream_prefix.as_deref() {
        Some(prefix) => format!("{prefix}/{keyed}"),
        None => keyed,
    }
}

/// Whether `delivery` asks for the driver's `log_type` stream.
///
/// A configuration that names no `LogTypes` asks for both of the driver's console streams
/// ([`DEFAULT_DRIVER_LOG_TYPES`]); one that names them asks for exactly what it names, under the
/// worker type the driver runs as. Both halves are matched without regard to case: the worker
/// and log types are open strings in the model, so a configuration spelling one in another
/// casing names the same stream.
#[must_use]
pub fn delivers(delivery: &SessionLogDelivery, log_type: &str) -> bool {
    match delivery.log_types.as_ref() {
        None => DEFAULT_DRIVER_LOG_TYPES
            .iter()
            .any(|asked| asked.eq_ignore_ascii_case(log_type)),
        Some(asked) => asked.iter().any(|(worker_type, log_types)| {
            worker_type.trim().eq_ignore_ascii_case(SPARK_DRIVER_WORKER_TYPE)
                && log_types
                    .iter()
                    .any(|held| held.trim().eq_ignore_ascii_case(log_type))
        }),
    }
}

/// One container line as the log event it is delivered as: a JSON object carrying the line
/// under [`LOG_RECORD_LINE_MEMBER`], the console stream it was written on under
/// [`LOG_RECORD_STREAM_MEMBER`] and the instant it was read off the container under
/// [`LOG_RECORD_TIME_MEMBER`].
///
/// That is the container log record a line is delivered as — the line itself, which of the
/// container's two streams wrote it, and when — so a reader of the group tells one stream's
/// output from the other's by the record alone, as well as by the stream it is held in.
/// Rendered through the JSON encoder, so a line carrying a quote, a backslash or anything else
/// reaches the group as the line it is.
#[must_use]
pub fn log_record(line: &str, log_type: &str, at: SystemTime) -> String {
    ::serde_json::json!({
        LOG_RECORD_LINE_MEMBER: line,
        LOG_RECORD_STREAM_MEMBER: log_type,
        LOG_RECORD_TIME_MEMBER: instant(at),
    })
    .to_string()
}

/// `at` as a container log record states it: the date and time, read off the one timestamp
/// rendering this workspace has rather than computed here.
///
/// Shared with the records the driver's own log carries
/// ([`crate::state::spark_driver_log::spark_log_record`]), so an event's envelope and the record
/// inside it state one instant in one form.
pub(crate) fn instant(at: SystemTime) -> String {
    ::aws_smithy_types::DateTime::from(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// The lines one console stream's `text` is delivered as, in the order they were written.
///
/// CloudWatch Logs holds EVENTS, so a line is an event; a blank line carries none, because
/// there is nothing for a reader to read in it. Each of them becomes one record where it is
/// delivered ([`deliver_driver_output`]).
#[must_use]
pub fn log_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// Deliver `stdout` and `stderr` — the lines the session's driver wrote on each console stream
/// — to the streams `delivery` names.
///
/// Each stream is written only where the configuration asks for it ([`delivers`]) and only where
/// there is a line to write: CloudWatch Logs holds no event for a line nobody wrote, so a stream
/// nothing was written on is not created rather than opened empty, which would report a driver
/// as having logged where it logged nothing.
///
/// Best effort; see this module's header. Call it with NO state guard held — it awaits.
pub async fn deliver_driver_output(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    delivery: &SessionLogDelivery,
    stdout: &[String],
    stderr: &[String],
) {
    // The driver's engine records come FIRST: it logs its startup on the error stream and only
    // then prints, on its standard output, that the session is ready — so the events are
    // delivered in the order the driver wrote them.
    for (log_type, lines) in [
        (DRIVER_STDERR_LOG_TYPE, stderr),
        (DRIVER_STDOUT_LOG_TYPE, stdout),
    ] {
        if lines.is_empty() || !delivers(delivery, log_type) {
            continue;
        }
        // Each line is delivered as the container log record it is ([`log_record`]), which is
        // the form every event in these streams takes.
        let at = SystemTime::now();
        let records: Vec<String> = lines
            .iter()
            .map(|line| log_record(line, log_type, at))
            .collect();
        let log_stream = driver_log_stream(delivery, log_type);
        if !::service_common::cloudwatch_logs::delivered_into_held_group_over(
            callback,
            region,
            &delivery.log_group,
            &log_stream,
            &records,
        )
        .await
        {
            ::tracing::warn!(
                session_id = %delivery.session_id,
                log_group = %delivery.log_group,
                %log_stream,
                lines = records.len(),
                "the Spark driver's output could not be delivered to the log group the session \
                 was started with, so a client tailing that group will not read it",
            );
        }
    }
}

/// Deliver the records the driver of `session` writes as the session comes up, once the clock
/// has reached the instant its resources are due.
///
/// A session's driver starts with the session's RESOURCES — "CREATING - The session is being
/// started, including acquiring resources" — so its first output is owed at the instant those
/// resources are ([`SessionRecord::resources_due_at`]) rather than at the instant the start was
/// answered: a client reading the group before then reads a driver that has not come up yet.
/// The wait is this task's, never a caller's.
///
/// Nothing at all happens for a session whose configuration asks for no CloudWatch delivery.
pub fn deliver_driver_start(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session: &SessionRecord,
) {
    let Some(delivery) = session_log_delivery(session) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        // With no async runtime to spawn onto there is nothing to deliver the records on; the
        // session itself is unaffected.
        return;
    };
    let (stdout, stderr) = driver_start_records(session, session.resources_due_at);
    let callback = ctx.callback().clone();
    let region = region.to_string();
    let due_at = session.resources_due_at;
    runtime.spawn(async move {
        if let Ok(waited) = due_at.duration_since(SystemTime::now()) {
            ::tokio::time::sleep(waited).await;
        }
        deliver_driver_output(&callback, &region, &delivery, &stdout, &stderr).await;
    });
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::ops::types::{CloudWatchLoggingConfiguration, MonitoringConfiguration};

    /// A session started in `work_group` whose configuration carries `configured`.
    fn session_with(
        work_group: &str,
        session_id: &str,
        configured: Option<CloudWatchLoggingConfiguration>,
    ) -> SessionRecord {
        let mut record = SessionRecord::started(
            session_id.to_string(),
            work_group.to_string(),
            None,
            SystemTime::UNIX_EPOCH,
        );
        record.monitoring_configuration = Some(MonitoringConfiguration {
            cloud_watch_logging_configuration: configured,
            ..MonitoringConfiguration::default()
        });
        record
    }

    /// An enabled configuration naming `log_group` and nothing else.
    fn enabled(log_group: Option<&str>) -> CloudWatchLoggingConfiguration {
        CloudWatchLoggingConfiguration {
            enabled: true,
            log_group: log_group.map(str::to_string),
            ..CloudWatchLoggingConfiguration::default()
        }
    }

    /// One row of [`a_destination_is_the_group_an_enabled_configuration_names`]: the session's
    /// CloudWatch configuration, and the group and stream prefix it has to resolve to.
    struct DestinationRow {
        case: &'static str,
        configuration: Option<CloudWatchLoggingConfiguration>,
        /// The group and stream prefix the destination carries, or `None` for a configuration
        /// that names no destination at all.
        expected: Option<(&'static str, Option<&'static str>)>,
    }

    /// RULE: a session delivers to the group its own enabled configuration names, and to none
    /// at all where that configuration is absent, not enabled, or names no group a log group
    /// could be.
    #[test]
    fn a_destination_is_the_group_an_enabled_configuration_names() {
        let rows = [
            DestinationRow {
                case: "no CloudWatch configuration at all",
                configuration: None,
                expected: None,
            },
            DestinationRow {
                case: "a configuration with logging off",
                configuration: Some(CloudWatchLoggingConfiguration {
                    log_group: Some("/aws/athena/off".to_string()),
                    ..CloudWatchLoggingConfiguration::default()
                }),
                expected: None,
            },
            DestinationRow {
                case: "enabled, naming no group",
                configuration: Some(enabled(None)),
                expected: None,
            },
            DestinationRow {
                case: "enabled, naming a group",
                configuration: Some(enabled(Some("/aws/athena/sessions"))),
                expected: Some(("/aws/athena/sessions", None)),
            },
            DestinationRow {
                case: "enabled, naming a group and a prefix",
                configuration: Some(CloudWatchLoggingConfiguration {
                    log_stream_name_prefix: Some("drv-".to_string()),
                    ..enabled(Some("/aws/athena/sessions"))
                }),
                expected: Some(("/aws/athena/sessions", Some("drv-"))),
            },
            DestinationRow {
                // Outside `LogGroupName`'s published character set, so it names no group.
                case: "enabled, naming a group no log group could carry",
                configuration: Some(enabled(Some("has a space"))),
                expected: None,
            },
        ];
        for row in rows {
            let case = row.case;
            let session = session_with("spark", "s-00000000000000000", row.configuration);
            let actual = session_log_delivery(&session);
            let seen = actual
                .as_ref()
                .map(|held| (held.log_group.clone(), held.stream_prefix.clone()));
            let expected = row
                .expected
                .map(|(log_group, prefix)| (log_group.to_string(), prefix.map(str::to_string)));
            assert_eq!(
                seen, expected,
                "case {case:?}: expected the destination {expected:?}, got {seen:?}"
            );
        }
    }

    /// One row of [`a_driver_stream_names_the_workgroup_the_session_and_the_stream`]: what the
    /// configuration and the session name, and the stream their driver output goes to.
    struct StreamRow {
        case: &'static str,
        prefix: Option<&'static str>,
        work_group: &'static str,
        session_id: &'static str,
        log_type: &'static str,
        expected: &'static str,
    }

    /// RULE: a driver stream is named for the workgroup, the session and the console stream,
    /// under the configured prefix — so the session id is always part of its name.
    #[test]
    fn a_driver_stream_names_the_workgroup_the_session_and_the_stream() {
        let rows = [
            StreamRow {
                case: "no prefix",
                prefix: None,
                work_group: "spark",
                session_id: "s-0123456789abcdef",
                log_type: DRIVER_STDOUT_LOG_TYPE,
                expected: "workgroups/spark/sessions/s-0123456789abcdef/SPARK_DRIVER/stdout",
            },
            StreamRow {
                case: "a prefix ending in a hyphen",
                prefix: Some("drv-"),
                work_group: "spark",
                session_id: "s-0123456789abcdef",
                log_type: DRIVER_STDERR_LOG_TYPE,
                expected: "drv-/workgroups/spark/sessions/s-0123456789abcdef/SPARK_DRIVER/stderr",
            },
            StreamRow {
                case: "a nested prefix and another workgroup",
                prefix: Some("notebooks/eu"),
                work_group: "analytics.team-1",
                session_id: "s-fedcba9876543210",
                log_type: DRIVER_STDOUT_LOG_TYPE,
                expected: "notebooks/eu/workgroups/analytics.team-1/sessions/\
                           s-fedcba9876543210/SPARK_DRIVER/stdout",
            },
        ];
        for row in rows {
            let StreamRow {
                case,
                prefix,
                work_group,
                session_id,
                log_type,
                expected,
            } = row;
            let session = session_with(
                work_group,
                session_id,
                Some(CloudWatchLoggingConfiguration {
                    log_stream_name_prefix: prefix.map(str::to_string),
                    ..enabled(Some("/aws/athena/sessions"))
                }),
            );
            let delivery =
                session_log_delivery(&session).expect("an enabled configuration names a group");
            let actual = driver_log_stream(&delivery, log_type);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the stream {expected:?}, got {actual:?}"
            );
            // Every character of it is one CloudWatch Logs admits in a stream name
            // (`LogStreamName`, `@length(1..512)` and `@pattern ^[^:*]*$`).
            assert!(
                !actual.is_empty()
                    && actual.len() <= 512
                    && !actual.contains(':')
                    && !actual.contains('*'),
                "case {case:?}: expected a name CloudWatch Logs admits, got {actual:?}"
            );
            assert!(
                actual.contains(session_id),
                "case {case:?}: expected the session id in the stream name, got {actual:?}"
            );
        }
    }

    /// RULE: a configuration naming no `LogTypes` publishes both of the driver's console
    /// streams; one that names them publishes exactly what it names for the driver's worker
    /// type, whatever casing it spells either in.
    #[test]
    fn which_streams_are_published_follows_the_log_types() {
        let asked = |worker_type: &str, log_types: &[&str]| {
            let mut held = HashMap::new();
            held.insert(
                worker_type.to_string(),
                log_types.iter().map(|held| (*held).to_string()).collect(),
            );
            CloudWatchLoggingConfiguration {
                log_types: Some(held),
                ..enabled(Some("/aws/athena/sessions"))
            }
        };
        // (case, configuration, log type, published)
        let rows: &[(&str, CloudWatchLoggingConfiguration, &str, bool)] = &[
            (
                "no log types: standard output",
                enabled(Some("/aws/athena/sessions")),
                DRIVER_STDOUT_LOG_TYPE,
                true,
            ),
            (
                "no log types: standard error",
                enabled(Some("/aws/athena/sessions")),
                DRIVER_STDERR_LOG_TYPE,
                true,
            ),
            (
                "only the driver's standard error asked for",
                asked(SPARK_DRIVER_WORKER_TYPE, &[DRIVER_STDERR_LOG_TYPE]),
                DRIVER_STDOUT_LOG_TYPE,
                false,
            ),
            (
                "the driver's standard error asked for",
                asked(SPARK_DRIVER_WORKER_TYPE, &[DRIVER_STDERR_LOG_TYPE]),
                DRIVER_STDERR_LOG_TYPE,
                true,
            ),
            (
                "the worker type and log type spelled in another casing",
                asked("spark_driver", &["STDOUT"]),
                DRIVER_STDOUT_LOG_TYPE,
                true,
            ),
            (
                "another worker type asked for",
                asked("SPARK_EXECUTOR", &[DRIVER_STDOUT_LOG_TYPE]),
                DRIVER_STDOUT_LOG_TYPE,
                false,
            ),
        ];
        for (case, configured, log_type, expected) in rows {
            let session = session_with("spark", "s-0123456789abcdef", Some(configured.clone()));
            let delivery =
                session_log_delivery(&session).expect("an enabled configuration names a group");
            let actual = delivers(&delivery, log_type);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected published={expected} for {log_type}, got {actual}"
            );
        }
    }

    /// RULE: every delivered event is a JSON object carrying the container's line under the
    /// `log` member, the console stream that wrote it under `stream` and the instant under
    /// `time` — one event per line written and none for a blank one.
    #[test]
    fn every_event_carries_its_line_under_the_log_member() {
        // (case, the console text, the lines it has to be delivered as)
        let rows: &[(&str, &str, &[&str])] = &[
            ("one line", "ready\n", &["ready"]),
            (
                "three lines, a blank one between two",
                "first\n\nsecond\nthird\n",
                &["first", "second", "third"],
            ),
            (
                "a line carrying a quote and a backslash",
                "said \"hi\" at c:\\spark\n",
                &["said \"hi\" at c:\\spark"],
            ),
            ("nothing written at all", "", &[]),
        ];
        for (case, text, expected) in rows {
            let lines = log_lines(text);
            assert_eq!(
                lines.len(),
                expected.len(),
                "case {case:?}: expected {} event(s), got {lines:?}",
                expected.len()
            );
            // The same text on either console stream: which one wrote it is a member of the
            // record, so a reader of one event knows which stream it came from.
            for log_type in [DRIVER_STDOUT_LOG_TYPE, DRIVER_STDERR_LOG_TYPE] {
                let at = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_798_761_599);
                for (record, line) in lines
                    .iter()
                    .map(|held| log_record(held, log_type, at))
                    .zip(expected.iter())
                {
                    let parsed: ::serde_json::Value = ::serde_json::from_str(&record)
                        .unwrap_or_else(|_| {
                            panic!("case {case:?}: {record:?} must be a JSON object")
                        });
                    let carried = parsed[LOG_RECORD_LINE_MEMBER].as_str().unwrap_or_default();
                    assert_eq!(
                        carried, *line,
                        "case {case:?}: expected the line {line:?} under \
                         {LOG_RECORD_LINE_MEMBER}, got {carried:?}"
                    );
                    assert_eq!(
                        parsed[LOG_RECORD_STREAM_MEMBER].as_str(),
                        Some(log_type),
                        "case {case:?}: expected {log_type} under {LOG_RECORD_STREAM_MEMBER}, got \
                         {record:?}"
                    );
                    assert_eq!(
                        parsed[LOG_RECORD_TIME_MEMBER].as_str(),
                        Some("2026-12-31T23:59:59Z"),
                        "case {case:?}: expected the instant the line was read off the container \
                         under {LOG_RECORD_TIME_MEMBER}, got {record:?}"
                    );
                }
            }
        }
    }
}
