// SPDX-License-Identifier: CC0-1.0

//! What a client is handed to DIAL by every operation that brings a DB INSTANCE into being.
//!
//! The rule under test: for a DB instance whose engine wire this emulator serves,
//! `Endpoint$Address` ("Specifies the DNS address of the DB instance") is an address THIS
//! EMULATOR IS REACHED AT — the one the core reports for the listener it opened for that
//! instance's engine — and `Endpoint$Port` ("Specifies the port that the database engine is
//! listening on") is the port that listener answers on, whichever operation minted the instance.
//! A client resolves and dials exactly what the control plane published, so a host in a zone AWS
//! serves leads nowhere near the engine that answers the session and no session can be opened at
//! all.
//!
//! The sibling `minted_cluster_endpoints_are_dialable` is this rule for the operations that mint
//! a DB CLUSTER, and `served_endpoint_authority_is_an_own_address` is it for the resource KINDS
//! this service publishes a dialable member for. The rows here span what is left: the OPERATIONS
//! that mint a DB INSTANCE — the create, the read replica of a live instance, the restore of a
//! snapshot and the point-in-time restore — each of which opens that instance's endpoint on its
//! own, and every engine whose wire this emulator serves (PostgreSQL, MySQL, and MariaDB, which
//! speaks the MySQL protocol), one test per engine.
//!
//! Each instance's published pair is read off BOTH the minting call's own answer and the describe,
//! checked against the listener this service holds for that instance, resolved, and then DIALLED
//! over a real TCP connection with statements run through it — so a member naming an address this
//! emulator does not answer on could not pass. No two of the instances are reached at the same
//! pair: each is answered on the listener opened for it, which is what tells a restored instance's
//! plane from its source's.
//!
//! The harness (`call`, `emulator_with_engine`, the wire clients and the poll loop) is the one the
//! sibling suites of this test target own.

use std::net::IpAddr;
use std::sync::Arc;

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_engine_endpoint::{
    endpoint_of, wire_login as login, Wire, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, emulator_with_engine, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;

/// The class every instance below runs on: the smallest burstable one, which is enough for a
/// session.
const CLASS: &str = "db.t3.micro";

/// The storage every instance below is created with, in gibibytes.
const STORAGE: &str = "20";

/// The backup retention the source is created with, which is what gives it the restorable window
/// the point-in-time restore reads at all.
const RETENTION: &str = "1";

/// Whether a session on the minted instance may WRITE: a read replica serves reads only, so the
/// statement run through its published pair is a read.
#[derive(Clone, Copy)]
enum Writes {
    Admitted,
    ReadOnly,
}

/// One engine of the table: the wire its instances speak and the fragment the instances of that
/// engine are named after.
struct EngineRow {
    case: &'static str,
    engine: &'static str,
    wire: Wire,
    tag: &'static str,
}

/// Create `identifier` as an instance of `engine` with a restorable window, and answer with the
/// envelope the create published.
async fn create_source(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    engine: &str,
) -> String {
    expect_ok(
        case,
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("Engine", engine.to_string()),
                ("DBInstanceClass", CLASS.to_string()),
                ("AllocatedStorage", STORAGE.to_string()),
                ("MasterUsername", MASTER_USER.to_string()),
                ("MasterUserPassword", MASTER_PASSWORD.to_string()),
                ("DBName", DATABASE.to_string()),
                ("BackupRetentionPeriod", RETENTION.to_string()),
            ],
        )
        .await,
    )
}

/// Poll the DB instance until it reports `available`, which is the state a client dials it in, and
/// answer with the envelope the read served.
///
/// The CONDITION is waited for rather than a span: the loop is the one this test target shares,
/// whose deadline is generous beside the span a transition this service owes becomes due after.
async fn instance_until_available(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let params = [("DBInstanceIdentifier", identifier)];
    let (body, _polls) = poll_until(
        case,
        "the DB instance",
        || call(router, "DescribeDBInstances", &params),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
    body
}

/// Take a snapshot of `instance`, poll it to `available`, and answer with its identifier.
async fn available_snapshot(router: &MultiServiceRouter, case: &str, instance: &str) -> String {
    let snapshot = format!("{instance}-snap");
    expect_ok(
        case,
        call(
            router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", instance.to_string()),
                ("DBSnapshotIdentifier", snapshot.clone()),
            ],
        )
        .await,
    );
    let params = [("DBSnapshotIdentifier", snapshot.as_str())];
    poll_until(
        case,
        "the DB snapshot",
        || call(router, "DescribeDBSnapshots", &params),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    snapshot
}

/// The address and port of the listener this emulator opened for the DB instance `identifier`,
/// read from this service's own store — where the published pair has to lead.
fn listener_address(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    identifier: &str,
) -> (String, u16) {
    let state = st::service_state(&**engine).expect("this service's store");
    let store = state.lock();
    let endpoint = store
        .engine_endpoint(&(REGION.to_string(), identifier.to_string()))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the DB instance must have opened an engine endpoint")
        });
    let port = u16::try_from(endpoint.endpoint.port).unwrap_or_else(|_| {
        panic!(
            "case {case:?}: the listener answers on a port number, got {}",
            endpoint.endpoint.port
        )
    });
    (endpoint.endpoint.host.clone(), port)
}

/// Assert the whole rule on one minted instance: the pair it published is where the listener this
/// emulator opened for it answers, and a session really opens on that pair. Answers with the pair,
/// so the caller can tell one instance's plane from another's.
async fn assert_dialable(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    identifier: &str,
    wire: Wire,
    minted: &str,
    writes: Writes,
) -> (String, u16) {
    let settled = instance_until_available(router, case, identifier).await;
    // The minting call's own answer and the read agree on the pair: one address per instance,
    // whichever call a client read it from.
    assert_eq!(
        endpoint_of(minted),
        endpoint_of(&settled),
        "case {case:?}: the Endpoint the minting call published must be the one the describe \
         reports"
    );
    let (host, port) = endpoint_of(&settled);
    // The published host names the interface the core bound its listeners on — as an address of
    // it, or as a name in the zone reserved for it — and never a host in a zone AWS serves, which
    // resolves nowhere near this process.
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(&host),
        "case {case:?}: <Endpoint$Address> must publish an address of the interface the core \
         bound its listeners on, or a name in the zone reserved for it, got {host:?}"
    );
    for aws_zone in service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !host.ends_with(aws_zone),
            "case {case:?}: <Endpoint$Address> names no host in a zone AWS serves ({aws_zone}), \
             got {host:?}"
        );
    }
    // And the pair leads to THIS instance's own listener: the published port is the one that
    // listener was assigned, and the published host resolves to the address it is bound on.
    let (listener_host, listener_port) = listener_address(engine, case, identifier);
    assert_eq!(
        port, listener_port,
        "case {case:?}: <Endpoint$Port> must be the port the instance's own listener answers on \
         ({listener_port}), got {port}"
    );
    let bound: IpAddr = listener_host
        .trim_matches(['[', ']'])
        .parse()
        .unwrap_or_else(|_| {
            panic!("case {case:?}: the listener is bound on an address, got {listener_host:?}")
        });
    let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: <Endpoint$Address> {host:?} must resolve, got {error}")
        })
        .collect();
    assert!(
        resolved.contains(&std::net::SocketAddr::new(bound, port)),
        "case {case:?}: <Endpoint$Address> must lead to the address this instance's own listener \
         is bound on ({bound}), got {resolved:?} for {host:?}"
    );

    // It is an address a session really opens on: a client dials the published pair over TCP, is
    // admitted as the master user, and runs a statement.
    let mut session = login(case, wire, &host, port, DATABASE).await;
    match writes {
        Writes::Admitted => {
            // A table of this instance's own, because an instance restored from another carries
            // the tables that other one held and what is under test here is the ADDRESS.
            let table = format!("dialled_{}", identifier.replace('-', "_"));
            session
                .run(
                    case,
                    &format!("CREATE TABLE {table} (id integer PRIMARY KEY, note varchar(64))"),
                )
                .await;
            session
                .run(
                    case,
                    &format!(
                        "INSERT INTO {table} (id, note) VALUES (1, 'dialled the published pair')"
                    ),
                )
                .await;
            let read = session
                .run(case, &format!("SELECT note FROM {table} WHERE id = 1"))
                .await;
            assert_eq!(
                read.only(),
                Some("dialled the published pair"),
                "case {case:?}: expected the row the session on the published pair wrote, got \
                 {read:?}"
            );
        }
        Writes::ReadOnly => {
            let read = session.run(case, "SELECT 1").await;
            assert_eq!(
                read.only(),
                Some("1"),
                "case {case:?}: expected the read-only session on the published pair to answer \
                 its statement, got {read:?}"
            );
        }
    }
    (host, port)
}

/// Drive every minting operation for one engine, and assert the rule on each instance it brings
/// up.
async fn every_minting_operation_of(row: &EngineRow) {
    let (router, engine) = emulator_with_engine();
    let mut pairs: Vec<(String, String, u16)> = Vec::new();

    // The CREATE, and the source every path below reads.
    let source = format!("emu-mied-src-{}", row.tag);
    let case = format!("{}: the create", row.case);
    let created = create_source(&router, &case, &source, row.engine).await;
    let (host, port) = assert_dialable(
        &router,
        &engine,
        &case,
        &source,
        row.wire,
        &created,
        Writes::Admitted,
    )
    .await;
    pairs.push((case.clone(), host, port));

    // A READ REPLICA of that live instance: an instance of its own, so it is reached on a
    // listener of its own, and its sessions serve reads.
    let replica = format!("emu-mied-rep-{}", row.tag);
    let case = format!("{}: the read replica", row.case);
    let answered = expect_ok(
        &case,
        call(
            &router,
            "CreateDBInstanceReadReplica",
            &[
                ("DBInstanceIdentifier", replica.clone()),
                ("SourceDBInstanceIdentifier", source.clone()),
            ],
        )
        .await,
    );
    let (host, port) = assert_dialable(
        &router,
        &engine,
        &case,
        &replica,
        row.wire,
        &answered,
        Writes::ReadOnly,
    )
    .await;
    pairs.push((case.clone(), host, port));

    // The RESTORE OF A SNAPSHOT of the source.
    let snapshot = available_snapshot(&router, &case, &source).await;
    let restored = format!("emu-mied-snap-{}", row.tag);
    let case = format!("{}: the restore of a snapshot", row.case);
    let answered = expect_ok(
        &case,
        call(
            &router,
            "RestoreDBInstanceFromDBSnapshot",
            &[
                ("DBInstanceIdentifier", restored.clone()),
                ("DBSnapshotIdentifier", snapshot.clone()),
            ],
        )
        .await,
    );
    let (host, port) = assert_dialable(
        &router,
        &engine,
        &case,
        &restored,
        row.wire,
        &answered,
        Writes::Admitted,
    )
    .await;
    pairs.push((case.clone(), host, port));

    // And the POINT-IN-TIME RESTORE of the live source, which reads the recovery point that
    // source publishes rather than a snapshot.
    let pitr = format!("emu-mied-pitr-{}", row.tag);
    let case = format!("{}: the point-in-time restore", row.case);
    let answered = expect_ok(
        &case,
        call(
            &router,
            "RestoreDBInstanceToPointInTime",
            &[
                ("SourceDBInstanceIdentifier", source.clone()),
                ("TargetDBInstanceIdentifier", pitr.clone()),
                ("UseLatestRestorableTime", "true".to_string()),
            ],
        )
        .await,
    );
    let (host, port) = assert_dialable(
        &router,
        &engine,
        &case,
        &pitr,
        row.wire,
        &answered,
        Writes::Admitted,
    )
    .await;
    pairs.push((case.clone(), host, port));

    // No two of them are reached at the same pair: each instance is answered on the listener
    // opened for it, which is what tells a restored instance's plane from its source's.
    for (index, (case, host, port)) in pairs.iter().enumerate() {
        for (other_case, other_host, other_port) in pairs.iter().skip(index + 1) {
            assert!(
                (host, port) != (other_host, other_port),
                "case {case:?}: expected a pair of its own, got {host}:{port} for {other_case:?} \
                 as well"
            );
        }
    }
}

const POSTGRES: EngineRow = EngineRow {
    case: "RDS for PostgreSQL",
    engine: "postgres",
    wire: Wire::Postgres,
    tag: "pg",
};

const MYSQL: EngineRow = EngineRow {
    case: "RDS for MySQL",
    engine: "mysql",
    wire: Wire::MySql,
    tag: "my",
};

const MARIADB: EngineRow = EngineRow {
    case: "RDS for MariaDB, which speaks the MySQL protocol",
    engine: "mariadb",
    wire: Wire::MySql,
    tag: "maria",
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_operation_that_mints_a_postgres_instance_publishes_a_pair_a_client_can_dial() {
    every_minting_operation_of(&POSTGRES).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_operation_that_mints_a_mysql_instance_publishes_a_pair_a_client_can_dial() {
    every_minting_operation_of(&MYSQL).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_operation_that_mints_a_mariadb_instance_publishes_a_pair_a_client_can_dial() {
    every_minting_operation_of(&MARIADB).await;
}
