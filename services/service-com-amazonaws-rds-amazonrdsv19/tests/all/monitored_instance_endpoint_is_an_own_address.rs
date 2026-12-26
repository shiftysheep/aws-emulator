// SPDX-License-Identifier: CC0-1.0

//! WHERE a client that has to drive load against a MONITORED DB instance is told to reach it.
//!
//! RULE under test: a DB instance whose engine wire this emulator serves publishes, in
//! `Endpoint$Address` ("the DNS address of the DB instance"), the HOST of the listener that wire is
//! answered on — an address of this emulator's own, never a host in a zone Amazon Web Services
//! publishes its own endpoints in — and in `Endpoint$Port` ("the port that the database engine is
//! listening on") the port that listener was assigned, WHATEVER ELSE the create asked for: the
//! monitoring the instance is created with, the network it is placed on and the port it is
//! configured on decide what the instance RECORDS, not where its engine is ANSWERED. A client that
//! reads the published pair opens a session on it and runs statements.
//!
//! The rows differ along the request members a reader might expect to steer the published value and
//! that the sibling suites do not vary: `EnablePerformanceInsights` with its retention period — the
//! configuration a monitoring service's data source is created with, whose own load can be driven
//! ONLY through this endpoint — `PubliclyAccessible` in both states, and an explicitly requested
//! `Port`, against a contrast row that asks for none of them. Both wires this emulator speaks are
//! covered, the MySQL one through its MariaDB engine as well.
//!
//! The siblings this suite sits beside, and does not repeat:
//! [`crate::served_endpoint_authority_is_an_own_address`] states the rule over every RESOURCE KIND
//! this service serves a plane for, [`crate::served_private_instance_endpoint_names`] over the
//! placement of an instance in a DB subnet group, and
//! [`crate::db_instance_engine_endpoint`] over what a session on the endpoint is then held to.
//! Which PORT the pair carries is that last suite's subject: the core owns the port its listeners
//! are bound in, so what is asserted here is only that the PUBLISHED pair answers.

use crate::db_instance_engine_endpoint::{available_instance, wire_login, Wire, DATABASE};
use crate::db_instances::{call, emulator_with_engine, expect_ok, text};

/// One row: how an instance is created, and the wire its engine speaks.
struct Row {
    /// What this row is a case of.
    case: &'static str,
    /// The instance's identifier.
    identifier: &'static str,
    /// `Engine`.
    engine: &'static str,
    /// The wire a client opens a session on it with.
    wire: Wire,
    /// Everything the create carries beyond the identifier, the engine, the class, the storage
    /// and the master user — the members this suite varies.
    extra: Vec<(&'static str, String)>,
    /// What `PerformanceInsightsEnabled` has to report for the row, so each row is held to being
    /// the monitoring configuration it claims to be.
    performance_insights: bool,
}

/// `[("Name", "value".to_string()), ..]`, as a row holds the parameters it adds.
fn members(pairs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    pairs
        .iter()
        .map(|(name, value)| (*name, (*value).to_string()))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_monitored_instances_endpoint_is_an_own_address_a_client_opens_a_session_on() {
    let (router, engine) = emulator_with_engine();
    let rows = [
        Row {
            case: "a Performance Insights source on the MySQL wire, reachable only privately",
            identifier: "emu-monitored-mysql",
            engine: "mysql",
            wire: Wire::MySql,
            extra: members(&[
                ("EnablePerformanceInsights", "true"),
                // "7" is one of the values `PerformanceInsightsRetentionPeriod` publishes, and
                // its own documented default.
                ("PerformanceInsightsRetentionPeriod", "7"),
                ("PubliclyAccessible", "false"),
                // The MySQL family's documented default port, asked for explicitly.
                ("Port", "3306"),
            ]),
            performance_insights: true,
        },
        Row {
            case: "a Performance Insights source on the PostgreSQL wire, publicly accessible",
            identifier: "emu-monitored-postgres",
            engine: "postgres",
            wire: Wire::Postgres,
            extra: members(&[
                ("EnablePerformanceInsights", "true"),
                // Another value the member publishes: one month of retention.
                ("PerformanceInsightsRetentionPeriod", "31"),
                ("PubliclyAccessible", "true"),
                ("Port", "5432"),
            ]),
            performance_insights: true,
        },
        Row {
            case: "a MariaDB instance nothing monitors, on the engine's own port",
            identifier: "emu-monitored-none",
            engine: "mariadb",
            wire: Wire::MySql,
            extra: Vec::new(),
            performance_insights: false,
        },
    ];

    let planes = service_common::dialable_data_planes::DialablePlanes::of(&*engine)
        .expect("the engine vends the records of the planes it has opened");
    for row in &rows {
        let Row {
            case,
            identifier,
            engine: db_engine,
            wire,
            extra,
            performance_insights,
        } = row;
        let (host, port) = available_instance(&router, identifier, db_engine, extra).await;

        // The row is the monitoring configuration it claims to be: what the create asked for is
        // what the instance reports, so the endpoint below is the endpoint of a data source a
        // monitoring service reports load for.
        let described = expect_ok(
            case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", *identifier)],
            )
            .await,
        );
        let reported = text(&described, "PerformanceInsightsEnabled");
        assert_eq!(
            reported,
            performance_insights.to_string(),
            "case {case:?}: expected PerformanceInsightsEnabled {performance_insights}, got \
             {reported:?}"
        );

        // The published host is no host of AWS's own: a client that resolved one would leave this
        // emulator entirely — and, on a machine with public DNS, head for real infrastructure.
        for aws_zone in service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
            assert!(
                !host.ends_with(aws_zone),
                "case {case:?}: Endpoint$Address names no host in a zone AWS serves \
                 ({aws_zone}), got {host:?}"
            );
        }
        // It is an address of THIS emulator: the register an in-process client dials through
        // answers for the very pair the control plane published, and names this service as the
        // one serving it.
        let dialed = planes.dialable(&host, port);
        let served_by = dialed.as_ref().map(|dialed| dialed.served_by.clone());
        assert_eq!(
            served_by.as_deref(),
            Some("rds"),
            "case {case:?}: the published pair {host}:{port} must name a plane this emulator \
             serves, got {dialed:?}"
        );

        // And a client that does exactly what the shape documents — read the pair and connect —
        // is admitted as the master user and runs statements against the instance's own database.
        let mut session = wire_login(case, *wire, &host, port, DATABASE).await;
        session
            .run(
                case,
                "CREATE TABLE monitored (id integer PRIMARY KEY, note varchar(64))",
            )
            .await;
        let note = format!("load driven against {identifier}");
        session
            .run(
                case,
                &format!("INSERT INTO monitored (id, note) VALUES (1, '{note}')"),
            )
            .await;
        let read = session
            .run(case, "SELECT note FROM monitored WHERE id = 1")
            .await;
        assert_eq!(
            read.only(),
            Some(note.as_str()),
            "case {case:?}: expected the row the session on {host}:{port} wrote, got {read:?}"
        );
    }
}
