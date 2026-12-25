// SPDX-License-Identifier: CC0-1.0

//! WHAT a Spark session's driver writes as it comes up: the Apache Spark framework's OWN
//! logging, record by record.
//!
//! A session's driver IS an Apache Spark driver — `GetSession` reports the engine version it
//! runs ("the engine version used by the session (for example, PySpark engine version 3)") —
//! and what a Spark driver writes on its console as it starts is the framework's log4j
//! logging: one record per line, stamped, levelled, and NAMED WITH THE LOGGER that emitted it,
//! every one of those loggers being a class of Spark's own `org.apache.spark` package. So a
//! client that monitors a session the documented way — tail the driver's streams in the log
//! group the session's monitoring configuration names and key on the engine's own logger
//! output to follow its progress — reads records naming those loggers, and a dashboard, metric
//! filter or alarm keyed on one matches. Service-authored prose naming no logger matches
//! nothing, whatever it says.
//!
//! The log CONTENT is not a modelled shape, so the FORM here is the framework's: an
//! `<instant> <LEVEL> <logger>: <message>` record ([`spark_log_record`]) with the logger spelled
//! in full, which is what a reader keys on.
//!
//! # What each record STATES
//!
//! Every record is read off the session's own stored record, so each one states something that
//! really happened to this session, in the words and under the logger of the Spark component it
//! happened in ([`driver_start_records`]):
//!
//! * the release the driver runs ([`spark_release`] of the engine version the session's
//!   workgroup had selected) and the application it was submitted as — the session itself, in
//!   the workgroup it runs in — both of which Spark's context logs;
//! * each executor the start provisioned, with the type it runs as and the data processing units
//!   it runs on, under the driver endpoint that registers one, and the scheduler's readiness to
//!   schedule once they are registered;
//! * the concurrency the session's engine configuration gave it, under the component that
//!   manages how many executors run;
//! * the warehouse path — the session's working directory, where its output is written — under
//!   the shared state that resolves one;
//! * the session itself having been created, naming the notebook it serves where it serves one.
//!
//! Nothing is composed for a value the session does not hold: a session whose workgroup selected
//! no engine version, that resolved no working directory or that serves no notebook writes no
//! record about it. What a CALCULATION submitted into the session writes is the CELL's own
//! output and is neither stamped, levelled nor attributed to a logger by this service
//! ([`crate::state::session_logs`] delivers those lines as the cell wrote them).

use std::time::SystemTime;

use super::session_logs::instant;
use super::SessionRecord;

/// The package every logger of the Apache Spark framework is named under, which is what a
/// reader of a driver's log keys the engine's own records on.
pub const SPARK_LOGGER_PACKAGE: &str = "org.apache.spark";

/// The context of one Spark application: the component that logs the release the driver runs
/// and the application it was submitted as.
const SPARK_CONTEXT_LOGGER: &str = "org.apache.spark.SparkContext";

/// The driver endpoint of the scheduler backend: the component an executor registers WITH, and
/// so the one whose logger carries a registration.
const DRIVER_ENDPOINT_LOGGER: &str =
    "org.apache.spark.scheduler.cluster.CoarseGrainedSchedulerBackend$DriverEndpoint";

/// The scheduler backend itself, whose logger carries its readiness to schedule work.
const SCHEDULER_BACKEND_LOGGER: &str =
    "org.apache.spark.scheduler.cluster.CoarseGrainedSchedulerBackend";

/// The component that manages how many executors an application runs on, whose logger carries
/// the bound it runs them under.
const EXECUTOR_ALLOCATION_LOGGER: &str = "org.apache.spark.ExecutorAllocationManager";

/// The state a Spark session shares across its queries, whose logger carries the warehouse path
/// it resolved.
const SHARED_STATE_LOGGER: &str = "org.apache.spark.sql.internal.SharedState";

/// The entry point a Spark session is created from for an interactive driver, whose logger
/// carries the session having been created.
const SESSION_ENTRY_LOGGER: &str = "org.apache.spark.repl.Main";

/// The severity the driver's start-up records carry: a session coming up is informational,
/// which is everything the driver states about itself here.
pub const SPARK_LOG_LEVEL_INFO: &str = "INFO";

/// One record of the framework's log as the driver writes it on its console:
/// `<instant> <LEVEL> <logger>: <message>`.
///
/// The logger is spelled in full, so a reader tells WHICH component of the engine wrote the
/// record and can key on the engine's package ([`SPARK_LOGGER_PACKAGE`]) to separate the
/// framework's own output from anything else a stream carries.
#[must_use]
pub fn spark_log_record(at: SystemTime, level: &str, logger: &str, message: &str) -> String {
    format!("{} {level} {logger}: {message}", instant(at))
}

/// The Apache Spark RELEASE a selected engine version names, or `None` for a version naming
/// none.
///
/// Athena's Spark engine versions are named `<family> version <release>`
/// ([`crate::state::APACHE_SPARK_ENGINE_VERSION`],
/// [`crate::state::PYSPARK_ENGINE_VERSION`]), so the release is the version's last word where
/// that word is a dotted number — and a name ending in anything else names no release to report,
/// rather than one being invented for it.
#[must_use]
pub fn spark_release(engine_version: &str) -> Option<&str> {
    let named = engine_version.split_whitespace().next_back()?;
    let numeric = named.starts_with(|first: char| first.is_ascii_digit())
        && named
            .chars()
            .all(|held| held.is_ascii_digit() || held == '.');
    numeric.then_some(named)
}

/// What the driver of `session` writes on each console stream as the session COMES UP at `at`,
/// as `(standard output, standard error)` lines.
///
/// The framework's own records go on the driver's standard ERROR, where Spark's console
/// appender writes, each one named with the logger of the component it happened in and stamped
/// and levelled as a log4j record is (see this module's header for what each record states and
/// where its values are read from). The line a client reads the session's readiness from is the
/// driver's own print rather than a record of the engine's, so it stands on the standard OUTPUT
/// stream as the driver printed it.
#[must_use]
pub fn driver_start_records(
    session: &SessionRecord,
    at: SystemTime,
) -> (Vec<String>, Vec<String>) {
    let engine_version = session.engine_version.as_deref().unwrap_or_default().trim();
    // (the logger that emitted the record, what it states)
    let mut logged: Vec<(&str, String)> = Vec::new();
    if let Some(release) = spark_release(engine_version) {
        logged.push((
            SPARK_CONTEXT_LOGGER,
            format!("Running Spark version {release}"),
        ));
    }
    logged.push((
        SPARK_CONTEXT_LOGGER,
        format!(
            "Submitted application: {} in workgroup {}",
            session.id, session.work_group
        ),
    ));
    for executor in &session.executors {
        logged.push((
            DRIVER_ENDPOINT_LOGGER,
            format!(
                "Registered executor {} ({}) with {} DPU",
                executor.id, executor.executor_type, executor.size_dpus
            ),
        ));
    }
    if !session.executors.is_empty() {
        logged.push((
            SCHEDULER_BACKEND_LOGGER,
            "SchedulerBackend is ready for scheduling".to_string(),
        ));
    }
    if let Some(engine_configuration) = session.engine_configuration.as_ref() {
        if let Some(concurrent) = engine_configuration.max_concurrent_dpus {
            logged.push((
                EXECUTOR_ALLOCATION_LOGGER,
                format!("Running on at most {concurrent} concurrent DPU"),
            ));
        }
        if let Some(executor_size) = engine_configuration.default_executor_dpu_size {
            logged.push((
                EXECUTOR_ALLOCATION_LOGGER,
                format!("Each executor runs on {executor_size} DPU"),
            ));
        }
    }
    if let Some(working_directory) = session.configuration.working_directory.as_deref() {
        logged.push((
            SHARED_STATE_LOGGER,
            format!("Warehouse path is '{working_directory}'."),
        ));
    }
    logged.push((
        SESSION_ENTRY_LOGGER,
        match session.notebook_id.as_deref() {
            Some(notebook_id) => format!("Created Spark session for notebook {notebook_id}"),
            None => "Created Spark session".to_string(),
        },
    ));
    let stderr = logged
        .into_iter()
        .map(|(logger, message)| spark_log_record(at, SPARK_LOG_LEVEL_INFO, logger, &message))
        .collect();
    let ready = if engine_version.is_empty() {
        format!("Spark session {} is ready", session.id)
    } else {
        format!(
            "Spark session {} is ready, running {engine_version}",
            session.id
        )
    };
    (vec![ready], stderr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::EngineConfiguration;
    use crate::state::{APACHE_SPARK_ENGINE_VERSION, PYSPARK_ENGINE_VERSION};

    /// The instant the records below are stamped with: 2026-12-31T23:59:59Z.
    fn came_up() -> SystemTime {
        SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_798_761_599)
    }

    /// A session of `work_group` on `engine_version`, with the rest of a row's facts set by the
    /// row itself.
    fn session_on(
        work_group: &str,
        session_id: &str,
        engine_version: Option<&str>,
    ) -> SessionRecord {
        let mut record = SessionRecord::started(
            session_id.to_string(),
            work_group.to_string(),
            None,
            SystemTime::UNIX_EPOCH,
        );
        record.engine_version = engine_version.map(str::to_string);
        record
    }

    /// One row of [`a_driver_logs_the_engines_own_records_as_it_comes_up`].
    struct StartRow {
        /// What this row is, named in every assertion it makes.
        case: &'static str,
        /// The engine version the session's workgroup had selected, where it selected one.
        engine_version: Option<&'static str>,
        /// The notebook the session serves, for a notebook session.
        notebook_id: Option<&'static str>,
        /// The working directory the session resolved, where it resolved one.
        working_directory: Option<&'static str>,
        /// The concurrency the session's engine configuration gave it, where it carried one.
        max_concurrent_dpus: Option<i32>,
        /// Every value the records have to name, beside the session and its workgroup.
        named: &'static [&'static str],
    }

    /// RULE: the records a session's driver writes as it comes up are the Apache Spark
    /// framework's own logging — each one stamped, levelled and named with the
    /// `org.apache.spark` logger of the component it happened in — stating the session's own
    /// facts, and nothing about a fact the session does not hold.
    #[test]
    fn a_driver_logs_the_engines_own_records_as_it_comes_up() {
        // The rows differ along what the rule generalises over: the engine version selected
        // (both of Athena's Spark lines, and none), whether the session serves a notebook,
        // whether it resolved a working directory and whether its engine configuration bounded
        // its concurrency.
        let rows: &[StartRow] = &[
            StartRow {
                case: "a programmatic session on the Apache Spark line",
                engine_version: Some(APACHE_SPARK_ENGINE_VERSION),
                notebook_id: None,
                working_directory: None,
                max_concurrent_dpus: None,
                named: &["Running Spark version 3.5"],
            },
            StartRow {
                case: "a notebook session on the PySpark line, bounded and with a warehouse",
                engine_version: Some(PYSPARK_ENGINE_VERSION),
                notebook_id: Some("1234abcd-1111-2222-3333-444455556666"),
                working_directory: Some("s3://athena-results/sessions/"),
                max_concurrent_dpus: Some(4),
                named: &[
                    "Running Spark version 3",
                    "1234abcd-1111-2222-3333-444455556666",
                    "s3://athena-results/sessions/",
                    "4 concurrent DPU",
                ],
            },
            StartRow {
                case: "a session whose workgroup selected no engine version",
                engine_version: None,
                notebook_id: None,
                working_directory: None,
                max_concurrent_dpus: None,
                named: &[],
            },
            StartRow {
                case: "a session whose workgroup selected a version naming no release",
                engine_version: Some("Apache Spark"),
                notebook_id: None,
                working_directory: Some("s3://athena-results/no-release/"),
                max_concurrent_dpus: None,
                named: &["s3://athena-results/no-release/"],
            },
        ];
        for row in rows {
            let case = row.case;
            let mut session = session_on("spark", "s-0123456789abcdef", row.engine_version);
            session.notebook_id = row.notebook_id.map(str::to_string);
            session.configuration.working_directory = row.working_directory.map(str::to_string);
            if let Some(concurrent) = row.max_concurrent_dpus {
                session.engine_configuration = Some(EngineConfiguration {
                    max_concurrent_dpus: Some(concurrent),
                    ..EngineConfiguration::default()
                });
            }
            let (stdout, stderr) = driver_start_records(&session, came_up());
            assert!(
                !stdout.is_empty() && !stderr.is_empty(),
                "case {case:?}: expected both console streams to carry a line, got {stdout:?} \
                 and {stderr:?}"
            );
            // Every record of the engine's is a log4j record: stamped with the instant it
            // reports, levelled, and named with the logger that wrote it.
            for line in &stderr {
                let stamped = format!("2026-12-31T23:59:59Z {SPARK_LOG_LEVEL_INFO} ");
                let logger = line
                    .strip_prefix(&stamped)
                    .and_then(|rest| rest.split_once(": "))
                    .map(|(logger, _)| logger)
                    .unwrap_or_default();
                assert!(
                    logger.starts_with(&format!("{SPARK_LOGGER_PACKAGE}.")),
                    "case {case:?}: expected a record stamped, levelled and named with an \
                     {SPARK_LOGGER_PACKAGE} logger, got {line:?}"
                );
            }
            let whole = format!("{}\n{}", stdout.join("\n"), stderr.join("\n"));
            // The session's own facts are what the records state.
            let coordinator = session
                .executors
                .first()
                .map(|executor| executor.id.clone())
                .unwrap_or_default();
            for stated in row
                .named
                .iter()
                .copied()
                .chain([session.id.as_str(), session.work_group.as_str(), &coordinator])
            {
                assert!(
                    whole.contains(stated),
                    "case {case:?}: expected {stated:?} stated, got {whole:?}"
                );
            }
            // And nothing is stated about a fact the session does not hold.
            if row.notebook_id.is_none() {
                assert!(
                    !whole.contains("notebook"),
                    "case {case:?}: a session serving no notebook states none, got {whole:?}"
                );
            }
            if row.working_directory.is_none() {
                assert!(
                    !whole.contains("Warehouse path"),
                    "case {case:?}: a session with no working directory resolved states no \
                     warehouse path, got {whole:?}"
                );
            }
            if row.max_concurrent_dpus.is_none() {
                assert!(
                    !whole.contains("concurrent DPU"),
                    "case {case:?}: a session whose configuration bounded nothing states no \
                     bound, got {whole:?}"
                );
            }
            if row.engine_version.is_none() {
                assert!(
                    !whole.contains("Running Spark version"),
                    "case {case:?}: a session on no engine version states no release, got \
                     {whole:?}"
                );
            }
        }
    }

    /// RULE: the release a record names is the one the selected engine version names, and a
    /// version naming no release has none reported for it.
    #[test]
    fn the_release_is_the_one_the_engine_version_names() {
        // (case, the engine version, the release it names)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "Athena's Apache Spark line",
                APACHE_SPARK_ENGINE_VERSION,
                Some("3.5"),
            ),
            ("Athena's PySpark line", PYSPARK_ENGINE_VERSION, Some("3")),
            ("a three-part release", "Apache Spark version 3.5.1", Some("3.5.1")),
            ("a family naming no release", "Apache Spark", None),
            ("a version whose last word is not a number", "version Auto", None),
            ("nothing selected at all", "", None),
            ("a release with a suffix", "Apache Spark version 3.5-amzn", None),
        ];
        for (case, engine_version, expected) in rows {
            let actual = spark_release(engine_version);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the release {expected:?} of {engine_version:?}, got \
                 {actual:?}"
            );
        }
    }
}
