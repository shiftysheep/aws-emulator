// SPDX-License-Identifier: CC0-1.0

//! The RDS-MANAGED master user credential, used WHERE THE CONTROL PLANE SAYS TO USE IT: at
//! the `Endpoint{Address,Port}` the DB instance publishes.
//!
//! The rule under test: **for a resource whose engine wire this emulator serves,
//! `Endpoint$Address` ("the DNS address of the DB instance") and `Endpoint$Port` ("the port
//! that the database engine is listening on") are the host and the port of the listener
//! that engine is answered on, so a client that reads the pair and authenticates with the
//! credential the control plane currently holds for the master user opens a session there;
//! and the management of that credential is a CREDENTIAL change only — putting a new
//! password in the secret moves which password the engine admits, at the same published
//! address, without ending the sessions already open on it or rolling back their in-flight
//! transactions.**
//!
//! What follows from it, and is asserted here over both wires:
//!
//! * the published pair carries an address of THIS machine and the port the core assigned
//!   that instance's own listener — read back out of this service's store, which is where
//!   the listener records where it landed — and a read reports the pair the create did;
//! * a session opens there with the password the managed secret holds, and only with it: the
//!   password the secret REPLACED is refused with the engine's own authentication failure
//!   (PostgreSQL `28P01`, MySQL `1045`), both for the password a rotation replaced and for
//!   the password an instance was created with before its management was turned on;
//! * a rotation leaves the published pair exactly as it was, leaves a session opened before
//!   it serving, and leaves that session's open transaction intact: its uncommitted row is
//!   still its own to see, its `COMMIT` is accepted, and only then does another session read
//!   the row.
//!
//! The rows span what the rule generalises over: both engine wires this emulator speaks, and
//! both ways a resource comes to manage its password (managed from the create, and turned on
//! afterwards for an instance created with a password of its own). Every session here is
//! opened over a real TCP connection to the published pair and speaks the engine's own
//! protocol, so what is under test is the address a stock driver would dial.
//!
//! The wire clients and the endpoint reading are `db_instance_engine_endpoint`'s, the
//! awsQuery harness and the poll loop are `db_instances`' and `lifecycle_poll_loops`', and
//! the router that mounts Secrets Manager and KMS beside this service — the secret is a real
//! secret of this emulator, read back through `GetSecretValue` — is
//! `managed_master_user_password`'s; nothing here restates any of them.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state as st;

use crate::db_instance_engine_endpoint::{
    endpoint_of, mysql_login, postgres_login, Refusal, Session, Transport, Wire, DATABASE,
    DEFAULT_INSTANCE_CLASS, MASTER_USER,
};
use crate::db_instances::{call, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::managed_master_user_password::{
    emulator_with_engine, held_credentials, master_user_secret,
};

/// The password an instance that does NOT manage its credential is created with, which
/// turning the management on replaces.
const OWN_PASSWORD: &str = "emu-Own-Password-11";

/// The table a session writes and reads here, declared in the form both engines take.
const CREATE_ROWS: &str = "CREATE TABLE rotation (id INT PRIMARY KEY, note VARCHAR(32) NOT NULL)";

/// One row of the table: the instance a case creates and the wire it is dialled on.
struct Row {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The `EngineVersion` the create names, where the case pins one.
    version: Option<&'static str>,
    wire: Wire,
    /// The engine's own code for a login whose password it does not admit: PostgreSQL's
    /// `invalid_password` SQLSTATE and MySQL's `ER_ACCESS_DENIED_ERROR` number.
    refusal_code: &'static str,
}

/// The instances whose credential is RDS-managed from the create, one per wire.
const MANAGED_FROM_THE_CREATE: &[Row] = &[
    Row {
        case: "postgres, managed from the create",
        identifier: "emu-rotate-pg-created",
        engine: "postgres",
        version: None,
        wire: Wire::Postgres,
        refusal_code: "28P01",
    },
    Row {
        case: "mysql, managed from the create",
        identifier: "emu-rotate-my-created",
        engine: "mysql",
        version: Some("8.0.39"),
        wire: Wire::MySql,
        refusal_code: "1045",
    },
];

/// The instances created with a password of their own, whose management is turned on after
/// the fact.
const MANAGEMENT_TURNED_ON: &[Row] = &[
    Row {
        case: "postgres, management turned on after the create",
        identifier: "emu-rotate-pg-turned-on",
        engine: "postgres",
        version: None,
        wire: Wire::Postgres,
        refusal_code: "28P01",
    },
    Row {
        case: "mysql, management turned on after the create",
        identifier: "emu-rotate-my-turned-on",
        engine: "mysql",
        version: Some("8.0.39"),
        wire: Wire::MySql,
        refusal_code: "1045",
    },
];

/// Create the DB instance `row` describes, either managing its master password or carrying
/// one of its own, and answer with the envelope the create replied with.
async fn create(router: &MultiServiceRouter, row: &Row, managed: bool) -> String {
    let mut request: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
        ("DBInstanceClass", DEFAULT_INSTANCE_CLASS.to_string()),
        ("AllocatedStorage", "20".to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("DBName", DATABASE.to_string()),
    ];
    match managed {
        true => request.push(("ManageMasterUserPassword", "true".to_string())),
        false => request.push(("MasterUserPassword", OWN_PASSWORD.to_string())),
    }
    if let Some(version) = row.version {
        request.push(("EngineVersion", version.to_string()));
    }
    expect_ok(row.case, call(router, "CreateDBInstance", &request).await)
}

/// `ModifyDBInstance` with `extra`, applied at once, which must be accepted.
async fn modify(
    router: &MultiServiceRouter,
    row: &Row,
    extra: &[(&'static str, &'static str)],
) -> String {
    let mut request: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", row.identifier.to_string()),
        ("ApplyImmediately", "true".to_string()),
    ];
    request.extend(
        extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    expect_ok(row.case, call(router, "ModifyDBInstance", &request).await)
}

/// Read the instance back until it reports `available` — the condition a client waits for
/// before it connects — and answer with that envelope.
///
/// The CONDITION is what is waited for, through this target's shared poll loop, so nothing
/// here depends on how fast the host runs.
async fn settled(router: &MultiServiceRouter, row: &Row) -> String {
    let params = [("DBInstanceIdentifier", row.identifier)];
    let (body, _polls) = poll_until(
        row.case,
        "the DB instance",
        || call(router, "DescribeDBInstances", &params),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
    body
}

/// The `SecretArn` of the `MasterUserSecret` an envelope publishes, which must carry one.
fn secret_arn(row: &Row, envelope: &str) -> String {
    let secret = master_user_secret(row.case, envelope).unwrap_or_else(|| {
        panic!(
            "case {:?}: a resource that manages its password reports a MasterUserSecret, got \
             {envelope}",
            row.case
        )
    });
    text(&secret, "SecretArn")
}

/// The `host:port` the core bound this instance's own engine listener on, read out of this
/// service's store — the address the published pair has to be.
fn listener_address(engine: &Arc<engine::InMemoryEngine>, row: &Row) -> (String, u16) {
    let state = st::service_state(&**engine).expect("this service's store");
    let store = state.lock();
    let endpoint = store
        .engine_endpoint(&(REGION.to_string(), row.identifier.to_string()))
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the DB instance must have opened an engine listener",
                row.case
            )
        });
    let port = u16::try_from(endpoint.endpoint.port).unwrap_or_else(|_| {
        panic!(
            "case {:?}: expected the port the core assigned, got {}",
            row.case, endpoint.endpoint.port
        )
    });
    (endpoint.endpoint.host.clone(), port)
}

/// Open a session as the master user with `password`, on the wire the row's engine speaks.
///
/// PostgreSQL is dialled with the in-band TLS upgrade its current versions require and MySQL
/// in the clear, which is each wire's own default for these instances.
async fn login(row: &Row, address: &str, port: u16, password: &str) -> Result<Session, Refusal> {
    match row.wire {
        Wire::Postgres => postgres_login(
            address,
            port,
            Transport::Tls,
            MASTER_USER,
            password,
            Some(DATABASE),
        )
        .await
        .map(|session| Session::Postgres(Box::new(session))),
        Wire::MySql => mysql_login(
            address,
            port,
            Transport::Plaintext,
            MASTER_USER,
            password,
            Some(DATABASE),
        )
        .await
        .map(|session| Session::MySql(Box::new(session))),
    }
}

/// The session `password` opens, which this case requires to be admitted.
async fn admitted(row: &Row, what: &str, address: &str, port: u16, password: &str) -> Session {
    login(row, address, port, password)
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {:?}: {what} must open a session on {address}:{port}, got {refusal:?}",
                row.case
            )
        })
}

/// Assert `password` is refused at the published pair, with the engine's own authentication
/// failure.
async fn refused(row: &Row, what: &str, address: &str, port: u16, password: &str) {
    match login(row, address, port, password).await {
        Ok(_) => panic!(
            "case {:?}: {what} must no longer open a session on {address}:{port}",
            row.case
        ),
        Err(refusal) => assert_eq!(
            refusal.code, row.refusal_code,
            "case {:?}: {what} must be refused with the engine's own {}, got {refusal:?}",
            row.case, row.refusal_code
        ),
    }
}

/// How many rows the probe table holds, as one session reads it.
async fn rows_held(session: &mut Session, case: &str) -> String {
    session.value(case, "SELECT COUNT(*) FROM rotation").await
}

/// Drive one row from its published endpoint through a rotation: the managed password opens
/// a session at the published pair, a transaction is left in flight, the password is rotated,
/// and the new password opens a session at the SAME pair while the stale one is refused and
/// the live session keeps its transaction.
///
/// `envelope` is the answer of the call that left the instance managing its password, which
/// is where the secret is read from.
async fn a_rotation_moves_the_credential_and_nothing_else(
    router: &MultiServiceRouter,
    shared: &Arc<engine::InMemoryEngine>,
    row: &Row,
    envelope: &str,
) {
    let case = row.case;
    let (address, port) = endpoint_of(envelope);

    // (1) The published pair is the instance's own listener: an address of this machine, on
    // the port the core assigned that listener — never a name in a zone AWS serves.
    assert!(
        ::service_common::data_plane_addressing::names_the_loopback_interface(&address),
        "case {case:?}: expected an address this emulator's own listener answers at, got \
         {address}:{port}"
    );
    assert_eq!(
        (address.clone(), port),
        listener_address(shared, row),
        "case {case:?}: the published pair must be the listener the core opened for this \
         instance"
    );

    // (2) The credential the control plane holds is what opens a session there.
    let arn = secret_arn(row, envelope);
    let managed = held_credentials(case, router, &arn).await.password;
    let mut live = admitted(row, "the managed password", &address, port, &managed).await;
    live.run(case, CREATE_ROWS).await;
    live.run(case, "INSERT INTO rotation (id, note) VALUES (1, 'committed')")
        .await;

    // (3) A transaction left IN FLIGHT when the rotation arrives: its row is written and
    // not committed.
    live.run(case, "BEGIN").await;
    live.run(case, "INSERT INTO rotation (id, note) VALUES (2, 'in flight')")
        .await;

    // (4) The rotation itself, which the instance applies at once.
    modify(router, row, &[("RotateMasterUserPassword", "true")]).await;
    let after = settled(router, row).await;
    let rotated = held_credentials(case, router, &arn).await.password;
    assert_ne!(
        rotated, managed,
        "case {case:?}: a rotation must put a new password in the secret"
    );

    // (5) The endpoint did not move: a client that read the pair before the rotation dials
    // the same pair after it.
    assert_eq!(
        endpoint_of(&after),
        (address.clone(), port),
        "case {case:?}: a rotation must leave the published endpoint where it was, got \
         {after}"
    );

    // (6) The new password opens a session at that pair, and the stale one is refused.
    let mut opened = admitted(row, "the rotated password", &address, port, &rotated).await;
    refused(row, "the password the rotation replaced", &address, port, &managed).await;

    // (7) The session opened BEFORE the rotation still serves, and its transaction is
    // intact: its own uncommitted row is still there to see, while the session beside it
    // reads only what was committed.
    assert_eq!(
        rows_held(&mut live, case).await,
        "2",
        "case {case:?}: the open transaction must still see the row it wrote"
    );
    assert_eq!(
        rows_held(&mut opened, case).await,
        "1",
        "case {case:?}: a session beside it must read only the committed row while that \
         transaction is in flight"
    );
    live.run(case, "COMMIT").await;
    assert_eq!(
        rows_held(&mut opened, case).await,
        "2",
        "case {case:?}: the transaction that survived the rotation must commit its row"
    );
}

/// RULE: see the module docs — for an instance whose credential RDS manages from the create,
/// the published pair serves the managed password and a rotation moves only which password
/// it serves.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rotation_moves_the_credential_of_an_instance_managed_from_its_create() {
    let (router, shared) = emulator_with_engine();
    for row in MANAGED_FROM_THE_CREATE {
        create(&router, row, true).await;
        let envelope = settled(&router, row).await;
        a_rotation_moves_the_credential_and_nothing_else(&router, &shared, row, &envelope).await;
    }
}

/// RULE: see the module docs — turning the management ON for an instance created with a
/// password of its own hands the engine the generated password at the same published pair
/// and refuses the previous one, and a rotation then behaves as it does for any managed
/// instance.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switching_an_instance_to_a_managed_password_refuses_the_previous_one() {
    let (router, shared) = emulator_with_engine();
    for row in MANAGEMENT_TURNED_ON {
        create(&router, row, false).await;
        let created = settled(&router, row).await;
        let (address, port) = endpoint_of(&created);
        // The password the create carried opens a session while it is the instance's
        // credential, so what the switch below changes is observable. Each login here is a
        // PROBE — what it proves is that it was admitted — so its session is closed again
        // straight away.
        let probe = admitted(row, "the created password", &address, port, OWN_PASSWORD).await;
        drop(probe);

        modify(&router, row, &[("ManageMasterUserPassword", "true")]).await;
        let managed = settled(&router, row).await;
        let arn = secret_arn(row, &managed);
        let generated = held_credentials(row.case, &router, &arn).await.password;
        assert_ne!(
            generated, OWN_PASSWORD,
            "case {:?}: the generated password must not be the one the create carried",
            row.case
        );
        let probe = admitted(row, "the generated password", &address, port, &generated).await;
        drop(probe);
        refused(
            row,
            "the password the management replaced",
            &address,
            port,
            OWN_PASSWORD,
        )
        .await;

        a_rotation_moves_the_credential_and_nothing_else(&router, &shared, row, &managed).await;
    }
}
