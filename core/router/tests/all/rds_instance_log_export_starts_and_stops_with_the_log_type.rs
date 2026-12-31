// SPDX-License-Identifier: CC0-1.0

//! A DB INSTANCE's engine log export, turned on and off under a live client.
//!
//! RULE under test: **the engine behind a DB instance's endpoint writes a log line for every
//! statement it runs while that instance's parameter group turns statement logging on
//! (`log_statement`, whose published values are `none`, `ddl`, `mod` and `all`), and each such
//! line is an INGESTION into the CloudWatch Logs group Amazon RDS publishes for the instance
//! and the log type — `/aws/rds/instance/<DBInstanceIdentifier>/<log type>`, in a stream named
//! after the instance — exactly while that log type is among the instance's enabled exports.
//! `ModifyDBInstance`'s `CloudwatchLogsExportConfiguration` is what moves that list, so a type
//! it enables starts delivery, a type it disables stops it, and enabling it again resumes
//! delivery.**
//!
//! Only a cross-service suite can pin this: the lines are written by the ENGINE behind the
//! instance's published endpoint (Amazon RDS) and read back through CloudWatch Logs' own
//! reader, over ONE engine assembled the way `core/router/src/lib.rs` mounts them. The
//! statements are driven over the PostgreSQL protocol itself, so what makes the engine write
//! is what a stock driver sends; the wire client, the group reader and the boot stack are the
//! sibling suite `rds_engine_log_export_to_cloudwatch_logs`'s, reused rather than copied —
//! that suite pins a CLUSTER whose export was asked for at CREATE time, and what only this
//! suite reaches is an INSTANCE whose export is moved afterwards, under a session.
//!
//! The rows span what the rule generalises over: the CLASS of statement the engine logs under
//! `log_statement=all` (a read, a data-definition statement, a statement that changes data,
//! and one the engine refuses), each read back out of the one group. The export is then driven
//! through all three phases — enabled, disabled, enabled again — so what makes the delivery
//! observable is the boundary itself rather than any one line.
//!
//! The parameter value is written in UPPER CASE (`ALL`) deliberately: Amazon RDS matches a
//! parameter's allowed values without case and stores the casing the request sent, and the
//! engine behind the endpoint reads the value the same way — so the group below fills while
//! `DescribeDBParameters` echoes `ALL` back verbatim.
//!
//! The second suite here follows the SAME estate through the rest of what a client that uses
//! this export as its only view of the engine's log drives: the absence after the type is
//! disabled read the way such a client reads it — a search for the marker of each statement
//! AND the newest instant the group's streams report — and then the teardown, where the
//! instance's delete reaches `DBInstanceNotFound`, releases the DB parameter group it carried,
//! and leaves the log group for the client's own `DeleteLogGroup`.

use std::sync::Arc;
use std::time::Instant;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{element, opt_element};
use super::rds_cluster_lifecycle_calls::{rds, served, DEADLINE, LOOK};
use super::rds_engine_log_export_to_cloudwatch_logs::{
    filtered_events, logs, Session, BOOT_STACK_SIZE, DATABASE, MASTER_PASSWORD, MASTER_USER,
    POSTGRESQL_LOG_TYPE,
};

/// The instance every phase below runs on, and the parameter group it carries.
const INSTANCE: &str = "emu-instance-log-export";
const PARAMETER_GROUP: &str = "emu-instance-log-export-pg";

/// The DB instance class the instance is provisioned with
/// (`smithy_query(query="doc", shape="CreateDBInstanceMessage", member="DBInstanceClass")`).
const CLASS: &str = "db.t3.micro";

/// The engine the instance runs: RDS for PostgreSQL, whose server log is the `postgresql`
/// export type.
const ENGINE: &str = "postgres";

/// The release the instance runs, and the parameter group family that release carries
/// (`DescribeDBEngineVersions` publishes the pair for this engine). Amazon RDS publishes
/// `rds.force_ssl`'s default as 1 for the PostgreSQL 15 and later release lines and 0 before
/// them, so an instance of this line admits the PLAINTEXT session the shared client opens —
/// the in-band TLS upgrade is the subject of the RDS crate's own endpoint suites, not of this
/// one.
const ENGINE_VERSION: &str = "14.13";
const PARAMETER_GROUP_FAMILY: &str = "postgres14";

/// `log_statement`, and the value this suite sets it to: "`all`" logs every statement, written
/// in the casing a client may send it in.
const STATEMENT_LOGGING: &str = "log_statement";
const LOG_EVERY_STATEMENT: &str = "ALL";

/// One statement the engine runs while the export is on, and the marker its log line carries.
struct Row {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The statement the client sends.
    statement: &'static str,
    /// The text its log line must carry: the statement's own marker, which the `statement:`
    /// line the server writes under `log_statement` repeats.
    marker: &'static str,
    /// Whether the engine SERVES the statement; a refused one is logged too, as the `ERROR`
    /// line carrying the sentence the client was told.
    served: bool,
}

/// The statements, spanning the classes `log_statement=all` covers, after the one line the
/// engine writes whatever its statement logging says.
const ROWS: &[Row] = &[
    Row {
        case: "a message the engine itself raised",
        statement: "DO $$ BEGIN RAISE LOG 'emu-marker-raised'; END $$",
        marker: "emu-marker-raised",
        served: true,
    },
    Row {
        case: "a read",
        statement: "SELECT 'emu-marker-read' AS marker",
        marker: "emu-marker-read",
        served: true,
    },
    Row {
        case: "a data-definition statement",
        statement: "CREATE TABLE emu_marker_ddl (id int, marker text)",
        marker: "emu_marker_ddl",
        served: true,
    },
    Row {
        case: "a statement that changes data",
        statement: "INSERT INTO emu_marker_ddl (id, marker) VALUES (7, 'emu-marker-write')",
        marker: "emu-marker-write",
        served: true,
    },
    Row {
        case: "a statement the engine refuses",
        statement: "SELECT * FROM emu_marker_missing_relation",
        marker: "emu_marker_missing_relation",
        served: false,
    },
];

/// The marker of the statement run while the export is OFF, which nothing may deliver.
const MARKER_WHILE_DISABLED: &str = "emu-marker-while-disabled";

/// The marker of the statement run after the export is enabled AGAIN, whose arrival is what
/// makes the absence of the one above an answer rather than a wait.
const MARKER_AFTER_RE_ENABLING: &str = "emu-marker-after-re-enabling";

/// The group the instance's PostgreSQL log is exported to.
fn log_group() -> String {
    format!("/aws/rds/instance/{INSTANCE}/{POSTGRESQL_LOG_TYPE}")
}

/// How long a read waits for a line the engine wrote to reach the group. Generous — the
/// delivery is made by the statement itself, so this is far longer than anything here takes,
/// and nothing below asserts on elapsed time.
const MARKER_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// Create the parameter group with statement logging on, over the family the instance's
/// release belongs to, and assert the group reports the value the request set.
async fn group_logging_every_statement(router: &MultiServiceRouter, case: &str) {
    served(
        router,
        case,
        "CreateDBParameterGroup",
        &[
            ("DBParameterGroupName", PARAMETER_GROUP),
            ("DBParameterGroupFamily", PARAMETER_GROUP_FAMILY),
            ("Description", "every statement is logged"),
        ],
    )
    .await;
    served(
        router,
        case,
        "ModifyDBParameterGroup",
        &[
            ("DBParameterGroupName", PARAMETER_GROUP),
            ("Parameters.member.1.ParameterName", STATEMENT_LOGGING),
            ("Parameters.member.1.ParameterValue", LOG_EVERY_STATEMENT),
            ("Parameters.member.1.ApplyMethod", "immediate"),
        ],
    )
    .await;
    // The group reports the value as the request SPELLED it: the allowed values are matched
    // without case, and the casing stored is the caller's.
    let described = served(
        router,
        case,
        "DescribeDBParameters",
        &[("DBParameterGroupName", PARAMETER_GROUP)],
    )
    .await;
    let logged = parameter_value(&described, STATEMENT_LOGGING);
    assert_eq!(
        logged.as_deref(),
        Some(LOG_EVERY_STATEMENT),
        "case {case:?}: the group must report the value the request set, verbatim: {described}"
    );
}

/// The `ParameterValue` the report carries for the parameter `named`, read off the `<Parameter>`
/// entry that carries BOTH halves so a report ordered differently cannot misalign them.
fn parameter_value(xml: &str, named: &str) -> Option<String> {
    super::query_wire::blocks_of(xml, "Parameter")
        .into_iter()
        .find(|entry| opt_element(entry, "ParameterName").as_deref() == Some(named))
        .and_then(|entry| opt_element(entry, "ParameterValue"))
}

/// Create the instance with that parameter group, poll it to `available`, and answer the
/// address and port it published.
async fn available_instance(router: &MultiServiceRouter, case: &str) -> (String, u16) {
    served(
        router,
        case,
        "CreateDBInstance",
        &[
            ("DBInstanceIdentifier", INSTANCE),
            ("Engine", ENGINE),
            ("EngineVersion", ENGINE_VERSION),
            ("DBInstanceClass", CLASS),
            ("AllocatedStorage", "20"),
            ("MasterUsername", MASTER_USER),
            ("MasterUserPassword", MASTER_PASSWORD),
            ("DBName", DATABASE),
            ("DBParameterGroupName", PARAMETER_GROUP),
        ],
    )
    .await;
    let reported = poll_instance(router, case, |body| {
        opt_element(body, "DBInstanceStatus").as_deref() == Some("available")
    })
    .await;
    let address = element(&reported, "Address");
    let port: u16 = element(&reported, "Port").parse().unwrap_or_else(|error| {
        panic!("case {case:?}: the instance publishes a port a client dials: {error}")
    });
    (address, port)
}

/// Poll `DescribeDBInstances` until the instance's envelope satisfies `holds`, answering it.
async fn poll_instance(
    router: &MultiServiceRouter,
    case: &str,
    holds: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = rds(
            router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", INSTANCE)],
        )
        .await;
        if status == 200 && holds(&body) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the instance never reached the state this phase waits for, last \
             answer HTTP {status}: {body}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Move the instance's exported log types, and wait until it REPORTS the list this phase
/// expects AND is running again.
///
/// `ApplyImmediately` is what makes the modification apply at once, which takes the instance
/// through `modifying` before it settles back to `available` on its own. The engine behind the
/// published endpoint admits a login only while the instance is RUNNING — a PostgreSQL server
/// that is coming up refuses the startup — so each phase waits for the instance to report
/// itself available again rather than dialling into the span it is applying the change in.
async fn export_postgresql(router: &MultiServiceRouter, case: &str, enabled: bool) {
    let member = match enabled {
        true => "CloudwatchLogsExportConfiguration.EnableLogTypes.member.1",
        false => "CloudwatchLogsExportConfiguration.DisableLogTypes.member.1",
    };
    served(
        router,
        case,
        "ModifyDBInstance",
        &[
            ("DBInstanceIdentifier", INSTANCE),
            (member, POSTGRESQL_LOG_TYPE),
            ("ApplyImmediately", "true"),
        ],
    )
    .await;
    poll_instance(router, case, |body| {
        exports_of(body).contains(&POSTGRESQL_LOG_TYPE.to_string()) == enabled
            && opt_element(body, "DBInstanceStatus").as_deref() == Some("available")
    })
    .await;
}

/// The `EnabledCloudwatchLogsExports` entries one `DBInstance` envelope reports.
fn exports_of(xml: &str) -> Vec<String> {
    super::query_wire::block_of(xml, "EnabledCloudwatchLogsExports")
        .map(|block| {
            super::query_wire::members_of(block)
                .into_iter()
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Every message the instance's group holds, with the stream each was ingested into — and
/// NOTHING while CloudWatch Logs holds no such group at all.
///
/// "The group of an export appears once log data is published to it": a group nothing has been
/// delivered into does not exist, and a reader of it is answered the modelled not-found rather
/// than an empty page, so the two are read apart here.
async fn delivered(router: &MultiServiceRouter, case: &str) -> Vec<(String, String)> {
    if !holds_group(router, case).await {
        return Vec::new();
    }
    filtered_events(router, case, &log_group(), None).await
}

/// Whether CloudWatch Logs holds the instance's export group.
async fn holds_group(router: &MultiServiceRouter, case: &str) -> bool {
    let group = log_group();
    let answer = logs(
        router,
        "DescribeLogGroups",
        json!({ "logGroupNamePrefix": group }),
        case,
    )
    .await;
    answer["logGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .any(|held| held["logGroupName"].as_str() == Some(group.as_str()))
}

/// Wait until the group holds a line carrying `marker`, and answer every message it holds.
async fn poll_for(router: &MultiServiceRouter, case: &str, marker: &str) -> Vec<(String, String)> {
    let deadline = Instant::now() + MARKER_DEADLINE;
    loop {
        let events = delivered(router, case).await;
        if events.iter().any(|(_, message)| message.contains(marker)) {
            return events;
        }
        if Instant::now() >= deadline {
            // What the two services hold when the line did not arrive, each asserted on its
            // own so a failure names which half of the export is missing rather than only
            // that nothing came.
            let groups = logs(router, "DescribeLogGroups", json!({}), case).await;
            let held: Vec<String> = groups["logGroups"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|group| group["logGroupName"].as_str().map(str::to_string))
                .collect();
            let instance = served(
                router,
                case,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", INSTANCE)],
            )
            .await;
            let parameters = served(
                router,
                case,
                "DescribeDBParameters",
                &[("DBParameterGroupName", PARAMETER_GROUP)],
            )
            .await;
            assert_eq!(
                parameter_value(&parameters, STATEMENT_LOGGING).as_deref(),
                Some(LOG_EVERY_STATEMENT),
                "case {case:?}: the group must still carry the statement logging this suite set"
            );
            assert_eq!(
                exports_of(&instance),
                vec![POSTGRESQL_LOG_TYPE.to_string()],
                "case {case:?}: the instance must still report the enabled export"
            );
            assert!(
                held.contains(&log_group()),
                "case {case:?}: the engine's lines must create the group Amazon RDS publishes \
                 for this instance ({}), got the groups {held:?}",
                log_group()
            );
            // A BOUNDED summary of what the group holds: enough to say what was delivered
            // instead, without rendering a whole log.
            let summary: Vec<String> = events
                .iter()
                .take(3)
                .map(|(stream, message)| {
                    format!("{stream}: {}", message.chars().take(200).collect::<String>())
                })
                .collect();
            assert_eq!(
                summary,
                Vec::<String>::new(),
                "case {case:?}: the group holds {} line(s), none carrying {marker:?}",
                events.len()
            );
            panic!(
                "case {case:?}: the engine's log line carrying {marker:?} must reach {}, got \
                 {events:?}",
                log_group()
            );
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// The statements run while the export is OFF, spanning the same classes `log_statement=all`
/// covers: what the group does NOT take while the type is off is bounded by the statement's
/// class no more than what it takes while the type is on.
const WHILE_DISABLED_ROWS: &[Row] = &[
    Row {
        case: "a read run while the export is off",
        statement: "SELECT 'emu-marker-off-read' AS marker",
        marker: "emu-marker-off-read",
        served: true,
    },
    Row {
        case: "a message the engine raised while the export is off",
        statement: "DO $$ BEGIN RAISE LOG 'emu-marker-off-raised'; END $$",
        marker: "emu-marker-off-raised",
        served: true,
    },
    Row {
        case: "a data-definition statement run while the export is off",
        statement: "CREATE TABLE emu_marker_off_ddl (id int)",
        marker: "emu_marker_off_ddl",
        served: true,
    },
    Row {
        case: "a statement the engine refuses while the export is off",
        statement: "SELECT * FROM emu_marker_off_absent_relation",
        marker: "emu_marker_off_absent_relation",
        served: false,
    },
];

/// The marker delivered BEFORE the type is disabled, which is what sets the instant the reads
/// below watch for movement.
const MARKER_BEFORE_THE_BOUNDARY: &str = "emu-marker-before-the-boundary";

/// The marker delivered after the type is enabled again, whose arrival makes the absence of
/// every row above an answer rather than a wait.
const MARKER_PAST_THE_BOUNDARY: &str = "emu-marker-past-the-boundary";

/// How many times the group is read while the type is off. The absence is read again and again
/// rather than once, so a delivery this service makes later than the statement that caused it
/// is still seen; nothing asserts how long the reads took or how many there were.
const ABSENCE_READS: usize = 8;

/// The `awsQueryError` code a DB parameter group's delete is refused with while a DB instance
/// still carries it — `DeleteDBParameterGroup`'s "Can't be associated with any DB instances" —
/// and the one a read of a group that has been deleted is refused with.
const PARAMETER_GROUP_IN_USE: &str = "InvalidDBParameterGroupState";
const PARAMETER_GROUP_NOT_FOUND: &str = "DBParameterGroupNotFound";

/// The `awsQueryError` code a read of a DB instance that has been deleted is refused with.
const INSTANCE_NOT_FOUND: &str = "DBInstanceNotFound";

/// The events the instance's group holds for one marker, SEARCHED for the way a client looks
/// for a line it caused: the marker as a quoted string, the form
/// `FilterLogEvents$filterPattern` matches a single term with. Empty while the group holds no
/// such line — and empty for a group CloudWatch Logs does not hold at all, which is the group
/// of an export nothing has been delivered into.
async fn searched(
    router: &MultiServiceRouter,
    case: &str,
    marker: &str,
) -> Vec<(String, String)> {
    if !holds_group(router, case).await {
        return Vec::new();
    }
    filtered_events(router, case, &log_group(), Some(&format!("\"{marker}\""))).await
}

/// The newest `lastEventTimestamp` across the streams of the instance's group — what a client
/// watching the group for movement reads — or `None` while CloudWatch Logs holds no such group
/// or no stream of it has taken an event.
async fn newest_event_instant(router: &MultiServiceRouter, case: &str) -> Option<i64> {
    if !holds_group(router, case).await {
        return None;
    }
    let answered = logs(
        router,
        "DescribeLogStreams",
        json!({ "logGroupName": log_group() }),
        case,
    )
    .await;
    answered["logStreams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|stream| stream["lastEventTimestamp"].as_i64())
        .max()
}

/// Make the call again and again until it is SERVED, asserting every refusal in between is the
/// one state fault `refused_with` names — the loop a client teardown writes around a delete
/// that the resource it waits on releases.
async fn served_once_released(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
    refused_with: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = rds(router, action, members).await;
        if status == 200 {
            return;
        }
        assert!(
            body.contains(refused_with),
            "case {case:?}: while {action} is refused it must be refused {refused_with}, got \
             HTTP {status} with {body}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {action} must be accepted once what held it is gone, last answer \
             HTTP {status}: {body}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// A DB instance whose export was turned OFF delivers nothing the engine writes from then on —
/// neither a new event nor a newer instant on any stream of its group — and the estate a client
/// built around it tears down: the instance's delete reaches the modelled `DBInstanceNotFound`,
/// which releases the DB parameter group it carried, and the log group the export created
/// outlives the instance until its own delete removes it.
///
/// This is the whole second half of what a client that uses the export as its only view of the
/// engine's log drives: the sibling test above pins the delivery boundary from the group's
/// EVENTS, and what only this one reaches is the instant a watcher of the streams reads, the
/// orderly end of the session, and the teardown each of those clients finishes with.
#[test]
fn a_disabled_export_moves_no_stream_and_the_estate_a_client_built_tears_down() {
    std::thread::Builder::new()
        .name("rds-instance-log-export-boundary".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");
            crate::sized_thread::driving(&runtime, async {
                const CASE: &str = "an instance whose export is turned off under a session";
                group_logging_every_statement(&router, CASE).await;
                let (address, port) = available_instance(&router, CASE).await;
                export_postgresql(&router, CASE, true).await;
                let mut session = Session::open(CASE, &address, port).await;

                // One line delivered while the type is ON: it creates the group and sets the
                // instant the reads below watch.
                session
                    .query(
                        CASE,
                        &format!("SELECT '{MARKER_BEFORE_THE_BOUNDARY}' AS marker"),
                    )
                    .await
                    .unwrap_or_else(|refusal| {
                        panic!("case {CASE:?}: the engine serves the statement, got {refusal:?}")
                    });
                poll_for(&router, CASE, MARKER_BEFORE_THE_BOUNDARY).await;
                // The read a client searching the group for its own marker makes: the term as
                // a quoted string, which is what `FilterLogEvents$filterPattern` matches one
                // term with.
                let matched = searched(&router, CASE, MARKER_BEFORE_THE_BOUNDARY).await;
                assert!(
                    matched
                        .iter()
                        .any(|(_, message)| message.contains(MARKER_BEFORE_THE_BOUNDARY)),
                    "case {CASE:?}: the delivered line must be found by a search for its own \
                     marker, got {matched:?}"
                );
                let before = newest_event_instant(&router, CASE).await.unwrap_or_else(|| {
                    panic!(
                        "case {CASE:?}: a delivered line sets the instant its stream reports as \
                         its last event"
                    )
                });

                // The type is turned off, and the same session goes on running statements of
                // every class the engine logs.
                export_postgresql(&router, CASE, false).await;
                for row in WHILE_DISABLED_ROWS {
                    let answer = session.query(row.case, row.statement).await;
                    assert_eq!(
                        answer.is_ok(),
                        row.served,
                        "case {:?}: the engine must {} this statement whatever the export \
                         carries, got {answer:?}",
                        row.case,
                        match row.served {
                            true => "serve",
                            false => "refuse",
                        }
                    );
                }

                // Read after read: no line of those statements is in the group, and no stream of
                // it reports a newer event than the one delivered before the boundary.
                for read in 1..=ABSENCE_READS {
                    let events = delivered(&router, CASE).await;
                    for row in WHILE_DISABLED_ROWS {
                        assert!(
                            !events
                                .iter()
                                .any(|(_, message)| message.contains(row.marker)),
                            "case {:?}: a statement run while the export is off delivers \
                             nothing, got {events:?} on read {read}",
                            row.case
                        );
                    }
                    for row in WHILE_DISABLED_ROWS {
                        let matched = searched(&router, CASE, row.marker).await;
                        assert!(
                            matched.is_empty(),
                            "case {:?}: a search for the marker of a statement run while the \
                             export is off finds nothing, got {matched:?} on read {read}",
                            row.case
                        );
                    }
                    let newest = newest_event_instant(&router, CASE).await;
                    assert_eq!(
                        newest,
                        Some(before),
                        "case {CASE:?}: expected the group's newest event instant to stay \
                         {before} while the type is off, got {newest:?} on read {read}"
                    );
                    tokio::time::sleep(LOOK).await;
                }

                // Enabled again: delivery resumes, which is what makes the absence above an
                // answer, and the instant a watcher reads moves on with it.
                export_postgresql(&router, CASE, true).await;
                session
                    .query(CASE, &format!("SELECT '{MARKER_PAST_THE_BOUNDARY}' AS marker"))
                    .await
                    .unwrap_or_else(|refusal| {
                        panic!("case {CASE:?}: the engine serves the statement, got {refusal:?}")
                    });
                poll_for(&router, CASE, MARKER_PAST_THE_BOUNDARY).await;
                let after = newest_event_instant(&router, CASE).await;
                assert!(
                    after.is_some_and(|instant| instant >= before),
                    "case {CASE:?}: expected the group's newest event instant to move on from \
                     {before} once delivery resumed, got {after:?}"
                );

                // The orderly end of the session, as a driver's own close drives it: the
                // transaction it had open is ended and the client terminates, and the server
                // answers each in turn and closes the connection.
                for statement in ["BEGIN", "SELECT 'emu-marker-in-transaction' AS marker", "ROLLBACK"] {
                    session.query(CASE, statement).await.unwrap_or_else(|refusal| {
                        panic!(
                            "case {CASE:?}: the server answers {statement:?} of the transaction \
                             a closing client ends, got {refusal:?}"
                        )
                    });
                }
                session.terminate(CASE).await;

                // The teardown. The delete is accepted at once and the instance leaves the
                // store when the removal the clock owes falls due, so a client polls for it to
                // be gone.
                served(
                    &router,
                    CASE,
                    "DeleteDBInstance",
                    &[
                        ("DBInstanceIdentifier", INSTANCE),
                        ("SkipFinalSnapshot", "true"),
                        ("DeleteAutomatedBackups", "true"),
                    ],
                )
                .await;
                let deadline = Instant::now() + DEADLINE;
                loop {
                    let (status, body) = rds(
                        &router,
                        "DescribeDBInstances",
                        &[("DBInstanceIdentifier", INSTANCE)],
                    )
                    .await;
                    if status != 200 {
                        assert!(
                            body.contains(INSTANCE_NOT_FOUND),
                            "case {CASE:?}: the deleted instance must be answered \
                             {INSTANCE_NOT_FOUND}, got HTTP {status} with {body}"
                        );
                        break;
                    }
                    assert!(
                        Instant::now() < deadline,
                        "case {CASE:?}: the deleted instance must disappear from \
                         DescribeDBInstances, last answer {body}"
                    );
                    tokio::time::sleep(LOOK).await;
                }

                // And the parameter group the instance carried is released by that removal: the
                // delete a client retries while it is refused for the group being in use is
                // accepted, and every refusal in between is that one state fault.
                served_once_released(
                    &router,
                    CASE,
                    "DeleteDBParameterGroup",
                    &[("DBParameterGroupName", PARAMETER_GROUP)],
                    PARAMETER_GROUP_IN_USE,
                )
                .await;
                let (status, body) = rds(
                    &router,
                    "DescribeDBParameters",
                    &[("DBParameterGroupName", PARAMETER_GROUP)],
                )
                .await;
                assert!(
                    status != 200 && body.contains(PARAMETER_GROUP_NOT_FOUND),
                    "case {CASE:?}: the deleted parameter group must be answered \
                     {PARAMETER_GROUP_NOT_FOUND}, got HTTP {status} with {body}"
                );

                // The log group of the export is CloudWatch Logs' own resource: it outlived the
                // instance, and it is the client's own delete that removes it.
                assert!(
                    holds_group(&router, CASE).await,
                    "case {CASE:?}: the export's log group outlives the instance whose log it \
                     took, got no group {}",
                    log_group()
                );
                logs(
                    &router,
                    "DeleteLogGroup",
                    json!({ "logGroupName": log_group() }),
                    CASE,
                )
                .await;
                assert!(
                    !holds_group(&router, CASE).await,
                    "case {CASE:?}: the deleted log group must be gone, got {} still held",
                    log_group()
                );
            });
        })
        .expect("a thread with the boot stack")
        .join()
        .expect("the suite thread");
}

/// The export starts when the log type is enabled, stops when it is disabled, and resumes when
/// it is enabled again — with every statement the engine ran in between carried as a line of
/// the instance's own log group.
#[test]
fn an_instances_engine_log_reaches_its_group_exactly_while_the_type_is_enabled() {
    std::thread::Builder::new()
        .name("rds-instance-log-export".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            // `enable_all`, which is what the emulator's own boot path builds: an instance
            // create opens the engine's listener through the core, and binding a socket needs
            // the runtime's I/O driver.
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");
            crate::sized_thread::driving(&runtime, async {
                const CASE: &str = "a postgres instance exporting its server log";
                group_logging_every_statement(&router, CASE).await;
                let (address, port) = available_instance(&router, CASE).await;

                // Nothing is delivered for an instance that has turned no log type on, which
                // is what makes the export observable at all: the group does not exist yet,
                // and a group CloudWatch Logs does not hold carries no event.
                let before = delivered(&router, CASE).await;
                assert!(
                    before.is_empty(),
                    "case {CASE:?}: an instance with no export configured delivers nothing, \
                     got {before:?}"
                );

                // The export is turned on, and from here on every statement the engine logs
                // is an ingestion into the instance's own group.
                export_postgresql(&router, CASE, true).await;
                let mut session = Session::open(CASE, &address, port).await;
                for row in ROWS {
                    let answer = session.query(row.case, row.statement).await;
                    assert_eq!(
                        answer.is_ok(),
                        row.served,
                        "case {:?}: the engine must {} this statement, got {answer:?}",
                        row.case,
                        match row.served {
                            true => "serve",
                            false => "refuse",
                        }
                    );
                    let events = poll_for(&router, row.case, row.marker).await;
                    // The group is the one Amazon RDS publishes for the instance, and the
                    // stream is named after the instance whose engine wrote the line.
                    for (stream, message) in
                        events.iter().filter(|(_, message)| message.contains(row.marker))
                    {
                        assert_eq!(
                            stream, INSTANCE,
                            "case {:?}: the line is streamed under the instance that wrote \
                             it, got {stream:?} for {message:?}",
                            row.case
                        );
                    }
                }

                // Disabled: the same session goes on running statements, and nothing they
                // make the engine write reaches the group any more.
                export_postgresql(&router, CASE, false).await;
                session
                    .query(
                        CASE,
                        &format!("SELECT '{MARKER_WHILE_DISABLED}' AS marker"),
                    )
                    .await
                    .unwrap_or_else(|refusal| {
                        panic!(
                            "case {CASE:?}: the engine serves a statement whatever the export \
                             carries, got {refusal:?}"
                        )
                    });

                // Enabled again: delivery resumes, and the line that arrives is the one run
                // AFTER the re-enabling. Its arrival is what makes the absence of the line
                // above an answer rather than a wait — the two were run in that order on one
                // session, so a delivered earlier line would be in the group by now.
                export_postgresql(&router, CASE, true).await;
                session
                    .query(
                        CASE,
                        &format!("SELECT '{MARKER_AFTER_RE_ENABLING}' AS marker"),
                    )
                    .await
                    .unwrap_or_else(|refusal| {
                        panic!("case {CASE:?}: the engine serves the statement, got {refusal:?}")
                    });
                let events = poll_for(&router, CASE, MARKER_AFTER_RE_ENABLING).await;
                assert!(
                    !events
                        .iter()
                        .any(|(_, message)| message.contains(MARKER_WHILE_DISABLED)),
                    "case {CASE:?}: a statement run while the export was disabled delivers \
                     nothing, got {events:?}"
                );
            });
        })
        .expect("a thread with the boot stack")
        .join()
        .expect("the suite thread");
}
