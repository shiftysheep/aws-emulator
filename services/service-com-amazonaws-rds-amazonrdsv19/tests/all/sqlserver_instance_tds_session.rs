// SPDX-License-Identifier: CC0-1.0

//! The data plane a Microsoft SQL Server DB instance publishes: a real Tabular Data Stream
//! client logging in to the `Endpoint{Address,Port}` the control plane reported, running its
//! statements there, and being refused when its credential does not admit it.
//!
//! The rule under test: for every engine whose native wire this emulator speaks, the endpoint
//! a created DB instance publishes accepts a session in that engine's own protocol once the
//! instance reports `available` — the master credential opens it, a credential that does not
//! admit it is refused BY THE SERVER under the number a client branches on, and what one
//! session commits is what the next one reads.
//!
//! The client is `tiberius`, the maintained TDS client of this ecosystem, so what admits the
//! login and decodes the rows is somebody else's reading of the protocol rather than a second
//! copy of this crate's own ([`service_com_amazonaws_rds_amazonrdsv19::state::data_plane::tds_wire`]).
//! Everything else is driven through the control plane over the wire, exactly as a
//! provisioning script does it: `CreateDBInstance`, poll `DescribeDBInstances` until the
//! instance is `available`, read `Endpoint` and dial it.
//!
//! The rows span what the rule generalises over: every edition of the engine
//! (`smithy_query(query="doc", shape="CreateDBInstanceMessage", member="Engine")` publishes
//! `sqlserver-ee`, `sqlserver-se`, `sqlserver-ex` and `sqlserver-web`), and a session the
//! client encrypts beside one it opens in the clear.

use tiberius::{AuthMethod, Client, Config, EncryptionLevel};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

use crate::db_instance_engine_endpoint::{connect_tcp, endpoint_of};
use crate::db_instances::{call, emulator, expect_ok, text};

/// The master user every instance of this suite is created with, and its password: a test
/// credential, and the only place in this suite it appears.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The database a SQL Server client connects to when it names none, which is the database
/// these sessions open in.
const MASTER_DATABASE: &str = "master";

/// The DB instance class every instance of this suite runs on: the smallest burstable class,
/// which is enough for a session.
const INSTANCE_CLASS: &str = "db.t3.small";

/// One row of the endpoint table: the engine, and whether the client encrypts its session.
struct Case {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    encryption: EncryptionLevel,
}

/// A session a client has opened on an endpoint of this emulator.
type Session = Client<Compat<tokio::net::TcpStream>>;

/// Create a SQL Server DB instance, wait for it to report `available`, and answer with the
/// endpoint it publishes.
///
/// `DBName` is deliberately absent: the member "is not applicable" to these engines, so a
/// client creating one of them names none and the databases its sessions use are the ones
/// their own `CREATE DATABASE` makes.
async fn available_instance(
    router: &smithy_server_runtime::MultiServiceRouter,
    identifier: &str,
    engine: &str,
) -> (String, u16) {
    let created = expect_ok(
        identifier,
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("Engine", engine.to_string()),
                ("DBInstanceClass", INSTANCE_CLASS.to_string()),
                ("AllocatedStorage", "20".to_string()),
                ("LicenseModel", "license-included".to_string()),
                ("MasterUsername", MASTER_USER.to_string()),
                ("MasterUserPassword", MASTER_PASSWORD.to_string()),
            ],
        )
        .await,
    );
    let endpoint = endpoint_of(&created);
    // The instance comes up on its own, so what this waits for is the CONDITION — the status a
    // client has to see before it connects — read again until it holds or a deadline far
    // longer than the span this service owes that transition in has passed.
    let deadline = std::time::SystemTime::now() + std::time::Duration::from_secs(120);
    loop {
        let described = expect_ok(
            identifier,
            call(
                router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier.to_string())],
            )
            .await,
        );
        if text(&described, "DBInstanceStatus") == "available" {
            assert_eq!(
                endpoint_of(&described),
                endpoint,
                "case {identifier:?}: the endpoint the create published must be the endpoint \
                 the describe reports"
            );
            break;
        }
        assert!(
            std::time::SystemTime::now() < deadline,
            "case {identifier:?}: the instance must settle to available before a client \
             connects, last read {described}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    endpoint
}

/// Open a session on the published endpoint with the credential and encryption given.
///
/// The certificate the core minted for the listener is self-signed and names loopback, and
/// this client is the emulator's own test connecting to a port the same process opened, so
/// there is no authority to check it against (`trust_cert`).
async fn login(
    address: &str,
    port: u16,
    user: &str,
    password: &str,
    database: &str,
    encryption: EncryptionLevel,
) -> Result<Session, tiberius::error::Error> {
    // rustls needs the process's cryptography provider chosen before a client configuration is
    // built; this workspace builds it with `aws-lc-rs`.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut config = Config::new();
    config.host(address);
    config.port(port);
    config.database(database);
    config.authentication(AuthMethod::sql_server(user, password));
    config.encryption(encryption);
    config.trust_cert();
    let stream = connect_tcp(address, port).await;
    stream
        .set_nodelay(true)
        .expect("the client's own socket takes its options");
    Client::connect(config, stream.compat_write()).await
}

/// The one value a single-row, single-column answer carries, read as text.
async fn one_value(session: &mut Session, case: &str, query: &str) -> Option<String> {
    let rows = session
        .simple_query(query)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {query:?} must run, got {error}"))
        .into_first_result()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {query:?} must answer rows, got {error}"));
    rows.first()
        .and_then(|row| row.get::<&str, _>(0).map(str::to_string))
}

/// Run a statement that answers no rows.
async fn run(session: &mut Session, case: &str, statement: &str) {
    session
        .simple_query(statement)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {statement:?} must run, got {error}"))
        .into_results()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {statement:?} must finish, got {error}"));
}

#[tokio::test]
async fn every_sql_server_endpoint_admits_the_master_user_and_round_trips_its_rows() {
    let table: &[Case] = &[
        Case {
            case: "an express-edition instance, encrypted",
            identifier: "emu-tds-express",
            engine: "sqlserver-ex",
            encryption: EncryptionLevel::Required,
        },
        Case {
            case: "an enterprise-edition instance, encrypted",
            identifier: "emu-tds-enterprise",
            engine: "sqlserver-ee",
            encryption: EncryptionLevel::Required,
        },
        Case {
            case: "a standard-edition instance, in the clear",
            identifier: "emu-tds-standard",
            engine: "sqlserver-se",
            encryption: EncryptionLevel::NotSupported,
        },
        Case {
            case: "a web-edition instance, in the clear",
            identifier: "emu-tds-web",
            engine: "sqlserver-web",
            encryption: EncryptionLevel::NotSupported,
        },
    ];

    // ONE emulator for the whole table: the instances stand side by side in one account and
    // region, which is what the flow under test provisions.
    let router = emulator();
    let mut endpoints: Vec<(String, u16)> = Vec::new();
    for row in table {
        let case = row.case;
        let (address, port) = available_instance(&router, row.identifier, row.engine).await;
        endpoints.push((address.clone(), port));
        let mut session = login(
            &address,
            port,
            MASTER_USER,
            MASTER_PASSWORD,
            MASTER_DATABASE,
            row.encryption,
        )
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the published endpoint must admit the master user, got {error}")
        });
        // The login put the session in the database it named, which is what the client reads
        // back out of the environment the server sent it.
        let database = one_value(&mut session, case, "SELECT DB_NAME()").await;
        assert_eq!(
            database.as_deref(),
            Some(MASTER_DATABASE),
            "case {case:?}: the session must be in the database the login named, got {database:?}"
        );
        let login_name = one_value(&mut session, case, "SELECT SUSER_SNAME()").await;
        assert_eq!(
            login_name.as_deref(),
            Some(MASTER_USER),
            "case {case:?}: the session must report the login it was admitted as, got \
             {login_name:?}"
        );

        // The round trip: a table created, a row written, the row read back — through the
        // published endpoint, with the engine's own client.
        for statement in [
            "CREATE TABLE connectivity (id int, note nvarchar(64))",
            "INSERT INTO connectivity (id, note) VALUES (1, 'round-trip')",
        ] {
            run(&mut session, case, statement).await;
        }
        let read = one_value(
            &mut session,
            case,
            "SELECT note FROM connectivity WHERE id = 1",
        )
        .await;
        assert_eq!(
            read.as_deref(),
            Some("round-trip"),
            "case {case:?}: the row written through the endpoint must read back, got {read:?}"
        );

        // The VALUES a row carries, as the client's own decoder reads them back: a national
        // character literal is the characters it names, a whole number is read as the integer
        // the column holds, and a column the insert named no value for is NULL.
        for statement in [
            "CREATE TABLE kinds (id int, label nvarchar(32), amount bigint, absent nvarchar(16))",
            "INSERT INTO kinds (id, label, amount) VALUES (2, N'national', 9000000000)",
        ] {
            run(&mut session, case, statement).await;
        }
        let rows = session
            .simple_query("SELECT label, amount, absent FROM kinds WHERE id = 2")
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the typed read must run, got {error}"))
            .into_first_result()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the typed read must answer rows, got {error}")
            });
        let answered = rows
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the typed read must answer one row"));
        let read: (Option<&str>, Option<i64>, Option<&str>) =
            (answered.get(0), answered.get(1), answered.get(2));
        assert_eq!(
            read,
            (Some("national"), Some(9_000_000_000), None),
            "case {case:?}: the values the row holds must read back as themselves, got {read:?}"
        );

        // ... and what this session committed is what a SECOND session on the same endpoint
        // reads, which is what makes the endpoint one database rather than one connection.
        let mut second = login(
            &address,
            port,
            MASTER_USER,
            MASTER_PASSWORD,
            MASTER_DATABASE,
            row.encryption,
        )
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the endpoint must admit a second session, got {error}")
        });
        let seen = one_value(
            &mut second,
            case,
            "SELECT note FROM connectivity WHERE id = 1",
        )
        .await;
        assert_eq!(
            seen.as_deref(),
            Some("round-trip"),
            "case {case:?}: a second session must read the committed row, got {seen:?}"
        );
    }

    // Each instance publishes its OWN endpoint: no two of them are the same address.
    let distinct: std::collections::BTreeSet<(String, u16)> = endpoints.iter().cloned().collect();
    assert_eq!(
        distinct.len(),
        endpoints.len(),
        "every instance must publish an endpoint of its own, got {endpoints:?}"
    );
}

/// The number SQL Server refuses a login under, and the sentence it carries: "Login failed for
/// user '%.*ls'." — the number a client branches on to tell a refused credential (permanent)
/// from a server that is not answering yet (retry).
const LOGIN_FAILED_NUMBER: u32 = 18456;
#[tokio::test]
async fn a_credential_that_does_not_admit_a_login_is_refused_by_the_server() {
    let router = emulator();
    let (address, port) = available_instance(&router, "emu-tds-refusal", "sqlserver-ex").await;

    // The rows span what the rule generalises over: the password, the user it is presented
    // for, and the database the login names.
    let refused: &[(&str, &str, &str, &str, u32, String)] = &[
        (
            "a wrong password for the master user",
            MASTER_USER,
            "emu-Secret-98",
            MASTER_DATABASE,
            LOGIN_FAILED_NUMBER,
            format!("Login failed for user '{MASTER_USER}'."),
        ),
        (
            "no password at all",
            MASTER_USER,
            "",
            MASTER_DATABASE,
            LOGIN_FAILED_NUMBER,
            format!("Login failed for user '{MASTER_USER}'."),
        ),
        (
            "a user this instance has no login for",
            "someone-else",
            MASTER_PASSWORD,
            MASTER_DATABASE,
            LOGIN_FAILED_NUMBER,
            "Login failed for user 'someone-else'.".to_string(),
        ),
        (
            "a database this instance does not have",
            MASTER_USER,
            MASTER_PASSWORD,
            "no-such-database",
            4060,
            "Cannot open database \"no-such-database\" requested by the login. The login failed."
                .to_string(),
        ),
    ];
    for (case, user, password, database, number, message) in refused {
        let refusal = login(
            &address,
            port,
            user,
            password,
            database,
            EncryptionLevel::Required,
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("case {case:?}: the endpoint must refuse this login"));
        let tiberius::error::Error::Server(error) = &refusal else {
            panic!("case {case:?}: the refusal must be one the SERVER sent, got {refusal}");
        };
        assert_eq!(
            (error.code(), error.message()),
            (*number, message.as_str()),
            "case {case:?}: expected ({number}, {message:?}), got ({}, {:?})",
            error.code(),
            error.message()
        );
    }

    // ... and the credential that DOES admit it still opens a session on the same endpoint,
    // which is what makes the refusals above the credential's and not the endpoint's.
    let mut session = login(
        &address,
        port,
        MASTER_USER,
        MASTER_PASSWORD,
        MASTER_DATABASE,
        EncryptionLevel::Required,
    )
    .await
    .unwrap_or_else(|error| {
        panic!("the master credential must still be admitted, got {error}")
    });
    let answered = one_value(&mut session, "the admitted login", "SELECT SUSER_SNAME()").await;
    assert_eq!(
        answered.as_deref(),
        Some(MASTER_USER),
        "the admitted session must report the login it was admitted as, got {answered:?}"
    );

    // A refusal whose sentence QUOTES what the client wrote is still one token: the server
    // carries the sentence within the length its own token declares, so a session that asked
    // for a name far longer than that length reads the refusal and goes on using the
    // connection rather than resynchronising on the wrong byte.
    let long_name = "x".repeat(20_000);
    let refused = session
        .simple_query(format!("SELECT note FROM [{long_name}]"))
        .await
        .err();
    assert!(
        refused.is_some(),
        "a statement naming a relation the database does not have must be refused, got none"
    );
    let after = one_value(
        &mut session,
        "the session after an oversized refusal",
        "SELECT SUSER_SNAME()",
    )
    .await;
    assert_eq!(
        after.as_deref(),
        Some(MASTER_USER),
        "the session must still be usable after that refusal, got {after:?}"
    );
}

/// One frame a client has no business sending, written onto the socket byte for byte.
struct Malformed {
    case: &'static str,
    /// The bytes to write, built from the endpoint's own packet form.
    frame: fn() -> Vec<u8>,
    /// Whether the endpoint answers anything at all before it gives up on the connection: a
    /// message type it does not serve is answered with the error that says so, and a frame it
    /// cannot read at all is not answered.
    answered: bool,
}

/// One packet: the 8-byte header this protocol frames every message with, and its payload.
fn packet(kind: u8, status: u8, length: u16, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![kind, status];
    frame.extend_from_slice(&length.to_be_bytes());
    // The server process id, the packet number and the window, as the protocol lays them out.
    frame.extend_from_slice(&[0, 0, 1, 0]);
    frame.extend_from_slice(payload);
    frame
}

/// A well-formed `PRELOGIN` carrying one option: the encryption the client offers.
fn prelogin(encryption: u8) -> Vec<u8> {
    // The option table (one entry plus its terminator), then the value it points at.
    let mut payload = vec![0x01, 0x00, 0x06, 0x00, 0x01, 0xFF, encryption];
    payload.truncate(7);
    packet(
        0x12,
        0x01,
        u16::try_from(8 + payload.len()).unwrap_or(u16::MAX),
        &payload,
    )
}

#[tokio::test]
async fn a_frame_this_protocol_cannot_read_is_refused_and_the_endpoint_serves_the_next_client() {
    let router = emulator();
    let (address, port) = available_instance(&router, "emu-tds-frames", "sqlserver-ex").await;

    // The rows span what a reader of this protocol has to refuse: a packet shorter than its own
    // header, a message whose packets run past the most one message may carry, a message that
    // ends in the middle of itself, a first message that is not the pre-login one, and a
    // message type this endpoint does not serve.
    let table: &[Malformed] = &[
        Malformed {
            case: "a packet whose declared length is shorter than its own header",
            frame: || packet(0x12, 0x01, 4, &[]),
            answered: false,
        },
        Malformed {
            case: "a message whose packets never end",
            // Every packet says another follows it (no end-of-message bit), so the message
            // grows past the most one message may carry.
            frame: || {
                let mut frames = Vec::new();
                for _ in 0..300 {
                    frames.extend_from_slice(&packet(0x12, 0x00, 4096, &[0u8; 4088]));
                }
                frames
            },
            answered: false,
        },
        Malformed {
            case: "a packet that ends in the middle of its own payload",
            frame: || {
                let mut frame = packet(0x12, 0x01, 1024, &[]);
                frame.extend_from_slice(&[0u8; 16]);
                frame
            },
            answered: false,
        },
        Malformed {
            case: "a first message that is not the pre-login one",
            frame: || packet(0x10, 0x01, 8 + 4, &[0u8; 4]),
            answered: false,
        },
        Malformed {
            case: "a login message that ends in the middle of its fields",
            frame: || {
                let mut frames = prelogin(0x02);
                frames.extend_from_slice(&packet(0x10, 0x01, 8 + 12, &[0u8; 12]));
                frames
            },
            answered: true,
        },
        Malformed {
            case: "a message type this endpoint does not serve",
            frame: || {
                let mut frames = prelogin(0x02);
                // A login naming no user at all, which this endpoint refuses, is enough to
                // reach the message phase; the refusal itself is the answer below.
                frames.extend_from_slice(&packet(0x03, 0x01, 8 + 8, &[0u8; 8]));
                frames
            },
            answered: true,
        },
    ];

    for row in table {
        let case = row.case;
        let mut socket = connect_tcp(&address, port).await;
        socket
            .write_all(&(row.frame)())
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the frame must be written, got {error}"));
        // The client says it has finished sending, which is what makes a frame that ends in the
        // middle of itself a frame the server can refuse rather than one it is still waiting
        // for: a half-sent message on an open connection is a client that has not finished.
        socket
            .shutdown()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the client's own close, got {error}"));
        // What the endpoint does with it: it answers what it can answer and then ends the
        // connection, and it does neither of the two things a reader of a hand-written frame
        // must never do — panic, or wait for bytes that are not coming. The read is bounded by
        // a deadline far longer than an answer takes, so a hang fails the case rather than the
        // run.
        let mut answered = Vec::new();
        let read = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            socket.read_to_end(&mut answered),
        )
        .await;
        assert!(
            read.is_ok(),
            "case {case:?}: the endpoint must end the connection rather than wait for bytes \
             that are not coming"
        );
        assert_eq!(
            !answered.is_empty(),
            row.answered,
            "case {case:?}: expected answered={}, got {} bytes",
            row.answered,
            answered.len()
        );
        if row.answered {
            assert_eq!(
                answered.first(),
                Some(&0x04),
                "case {case:?}: what the endpoint answers is a token stream of this protocol, \
                 got {:02x?}",
                answered.first()
            );
        }
    }

    // ... and the endpoint still serves a client that speaks the protocol: a frame nobody could
    // read ends its own connection and nothing else.
    let mut session = login(
        &address,
        port,
        MASTER_USER,
        MASTER_PASSWORD,
        MASTER_DATABASE,
        EncryptionLevel::Required,
    )
    .await
    .unwrap_or_else(|error| {
        panic!("the endpoint must still admit a session after those frames, got {error}")
    });
    let answered = one_value(&mut session, "the session after the frames", "SELECT DB_NAME()").await;
    assert_eq!(
        answered.as_deref(),
        Some(MASTER_DATABASE),
        "the session opened after those frames must serve its statements, got {answered:?}"
    );
}
