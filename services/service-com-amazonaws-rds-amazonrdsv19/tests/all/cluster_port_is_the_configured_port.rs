// SPDX-License-Identifier: CC0-1.0

//! The PORT every envelope of a DB cluster reports, and the address its endpoint members lead a
//! client to.
//!
//! The rule under test: **`DBCluster$Port` — "the port that the database engine is listening on"
//! (`smithy_query(query="shape", shape="DBCluster")`) — is the port the cluster is CONFIGURED on:
//! the `Port` the request named, else the documented default of its engine family
//! (`CreateDBClusterMessage$Port`: "Valid Values: 1150-65535. Default: RDS for MySQL and Aurora
//! MySQL - 3306; RDS for PostgreSQL and Aurora PostgreSQL - 5432"), a function of the request and
//! the engine and never of the process serving the cluster; and each endpoint member publishes an
//! address a session is opened on, the two of them distinct.** So every operation that serialises
//! a cluster — the create, a read-back, a modification and the delete — reports that one port,
//! while `Endpoint` and `ReaderEndpoint` carry the authority of the socket each path is answered
//! on, and the pair a client composes from the published host and that `Port` reaches the WRITE
//! path.
//!
//! The rows differ along what the rule generalises over: the engine family (both wires this
//! emulator speaks, in both cluster types), and the port the create names — none, a value away
//! from the engine default, and each published bound of the range an endpoint port may fall in
//! (`crate::state::PORT_RANGE`, from the member's "Valid Values: 1150-65535"). A cluster whose
//! plane is served as an AWS API at this process's front door is the one cluster whose `Port` is
//! that address's port instead, which `crate::configured_cluster_port` owns.

use std::sync::Arc;

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_engine_endpoint::MULTI_AZ_SETTINGS;
use crate::db_clusters::{assert_served_address_pair, the_cluster};
use crate::db_instance_engine_endpoint::{
    wire_login, Wire, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, emulator_with_engine, expect_ok, text};
use crate::lifecycle_poll_loops::poll_until;

/// The status a cluster reaches once the transition its create owes has settled, which is the
/// state a client dials it in.
const AVAILABLE: &str = "available";

/// One row: the cluster the case creates, the port its create names, and the port every envelope
/// of it must then report.
struct Row {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    wire: Wire,
    /// The `Port` the create carries, or `None` for a create that names none.
    requested: Option<i32>,
    /// The port every read of the cluster must answer: the requested one, else the engine
    /// family's documented default.
    expected: i32,
    /// The parameters the create adds beyond the identifier, engine, database and master user.
    extra: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an Aurora MySQL cluster whose create names no port",
            identifier: "emu-ccp-aurora-mysql",
            engine: "aurora-mysql",
            wire: Wire::MySql,
            requested: None,
            // "Default: RDS for MySQL and Aurora MySQL - 3306".
            expected: 3306,
            extra: &[],
        },
        Row {
            case: "an Aurora PostgreSQL cluster whose create names no port",
            identifier: "emu-ccp-aurora-pg",
            engine: "aurora-postgresql",
            wire: Wire::Postgres,
            requested: None,
            // "Default: RDS for PostgreSQL and Aurora PostgreSQL - 5432".
            expected: 5432,
            extra: &[],
        },
        Row {
            case: "an Aurora MySQL cluster on a port of its own, away from the engine default",
            identifier: "emu-ccp-aurora-mysql-port",
            engine: "aurora-mysql",
            wire: Wire::MySql,
            requested: Some(3307),
            expected: 3307,
            extra: &[],
        },
        Row {
            case: "an Aurora PostgreSQL cluster on the lowest port the member admits",
            identifier: "emu-ccp-aurora-pg-low",
            engine: "aurora-postgresql",
            wire: Wire::Postgres,
            requested: Some(*st::PORT_RANGE.start()),
            expected: *st::PORT_RANGE.start(),
            extra: &[],
        },
        Row {
            case: "a Multi-AZ DB cluster, the other cluster type, whose create names no port",
            identifier: "emu-ccp-multiaz-pg",
            engine: "postgres",
            wire: Wire::Postgres,
            requested: None,
            expected: 5432,
            extra: MULTI_AZ_SETTINGS,
        },
        Row {
            case: "a Multi-AZ DB cluster on the highest port the member admits",
            identifier: "emu-ccp-multiaz-mysql",
            engine: "mysql",
            wire: Wire::MySql,
            requested: Some(*st::PORT_RANGE.end()),
            expected: *st::PORT_RANGE.end(),
            extra: MULTI_AZ_SETTINGS,
        },
    ]
}

/// Create the row's cluster, answered as the `<DBCluster>` envelope the create returned.
async fn create_cluster(router: &MultiServiceRouter, row: &Row) -> String {
    let mut request: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
        ("DatabaseName", DATABASE.to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("MasterUserPassword", MASTER_PASSWORD.to_string()),
    ];
    if let Some(port) = row.requested {
        request.push(("Port", port.to_string()));
    }
    request.extend(
        row.extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    the_cluster(
        row.case,
        &expect_ok(row.case, call(router, "CreateDBCluster", &request).await),
    )
}

/// Poll `DescribeDBClusters` until the cluster reports [`AVAILABLE`], answered as its envelope.
///
/// The CONDITION is waited for rather than a span, through the poll loop this test target shares.
async fn available_cluster(router: &MultiServiceRouter, case: &str, identifier: &str) -> String {
    let params = [("DBClusterIdentifier", identifier)];
    let (body, _polls) = poll_until(
        case,
        "the cluster",
        || call(router, "DescribeDBClusters", &params),
        |status, body| status == 200 && text(body, "Status") == AVAILABLE,
    )
    .await;
    the_cluster(case, &body)
}

/// The `Port` one `<DBCluster>` envelope reports, as the number it carries.
fn reported_port(case: &str, which: &str, cluster: &str) -> i32 {
    let port = text(cluster, "Port");
    port.parse().unwrap_or_else(|error| {
        panic!("case {case:?} ({which}): expected a numeric <Port>, got {port:?} ({error})")
    })
}

/// The port of the listener this emulator opened for the cluster's own engine wire, read from
/// this service's store — the port the core assigned, which no envelope reports.
fn listener_port(engine: &Arc<engine::InMemoryEngine>, case: &str, identifier: &str) -> i32 {
    let state = st::service_state(&**engine).expect("this service's store");
    let store = state.lock();
    store
        .cluster_engine_endpoint(&(crate::db_instances::REGION.to_string(), identifier.to_string()))
        .unwrap_or_else(|| panic!("case {case:?}: the cluster must have opened an engine endpoint"))
        .endpoint
        .port
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_cluster_envelope_reports_the_port_the_engine_is_configured_on() {
    let (router, engine) = emulator_with_engine();
    for row in rows() {
        let case = row.case;
        let created = create_cluster(&router, &row).await;
        assert_eq!(
            reported_port(case, "CreateDBCluster", &created),
            row.expected,
            "case {case:?}: expected the port the create configured ({}), got {:?}",
            row.expected,
            text(&created, "Port")
        );

        // The read-back reports the same port: the value is the cluster's own configuration, so
        // it is idempotent across the create and every later read of it.
        let settled = available_cluster(&router, case, row.identifier).await;
        assert_eq!(
            reported_port(case, "DescribeDBClusters", &settled),
            row.expected,
            "case {case:?}: expected the read-back to report {}, got {:?}",
            row.expected,
            text(&settled, "Port")
        );

        // And it is no port of the PROCESS: the core assigned the cluster's listener a port out
        // of its own range, and that is not what the envelope carries.
        let bound = listener_port(&engine, case, row.identifier);
        assert_ne!(
            bound, row.expected,
            "case {case:?}: the port the core assigned the listener must not be the configured \
             port the envelope reports, got {bound} for both"
        );

        // The endpoint members are addresses a session is opened on, distinct from each other,
        // and the pair a client composes from the published host and the cluster's `Port` reaches
        // the WRITE path of this cluster.
        let writer = text(&settled, "Endpoint");
        let reader = text(&settled, "ReaderEndpoint");
        assert_served_address_pair(case, &writer, &reader);
        assert_ne!(
            writer, reader,
            "case {case:?}: the two endpoint members name two sockets, got {writer:?} for both"
        );
        let planes = service_common::dialable_data_planes::DialablePlanes::of(&*engine)
            .expect("the engine vends the records of the planes it has opened");
        let host = service_common::data_plane_addressing::host_only(&writer);
        let published = u16::try_from(row.expected).expect("a port the member admits");
        let dialed = planes.dialable(host, published);
        assert_eq!(
            dialed.as_ref().map(|dialed| dialed.served_by.as_str()),
            Some("rds"),
            "case {case:?}: the pair {host}:{published} a client composes from <Endpoint> and \
             <Port> must reach a plane this emulator serves, got {dialed:?}"
        );

        // A client that dials the published writer authority is admitted by the engine itself and
        // reads back the row it wrote, so the published values lead to the cluster's own volume.
        let mut session = wire_login(case, row.wire, &writer, published, DATABASE).await;
        session
            .run(
                case,
                "CREATE TABLE ledger (id integer PRIMARY KEY, note varchar(64))",
            )
            .await;
        session
            .run(
                case,
                "INSERT INTO ledger (id, note) VALUES (1, 'dialled the published endpoint')",
            )
            .await;
        let read = session.run(case, "SELECT note FROM ledger WHERE id = 1").await;
        assert_eq!(
            read.only(),
            Some("dialled the published endpoint"),
            "case {case:?}: expected the row the session wrote, got {read:?}"
        );
        drop(session);

        // The DELETE envelope is the terminal state of the same resource, so it carries the same
        // port: a client diffing it against the create envelope sees no drift.
        let deleted = the_cluster(
            case,
            &expect_ok(
                case,
                call(
                    &router,
                    "DeleteDBCluster",
                    &[
                        ("DBClusterIdentifier", row.identifier),
                        ("SkipFinalSnapshot", "true"),
                    ],
                )
                .await,
            ),
        );
        assert_eq!(
            reported_port(case, "DeleteDBCluster", &deleted),
            row.expected,
            "case {case:?}: expected the delete envelope to report {}, got {:?}",
            row.expected,
            text(&deleted, "Port")
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_modified_port_is_what_every_later_read_reports() {
    let (router, engine) = emulator_with_engine();
    let case = "an Aurora PostgreSQL cluster moved onto a port of its own";
    let identifier = "emu-ccp-modified";
    let row = Row {
        case,
        identifier,
        engine: "aurora-postgresql",
        wire: Wire::Postgres,
        requested: None,
        expected: 5432,
        extra: &[],
    };
    create_cluster(&router, &row).await;
    available_cluster(&router, case, identifier).await;

    // `ModifyDBCluster$Port` moves the port the cluster's engine is configured on, so the answer
    // and every later read report the value it moved to — and the socket the core bound for the
    // cluster does not move with it.
    let moved = 5433;
    let before = listener_port(&engine, case, identifier);
    let modified = the_cluster(
        case,
        &expect_ok(
            case,
            call(
                &router,
                "ModifyDBCluster",
                &[
                    ("DBClusterIdentifier", identifier),
                    ("Port", &moved.to_string()),
                    ("ApplyImmediately", "true"),
                ],
            )
            .await,
        ),
    );
    assert_eq!(
        reported_port(case, "ModifyDBCluster", &modified),
        moved,
        "case {case:?}: expected the modification to report the port it moved the cluster to, \
         got {:?}",
        text(&modified, "Port")
    );
    let settled = available_cluster(&router, case, identifier).await;
    assert_eq!(
        reported_port(case, "DescribeDBClusters", &settled),
        moved,
        "case {case:?}: expected the read-back to report {moved}, got {:?}",
        text(&settled, "Port")
    );
    assert_eq!(
        listener_port(&engine, case, identifier),
        before,
        "case {case:?}: the socket the core bound for the cluster is not what a port change moves"
    );
}
