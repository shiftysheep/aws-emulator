// SPDX-License-Identifier: CC0-1.0

//! The server half of the Tabular Data Stream protocol (TDS 7.x) for a DB instance's engine
//! endpoint, which is what the Microsoft SQL Server engines publish.
//!
//! A stock client (the Microsoft drivers, FreeTDS and the clients built on it, a JDBC driver)
//! connects to the published `Endpoint{Address,Port}` and speaks this. What it gets is this
//! emulator's own state: the version the login acknowledgement names is the instance's
//! `EngineVersion`, the login is admitted against the stored DB instance
//! ([`wire_session::admit`]), and every statement of a batch runs against the instance's SQL
//! engine.
//!
//! The order of a connection, which is the protocol's and not this emulator's:
//!
//! 1. the client sends `PRELOGIN` IN THE CLEAR, naming its own version and whether it will
//!    encrypt the session. The server answers — in a packet of the TABULAR RESULT type, which
//!    is how the protocol carries a server's answer to that message — with its version and the
//!    encryption it has settled on: it requires one whenever the instance's parameter group
//!    does (`rds.force_ssl`), and gives one to every client that offers it, since the protocol
//!    encrypts at least the login of such a session;
//! 2. where encryption was settled on, the TLS handshake runs inside `PRELOGIN` packets
//!    ([`framing::HandshakeFraming`]) and the core's own upgrader runs the server side of it;
//!    everything after the handshake is spoken as TLS records on the socket itself;
//! 3. the `LOGIN7` message names the user, the password, the database and the client's own
//!    program. The server checks the password against the stored master credential and
//!    answers `LOGINACK` with the environment the session starts in — or one `ERROR` token
//!    carrying the number a client branches on (18456 for a credential that did not admit the
//!    login) followed by a `DONE` that marks the message failed, and closes;
//! 4. the message phase: a `SQLBatch` is run statement by statement and answered in ONE
//!    message — the column metadata, the rows and a `DONE` per statement — until the client
//!    closes or the engine's run ends under it (a reboot, a stop). An `ATTENTION` is answered
//!    with the acknowledgement the client waits for before it uses the connection again, and a
//!    message this server does not serve — a remote procedure call, a bulk load — with an error
//!    that says so, never with a fabricated success. Every answer is written in packets of the
//!    size the client's own `LOGIN7` asked for;
//! 5. the connection is SHUT DOWN and closed, however the session ended — which on an
//!    encrypted session is the TLS `close_notify` the protocol ends with, the message the
//!    client's own close waits for.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tokio::io::AsyncWriteExt;

use super::sql_engine::{EngineError, EngineErrorKind, InstanceDatabase};
use super::tls_probe::{HandshakeRecord, HandshakeTap};
use super::wire_session::{
    self, LoginRefusal, PasswordProof, SessionContext, SessionFacts, TlsFacts,
};
use super::EngineWire;

pub mod framing;
pub mod tokens;

/// The encryption settlements of the `PRELOGIN` exchange, from the protocol's own list. A
/// settlement of OFF (`0x00`, "encryption is available and off", under which the protocol
/// encrypts the login alone) is not among them: this endpoint answers every client that can
/// encrypt with an encrypted SESSION.
mod encryption {
    /// Encryption is on for the whole session.
    pub const ON: u8 = 0x01;
    /// The sender does not support encryption at all.
    pub const NOT_SUPPORTED: u8 = 0x02;
    /// The sender REQUIRES encryption: a peer that cannot encrypt closes the connection.
    pub const REQUIRED: u8 = 0x03;
}

/// The `PRELOGIN` options this server reads and writes, from the protocol's own list.
mod prelogin_option {
    pub const VERSION: u8 = 0x00;
    pub const ENCRYPTION: u8 = 0x01;
    pub const INSTANCE: u8 = 0x02;
    pub const THREAD_ID: u8 = 0x03;
    pub const MARS: u8 = 0x04;
    /// The byte that ends the option table.
    pub const TERMINATOR: u8 = 0xFF;
}

/// The error numbers this server refuses a login under, from the "Database Engine events and
/// errors" reference:
///
/// * 18456, "Login failed for user '%.*ls'.", the number every credential that did not admit a
///   login is refused under — the one a client branches on to tell a refused credential
///   (permanent) from a server that is not answering yet (retry);
/// * 4060, "Cannot open database \"%.*ls\" requested by the login. The login failed.", for a
///   login naming a database the server does not have;
/// * 6005, "SHUTDOWN is in progress.", which is the server's own refusal of a login when there
///   is no running database engine behind the endpoint to admit it.
const LOGIN_FAILED_NUMBER: u32 = 18456;
const CANNOT_OPEN_DATABASE_NUMBER: u32 = 4060;
const SHUTDOWN_IN_PROGRESS_NUMBER: u32 = 6005;

/// The informational message a server sends when a login put the session in a database:
/// 5701, "Changed database context to '%.*ls'."
const CHANGED_DATABASE_NUMBER: u32 = 5701;

/// The program name the login acknowledgement carries, which is what the server reports
/// itself as.
const SERVER_PROGRAM: &str = "Microsoft SQL Server";

/// The protocol version this server speaks where the client's own `LOGIN7` names none it can
/// read: TDS 7.4, the version of SQL Server 2012 and later.
const TDS_VERSION_7_4: u32 = 0x7400_0004;

/// The packet size the protocol starts a connection with, which is what a client that asked
/// for none — or for a size outside the range the protocol admits — is told the session
/// settled on.
const DEFAULT_PACKET_BYTES: usize = 4096;

/// The TDS wire handler for one DB instance's listener.
pub struct TdsWire {
    context: SessionContext,
}

impl TdsWire {
    /// The handler for the instance `context` names.
    #[must_use]
    pub fn new(context: SessionContext) -> Self {
        Self { context }
    }
}

impl ::emulator_server::NativeHandler for TdsWire {
    fn serve(
        &self,
        conn: ::emulator_server::ListenerConn,
    ) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let context = self.context.clone();
        Box::pin(async move {
            let mut conn = conn;
            // An I/O error is the client's connection going away, which ends the session
            // and nothing else.
            let _ = serve_session(context, &mut conn).await;
            // The ORDERLY end of the connection, whatever ended the session: what is still
            // buffered is written and the stream is SHUT DOWN before it is dropped, which on
            // an encrypted session is the TLS `close_notify` the client's own close waits
            // for.
            let _ = conn.shutdown().await;
        })
    }
}

/// Rolls back whatever a session had not committed when it ends — on every path, including a
/// severed connection — and takes the session out of the endpoint's registry.
///
/// The registry entry goes on the dropping thread, so the next login is counted correctly at
/// once; the ROLLBACK is engine work and goes to the blocking pool
/// ([`wire_session::off_the_async_worker`]), because a drop runs on an async worker and `Drop`
/// cannot await.
struct Session {
    database: Arc<InstanceDatabase>,
    sessions: super::pg_sessions::SessionRegistry,
    connection_id: u32,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.sessions.ended(self.connection_id);
        let engine = Arc::clone(&self.database);
        let connection_id = self.connection_id;
        wire_session::off_the_async_worker(move || {
            let _ = engine.rollback_transaction(connection_id);
        });
    }
}

/// What the client's `LOGIN7` said.
#[derive(Debug, Default)]
struct Login {
    /// The protocol version it asked to speak.
    version: u32,
    /// The packet size it asked for.
    packet_size: u32,
    user: String,
    password: String,
    database: Option<String>,
}

/// What the client's `LOGIN7` settled about the FRAMES and tokens of this session.
#[derive(Debug, Clone, Copy)]
struct Protocol {
    /// Whether a `DONE` token carries its row count in the eight bytes TDS 7.2 and later give
    /// it, rather than the four of the versions before it.
    wide_row_count: bool,
    /// The payload each packet this server writes carries: what the client asked for, which is
    /// the size of the buffer it reads a message into.
    payload_bytes: usize,
}

impl Protocol {
    /// What a session speaks BEFORE its `LOGIN7` has been read: the version this server
    /// speaks, and the packet size the protocol starts every connection with.
    fn initial() -> Self {
        Self {
            wide_row_count: true,
            payload_bytes: framing::MAX_PAYLOAD_BYTES,
        }
    }

    /// What the client's own `LOGIN7` settled. A version this server cannot read is served as
    /// the one it speaks itself, and the packet size is the one the protocol holds a client to:
    /// "the value is in the range 512 to 32,767 bytes" and a client asking for 0 states no
    /// preference, so a size outside that range is the default this connection started on
    /// rather than a frame of no length at all.
    fn of(login: &Login) -> Self {
        Self {
            wide_row_count: login.version == 0 || (login.version >> 24) >= 0x72,
            payload_bytes: negotiated_packet_bytes(login.packet_size)
                .saturating_sub(framing::HEADER_BYTES)
                .max(framing::MIN_PAYLOAD_BYTES),
        }
    }
}

/// The packet size a session settles on, from the one its `LOGIN7` asked for: a size inside the
/// range the protocol publishes (`MIN_PACKET_BYTES` to `MAX_PACKET_BYTES`) is the client's own,
/// and every other value — 0, which states no preference, and anything outside the range — is
/// the size the protocol starts a connection with.
///
/// The ONE reading of that field: it is both what the server's `ENVCHANGE` reports the session
/// settled on and what every packet it writes is framed under, so the two cannot disagree.
fn negotiated_packet_bytes(asked: u32) -> usize {
    match usize::try_from(asked) {
        Ok(asked) if (MIN_PACKET_BYTES..=MAX_PACKET_BYTES).contains(&asked) => asked,
        _ => DEFAULT_PACKET_BYTES,
    }
}

/// The packet sizes the protocol admits: "the value is in the range 512 to 32,767 bytes".
const MIN_PACKET_BYTES: usize = 512;
const MAX_PACKET_BYTES: usize = 32_767;

/// One connection, from its `PRELOGIN` to its last packet.
///
/// The connection is BORROWED: the stream the session ends on is the one the caller shuts
/// down, which on an encrypted session is the upgraded stream rather than the plaintext one it
/// started as.
async fn serve_session(
    context: SessionContext,
    conn: &mut ::emulator_server::ListenerConn,
) -> std::io::Result<()> {
    let connection_id = context.take_connection_id();
    let Some(served) = context.session_facts().await else {
        // No database behind this listener any more: the server's own refusal of a login it
        // has no engine for is the honest answer, sent as the first token stream the client
        // reads.
        return write_login_failure(
            conn,
            Protocol::initial(),
            SHUTDOWN_IN_PROGRESS_NUMBER,
            "SHUTDOWN is in progress.",
            "",
        )
        .await;
    };
    let wire_session::ServedSession {
        facts,
        database: database_handle,
    } = served;

    // 1. The pre-login exchange, in the clear.
    let Some(message) = framing::read_message(conn).await? else {
        return Ok(());
    };
    if message.kind != framing::message::PRELOGIN {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "a session of this protocol opens with its pre-login message",
        ));
    }
    let offered = prelogin_encryption(&message.payload).unwrap_or(encryption::NOT_SUPPORTED);
    let settled = settled_encryption(offered, facts.requires_secure_transport);
    framing::write_message(
        conn,
        framing::message::TABULAR_RESULT,
        &prelogin_answer(settled, &facts.server_version),
    )
    .await?;
    // A client that will not encrypt a session this instance's parameter group requires an
    // encrypted one for is told so by the settlement itself — the protocol negotiates
    // encryption here and nowhere else — and the connection ends: there is no login to admit
    // on it. This is the refusal [`wire_session::precheck`] names
    // ([`LoginRefusal::PlaintextRefused`]), made where this protocol makes it.
    if settled == encryption::REQUIRED {
        wire_session::record_refused_login(&facts, &LoginRefusal::PlaintextRefused);
        return Ok(());
    }

    // 2. The TLS handshake, inside this protocol's own packets.
    let mut tls: Option<TlsFacts> = None;
    if settled == encryption::ON {
        let record = HandshakeRecord::default();
        let wrapping = Arc::new(AtomicBool::new(true));
        // The handshake runs on the connection ITSELF, so it is taken out of the caller's
        // place for the one statement that wraps it and the upgraded stream is put back
        // there: everything after this, the session's own close included, is spoken on the
        // upgraded stream.
        let plaintext = std::mem::replace(conn, wire_session::no_connection());
        let framed = framing::HandshakeFraming::new(
            plaintext,
            Arc::clone(&wrapping),
            record.clone(),
        );
        let tapped: ::emulator_server::ListenerConn =
            Box::new(HandshakeTap::new(framed, record.clone()));
        let (upgraded, _alpn) = context.upgrader.accept(tapped, None).await?;
        // The handshake is through, so the framing comes off: the client speaks TLS records
        // on the socket from here on, and so does this server.
        wrapping.store(false, std::sync::atomic::Ordering::Relaxed);
        *conn = upgraded;
        tls = Some(record.negotiated());
    }

    // 3. The login.
    let Some(message) = framing::read_message(conn).await? else {
        return Ok(());
    };
    if message.kind != framing::message::LOGIN7 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "a session of this protocol logs in with its login message",
        ));
    }
    let login = login7(&message.payload);
    let protocol = Protocol::of(&login);
    let encrypted = tls.is_some();
    if let Err(refusal) = wire_session::precheck(&facts, encrypted) {
        wire_session::record_refused_login(&facts, &refusal);
        let (number, message) = refusal_sentence(&refusal, &login.user);
        return write_login_failure(conn, protocol, number, &message, &facts.identifier).await;
    }
    let proof = PasswordProof::Cleartext(&login.password);
    let iam = context.iam_login(
        &facts,
        &database_handle,
        &login.user,
        login.database.as_deref(),
    );
    let database = match wire_session::admit(
        &facts,
        &login.user,
        login.database.as_deref(),
        encrypted,
        &proof,
        Some(&iam),
        Some(&database_handle),
    ) {
        Ok(database) => database,
        Err(refusal) => {
            wire_session::record_refused_login(&facts, &refusal);
            let (number, message) = refusal_sentence(&refusal, &login.user);
            return write_login_failure(conn, protocol, number, &message, &facts.identifier)
                .await;
        }
    };

    // 4. The session is open.
    let mut session_facts = opened_session(&facts, &context, &login, database, connection_id, tls);
    let _session = Session {
        database: Arc::clone(&database_handle),
        sessions: context.sessions.clone(),
        connection_id,
    };
    context.sessions.admitted(super::pg_sessions::LiveSession {
        pid: connection_id,
        user: session_facts.user.clone(),
        database: session_facts.database.clone(),
        application_name: String::new(),
        client_address: facts.endpoint_host.clone(),
        backend_start: super::pg_server::timestamptz_text(
            super::engine_time::now_epoch_seconds(),
        ),
        state_since: super::engine_time::now_epoch_seconds(),
        state: super::pg_sessions::STATE_IDLE.to_string(),
        thread_state: String::new(),
        query: String::new(),
        query_start: None,
    });
    let mut answer = login_answer(&facts, &login, &session_facts);
    tokens::done(&mut answer, false, false, None, protocol.wide_row_count);
    framing::write_message_sized(
        conn,
        framing::message::TABULAR_RESULT,
        &answer,
        protocol.payload_bytes,
    )
    .await?;

    // 5. The message phase.
    let mut generation = context.generation.clone();
    // The engine's run as it is NOW is what this session serves under: marking the current
    // value seen is what makes the wait below fire on the NEXT change (the reboot or stop
    // that ends this session) rather than on one that happened before it opened.
    let _ = generation.borrow_and_update();
    loop {
        let message = tokio::select! {
            // The engine's run ended under this session: a reboot or a stop severs it,
            // which the protocol reports as the server going away before the socket closes.
            _ = generation.changed() => {
                let mut answer = Vec::new();
                tokens::message(
                    &mut answer,
                    &tokens::ServerMessage {
                        error: true,
                        number: SHUTDOWN_IN_PROGRESS_NUMBER,
                        state: 1,
                        class: tokens::CLASS_USER_ERROR,
                        text: "SHUTDOWN is in progress.",
                        server: &facts.identifier,
                        line: 1,
                    },
                );
                tokens::done(&mut answer, false, true, None, protocol.wide_row_count);
                let _ = framing::write_message_sized(
                    conn,
                    framing::message::TABULAR_RESULT,
                    &answer,
                    protocol.payload_bytes,
                )
                .await;
                return Ok(());
            }
            message = framing::read_message(conn) => message?,
        };
        let Some(message) = message else {
            return Ok(());
        };
        // Another session of this endpoint has ENDED this one (`KILL`): a server that kills a
        // connection closes it without answering, which is what the killed client reports as
        // the server going away in the middle of its statement.
        if context.sessions.is_killed(connection_id) {
            return Ok(());
        }
        match message.kind {
            framing::message::SQL_BATCH => {
                let sql = batch_statement(&message.payload);
                serve_batch(
                    conn,
                    &context,
                    &database_handle,
                    &mut session_facts,
                    protocol,
                    &sql,
                )
                .await?;
                if context.sessions.is_killed(connection_id) {
                    return Ok(());
                }
            }
            // The client asked the server to stop what it is running. Nothing of this
            // endpoint runs past the message that asked for it — a statement is answered
            // before the next message is read — so the acknowledgement the protocol asks for
            // is the whole answer: a `DONE` carrying the bit that says it answers an
            // attention, which is what the client waits for before it uses the connection
            // again.
            framing::message::ATTENTION => {
                let mut answer = Vec::new();
                tokens::attention_ack(&mut answer, protocol.wide_row_count);
                framing::write_message_sized(
                    conn,
                    framing::message::TABULAR_RESULT,
                    &answer,
                    protocol.payload_bytes,
                )
                .await?;
            }
            // Every other message is one this endpoint does not serve: a remote procedure
            // call, a bulk load of rows, a transaction manager request. Each is answered with
            // an error that says so rather than with a success nothing ran.
            other => {
                let mut answer = Vec::new();
                tokens::message(
                    &mut answer,
                    &tokens::ServerMessage {
                        error: true,
                        number: SERVER_MESSAGE_NUMBER,
                        state: 1,
                        class: tokens::CLASS_USER_ERROR,
                        text: &format!(
                            "This endpoint serves SQL batches; it does not serve messages of \
                             type {other}."
                        ),
                        server: &facts.identifier,
                        line: 1,
                    },
                );
                tokens::done(&mut answer, false, true, None, protocol.wide_row_count);
                framing::write_message_sized(
                    conn,
                    framing::message::TABULAR_RESULT,
                    &answer,
                    protocol.payload_bytes,
                )
                .await?;
            }
        }
    }
}

/// The session one admitted login opens: who is connected, to which database, over what, and
/// the facts of the resource its statements run against.
///
/// Written beside the connection rather than inside it, so the state a session carries is
/// assembled once by its own body instead of inside the connection's.
fn opened_session(
    facts: &wire_session::InstanceFacts,
    context: &SessionContext,
    login: &Login,
    database: String,
    connection_id: u32,
    tls: Option<TlsFacts>,
) -> SessionFacts {
    SessionFacts {
        wire: EngineWire::Tds,
        identifier: facts.identifier.clone(),
        user: login.user.clone(),
        database,
        connection_id,
        tls,
        server_version: facts.server_version.clone(),
        engine: facts.engine.clone(),
        requires_secure_transport: facts.requires_secure_transport,
        settings: std::collections::BTreeMap::new(),
        databases: facts.databases.clone(),
        endpoint_host: facts.endpoint_host.clone(),
        server_host: facts.server_host.clone(),
        server_port: facts.server_port,
        read_only: facts.read_only,
        runtime: facts.runtime.clone(),
        sessions: context.sessions.clone(),
        insert_id: super::mysql_insert_id::SessionInsertId::default(),
        diagnostics: super::mysql_diagnostics::SessionDiagnostics::default(),
        data_source_id: facts.data_source_id.clone(),
        server_id: facts.server_id.clone(),
        activity: context.activity.clone(),
        lock_wait: super::activity_samples::StatementWaitClock::default(),
        timed_wait: super::activity_samples::StatementWaitClock::default(),
        time_zone: SessionFacts::opening_time_zone(EngineWire::Tds, &facts.runtime),
        aborted: super::pg_aborted_transaction::AbortedTransaction::default(),
    }
}

/// The tokens a client reads when its login is admitted: the database the session is in, the
/// message that says so, the packet size it settled on and the acknowledgement naming the
/// server and the protocol version. The `DONE` that ends the answer is the caller's.
fn login_answer(
    facts: &wire_session::InstanceFacts,
    login: &Login,
    session: &SessionFacts,
) -> Vec<u8> {
    let mut answer = Vec::new();
    tokens::database_change(&mut answer, &session.database, "");
    tokens::message(
        &mut answer,
        &tokens::ServerMessage {
            error: false,
            number: CHANGED_DATABASE_NUMBER,
            state: 2,
            class: tokens::CLASS_INFORMATIONAL,
            text: &format!("Changed database context to '{}'.", session.database),
            server: &facts.identifier,
            line: 1,
        },
    );
    tokens::packet_size_change(&mut answer, negotiated_packet_bytes(login.packet_size));
    tokens::login_ack(
        &mut answer,
        match login.version {
            0 => TDS_VERSION_7_4,
            asked => asked,
        },
        SERVER_PROGRAM,
        server_build(&facts.server_version),
    );
    answer
}

/// The number a message of the SERVER's own carries where SQL Server catalogues no condition
/// of its own for it: 50000, the first number a message that is not one of the engine's own
/// conditions takes ("error numbers for user-defined error messages ... must be greater than
/// 50000"). What this endpoint answers a message it does not serve with, and what the
/// messages a statement produced beside its answer are sent under.
const SERVER_MESSAGE_NUMBER: u32 = 50_000;

/// Write one `ERROR` token refusing a login, and the `DONE` that marks the message failed.
async fn write_login_failure(
    conn: &mut ::emulator_server::ListenerConn,
    protocol: Protocol,
    number: u32,
    text: &str,
    server: &str,
) -> std::io::Result<()> {
    let mut answer = Vec::new();
    tokens::message(
        &mut answer,
        &tokens::ServerMessage {
            error: true,
            number,
            state: 1,
            class: tokens::CLASS_USER_ERROR,
            text,
            server,
            line: 1,
        },
    );
    tokens::done(&mut answer, false, true, None, protocol.wide_row_count);
    framing::write_message_sized(
        conn,
        framing::message::TABULAR_RESULT,
        &answer,
        protocol.payload_bytes,
    )
    .await
}

/// The number and the sentence a refused login is answered with.
///
/// SQL Server has ONE sentence for a credential that did not admit a login, whichever
/// authentication it was checked by: "Login failed for user '%.*ls'.", under the number a
/// client branches on (18456). A login naming a database the server does not have is refused
/// under its own number, and a login with no running engine behind the endpoint under the
/// server's own refusal.
fn refusal_sentence(refusal: &LoginRefusal, user: &str) -> (u32, String) {
    match refusal {
        LoginRefusal::NotRunning { .. } => (
            SHUTDOWN_IN_PROGRESS_NUMBER,
            "SHUTDOWN is in progress.".to_string(),
        ),
        LoginRefusal::UnknownDatabase { database } => (
            CANNOT_OPEN_DATABASE_NUMBER,
            format!(
                "Cannot open database \"{database}\" requested by the login. The login failed."
            ),
        ),
        LoginRefusal::PlaintextRefused
        | LoginRefusal::ProxyTlsRequired
        | LoginRefusal::AuthenticationFailed { .. } => (
            LOGIN_FAILED_NUMBER,
            format!("Login failed for user '{user}'."),
        ),
    }
}

/// What the server settles the session's encryption on, from what the client offered and
/// whether this instance's parameter group requires an encrypted session.
///
/// An instance whose `rds.force_ssl` is on REQUIRES one, which is what a server with forced
/// encryption answers; otherwise every client that can encrypt gets an encrypted session —
/// the protocol encrypts at least the login of a session negotiated OFF, so a server that can
/// encrypt answers a client offering it with `ON` — and a client that cannot encrypt at all is
/// told so and logs in in the clear.
fn settled_encryption(offered: u8, required: bool) -> u8 {
    match (offered, required) {
        (encryption::NOT_SUPPORTED, true) => encryption::REQUIRED,
        (encryption::NOT_SUPPORTED, false) => encryption::NOT_SUPPORTED,
        (_, _) => encryption::ON,
    }
}

/// The encryption the client offered in its `PRELOGIN`, read out of that message's option
/// table, or `None` for a message that carries no such option.
fn prelogin_encryption(payload: &[u8]) -> Option<u8> {
    let mut at = 0usize;
    while let Some(&token) = payload.get(at) {
        if token == prelogin_option::TERMINATOR {
            return None;
        }
        let offset = usize::from(u16::from_be_bytes([
            *payload.get(at + 1)?,
            *payload.get(at + 2)?,
        ]));
        let length = usize::from(u16::from_be_bytes([
            *payload.get(at + 3)?,
            *payload.get(at + 4)?,
        ]));
        if token == prelogin_option::ENCRYPTION && length >= 1 {
            return payload.get(offset).copied();
        }
        at += 5;
    }
    None
}

/// The server's `PRELOGIN` answer: the version it reports for itself, the encryption it
/// settled on, the instance it is (none: an Amazon RDS DB instance serves the default
/// instance), its own thread id and whether it serves multiple active result sets.
fn prelogin_answer(settled: u8, server_version: &str) -> Vec<u8> {
    let (major, minor, build) = server_build(server_version);
    let version = {
        let mut bytes = vec![major, minor];
        bytes.extend_from_slice(&build.to_be_bytes());
        // The sub-build, which this server does not report one of.
        bytes.extend_from_slice(&0u16.to_be_bytes());
        bytes
    };
    let values: [(u8, Vec<u8>); 5] = [
        (prelogin_option::VERSION, version),
        (prelogin_option::ENCRYPTION, vec![settled]),
        // The named instance the client reached, as a NUL-terminated name: the default
        // instance, which is what an Amazon RDS DB instance publishes.
        (prelogin_option::INSTANCE, vec![0]),
        (prelogin_option::THREAD_ID, 0u32.to_be_bytes().to_vec()),
        // Multiple active result sets are off: this endpoint serves one answer at a time.
        (prelogin_option::MARS, vec![0]),
    ];
    // The table of options comes first, each naming where its value is; the values follow it.
    let table_bytes = values.len() * 5 + 1;
    let mut table = Vec::with_capacity(table_bytes);
    let mut body = Vec::new();
    for (token, value) in &values {
        let offset = u16::try_from(table_bytes + body.len()).unwrap_or(u16::MAX);
        let length = u16::try_from(value.len()).unwrap_or(u16::MAX);
        table.push(*token);
        table.extend_from_slice(&offset.to_be_bytes());
        table.extend_from_slice(&length.to_be_bytes());
        body.extend_from_slice(value);
    }
    table.push(prelogin_option::TERMINATOR);
    table.extend_from_slice(&body);
    table
}

/// The version numbers the server reports for itself, read from the instance's
/// `EngineVersion` (`15.00.4316.3.v1` is major 15, minor 0, build 4316).
fn server_build(server_version: &str) -> (u8, u8, u16) {
    let mut parts = server_version.split('.');
    let major = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    let build = parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
    (major, minor, build)
}

/// Read a `LOGIN7` message: the version and packet size the client asked for, and the user,
/// password and database it named.
///
/// Every one of those is a (offset, length) pair into the message, counted in CHARACTERS of
/// the UCS-2 the protocol writes text in. The password is obfuscated rather than encrypted —
/// each byte has its nibbles swapped and is exclusive-ored with `0xA5` — which is undone here;
/// what protects it on the wire is the session's own encryption.
fn login7(payload: &[u8]) -> Login {
    /// Where the fixed part of the message ends and the (offset, length) pairs start.
    const PAIRS_AT: usize = 36;
    /// Which pair each field is, counted from there.
    const USER_NAME: usize = 1;
    const PASSWORD: usize = 2;
    const DATABASE: usize = 8;

    let read_u32 = |at: usize| -> u32 {
        u32::from_le_bytes([
            *payload.get(at).unwrap_or(&0),
            *payload.get(at + 1).unwrap_or(&0),
            *payload.get(at + 2).unwrap_or(&0),
            *payload.get(at + 3).unwrap_or(&0),
        ])
    };
    let pair = |index: usize| -> (usize, usize) {
        let at = PAIRS_AT + index * 4;
        let offset = usize::from(u16::from_le_bytes([
            *payload.get(at).unwrap_or(&0),
            *payload.get(at + 1).unwrap_or(&0),
        ]));
        let characters = usize::from(u16::from_le_bytes([
            *payload.get(at + 2).unwrap_or(&0),
            *payload.get(at + 3).unwrap_or(&0),
        ]));
        (offset, characters)
    };
    let text = |index: usize| -> String {
        let (offset, characters) = pair(index);
        read_ucs2(payload, offset, characters)
    };
    let password = {
        let (offset, characters) = pair(PASSWORD);
        let deobfuscated: Vec<u8> = payload
            .get(offset..offset + characters.saturating_mul(2))
            .unwrap_or_default()
            .iter()
            .map(|byte| (byte ^ 0xA5).rotate_left(4))
            .collect();
        String::from_utf16_lossy(
            &deobfuscated
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect::<Vec<u16>>(),
        )
    };
    let database = text(DATABASE);
    Login {
        version: read_u32(4),
        packet_size: read_u32(8),
        user: text(USER_NAME),
        password,
        database: (!database.is_empty()).then_some(database),
    }
}

/// `characters` UCS-2 characters of `payload`, read from the byte `offset`.
fn read_ucs2(payload: &[u8], offset: usize, characters: usize) -> String {
    let bytes = payload
        .get(offset..offset + characters.saturating_mul(2))
        .unwrap_or_default();
    String::from_utf16_lossy(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect::<Vec<u16>>(),
    )
}

/// The SQL of a `SQLBatch` message: the headers the protocol puts in front of it, where the
/// client sent them, and then the statement text in UCS-2.
///
/// A TDS 7.2 and later client prefixes every such message with a block of headers — the
/// transaction the batch runs in, how many requests are outstanding — whose own total length
/// is the first four bytes. Those bytes are a length only where they REALLY are one: the first
/// character of a statement is UCS-2, whose second byte is zero, so a text that starts with
/// one reads as a length far past the message.
fn batch_statement(payload: &[u8]) -> String {
    let total = u32::from_le_bytes([
        *payload.first().unwrap_or(&0),
        *payload.get(1).unwrap_or(&0),
        *payload.get(2).unwrap_or(&0),
        *payload.get(3).unwrap_or(&0),
    ]);
    let at = match usize::try_from(total) {
        Ok(total) if (4..=payload.len()).contains(&total) => total,
        _ => 0,
    };
    read_ucs2(payload, at, payload.len().saturating_sub(at) / 2)
}

/// Serve one `SQLBatch`: run its statements one after another and answer them in ONE message
/// — the column metadata, the rows and a `DONE` per statement — stopping at the first one the
/// engine refused.
///
/// One message for the whole batch, because that is what the protocol answers a message with: a
/// client reads packets until the one whose status says the message has ended, and the `DONE`
/// of every statement but the last carries the bit that says another answer follows it.
async fn serve_batch(
    conn: &mut ::emulator_server::ListenerConn,
    context: &SessionContext,
    database: &Arc<InstanceDatabase>,
    facts: &mut SessionFacts,
    protocol: Protocol,
    sql: &str,
) -> std::io::Result<()> {
    let mut stream = Vec::new();
    let statements = match wire_session::split_statements(facts.wire, sql) {
        Ok(statements) => statements,
        Err(error) => {
            statement_error_tokens(&mut stream, facts, protocol, &error);
            return write_answer(conn, protocol, &stream).await;
        }
    };
    if statements.is_empty() {
        tokens::done(&mut stream, false, false, None, protocol.wide_row_count);
        return write_answer(conn, protocol, &stream).await;
    }
    let count = statements.len();
    for (index, statement) in statements.into_iter().enumerate() {
        let last = index + 1 == count;
        // What this session is doing NOW, which is what the session list reports: it is
        // running this statement until it answers.
        context.sessions.running(
            facts.connection_id,
            &statement,
            super::pg_server::timestamptz_text(super::engine_time::now_epoch_seconds()),
        );
        // The instance's engine runtime as it is NOW, so a parameter group a caller modifies
        // under a live session is what this statement runs against — and so is the endpoint's
        // write role, which a failover moves.
        if let Some((runtime, read_only)) = context.engine_now() {
            facts.runtime = runtime;
            facts.read_only = read_only;
        }
        let answered = {
            let database = Arc::clone(database);
            let session = facts.clone();
            let statement = statement.clone();
            tokio::task::spawn_blocking(move || {
                wire_session::run_statement(&database, &session, &statement, &[])
            })
            .await
            .map_err(|error| std::io::Error::other(error.to_string()))?
        };
        context.sessions.idle(facts.connection_id);
        // Another session ENDED this one while its statement was running (`KILL`): a server
        // that kills a connection closes it without answering.
        if context.sessions.is_killed(facts.connection_id) {
            return Ok(());
        }
        let answer = match answered {
            Ok(answer) => answer,
            Err(error) => {
                // A refused statement is a line of the engine's ERROR LOG, which a resource
                // with that log exported streams to CloudWatch Logs
                // ([`super::log_export`]), after the lines the statement produced before it
                // failed.
                let mut lines = error.lines_logged().to_vec();
                lines.push(super::log_export::LogLine::of_refusal(&error));
                super::log_export::export(context, facts, &lines).await;
                // SQL Server ends a batch at the statement its engine refused: the rest of
                // it does not run.
                statement_error_tokens(&mut stream, facts, protocol, &error);
                return write_answer(conn, protocol, &stream).await;
            }
        };
        if !answer.log_lines.is_empty() {
            super::log_export::export(context, facts, &answer.log_lines).await;
        }
        if let Some((name, value)) = answer.setting_changed.clone() {
            facts.settings.insert(name, value);
        }
        if let Some(reset) = answer.settings_reset.clone() {
            match reset {
                wire_session::SettingsReset::Named(name) => {
                    facts.settings.remove(&name);
                }
                wire_session::SettingsReset::All => facts.settings.clear(),
            }
        }
        if let Some(database) = answer.database_changed.clone() {
            facts.database = database;
        }
        // A statement that created or dropped a database changed what this session may name.
        if answer.databases_changed {
            facts.databases = database.database_names();
        }
        // What the source has COMMITTED is what its read replicas hold, and what its
        // CONTINUOUS BACKUP records a recovery point of: carried over once the statement is
        // through and the session has no transaction still open.
        if super::replication::publishes_changes(&answer.verb)
            && !database.in_transaction(facts.connection_id)
        {
            super::replication::apply_to_read_replicas(&context.state, &context.target, database)
                .await;
            super::continuous_backup::record_committed_state(
                &context.state,
                &context.target,
                database,
            )
            .await;
        }
        // What the server had to say about the statement beside its answer.
        for notice in &answer.notices {
            tokens::message(
                &mut stream,
                &tokens::ServerMessage {
                    error: false,
                    number: SERVER_MESSAGE_NUMBER,
                    state: 1,
                    class: tokens::CLASS_INFORMATIONAL,
                    text: &notice.message,
                    server: &facts.identifier,
                    line: 1,
                },
            );
        }
        let result = &answer.result;
        if result.columns.is_empty() {
            // A statement that answers no rows reports how many it changed, which is what the
            // client reads back as its row count.
            tokens::done(
                &mut stream,
                !last,
                false,
                Some(result.affected),
                protocol.wide_row_count,
            );
        } else {
            let wires: Vec<tokens::ColumnWire> = result
                .columns
                .iter()
                .enumerate()
                .map(|(index, column)| {
                    tokens::column_wire(column, result.rows.iter().filter_map(|row| row.get(index)))
                })
                .collect();
            tokens::column_metadata(&mut stream, &result.columns, &wires);
            for row in &result.rows {
                tokens::row(&mut stream, row, &wires);
            }
            let rows = u64::try_from(result.rows.len()).unwrap_or_default();
            tokens::done(
                &mut stream,
                !last,
                false,
                Some(rows),
                protocol.wide_row_count,
            );
        }
    }
    write_answer(conn, protocol, &stream).await
}

/// Write one whole answer of the server: a token stream, in a message of the TABULAR RESULT
/// type, under the packet size this session settled on.
async fn write_answer(
    conn: &mut ::emulator_server::ListenerConn,
    protocol: Protocol,
    stream: &[u8],
) -> std::io::Result<()> {
    framing::write_message_sized(
        conn,
        framing::message::TABULAR_RESULT,
        stream,
        protocol.payload_bytes,
    )
    .await
}

/// The `ERROR` token a refused statement is reported with, and the `DONE` that marks the
/// message failed, appended to the answer being built.
fn statement_error_tokens(
    stream: &mut Vec<u8>,
    facts: &SessionFacts,
    protocol: Protocol,
    error: &EngineError,
) {
    let (number, class) = error
        .tds_error
        .unwrap_or_else(|| statement_error(error.kind));
    tokens::message(
        stream,
        &tokens::ServerMessage {
            error: true,
            number,
            state: 1,
            class,
            text: &error.message,
            server: &facts.identifier,
            line: 1,
        },
    );
    tokens::done(stream, false, true, None, protocol.wide_row_count);
}

/// The error number and severity class a failed statement is reported under.
///
/// Source: the conditions of the "Database Engine events and errors" reference, which is what
/// a client branches on: 102 for a statement the engine cannot parse, 208 for a name it does
/// not define, 2627 for a row a unique or primary-key constraint refused, 515 for a NULL in a
/// column that does not take one, 547 for a row a check or foreign-key constraint refused,
/// 1205 for a transaction chosen as a deadlock victim, 1222 for a lock that could not be
/// taken, 3960 for a transaction whose reads another's writes cannot be ordered against, 8134
/// for a division by zero, 8115 for a value outside its type's range, 245 for a value that is
/// no value of the type it is read as, 229 for an object the session may not reach, 3906 for a
/// write on a read-only database, 2714 for an object that is already there, 3930 for a
/// statement of a transaction a failure has already ended, 1105 for a database with no room
/// left, and 50000 — the first number a message of the server's own carries — for the
/// conditions SQL Server catalogues none of its own for.
fn statement_error(kind: EngineErrorKind) -> (u32, u8) {
    match kind {
        EngineErrorKind::Syntax => (102, 15),
        EngineErrorKind::UndefinedObject => (208, 16),
        EngineErrorKind::UndefinedDatabase => (911, 16),
        EngineErrorKind::UniqueViolation => (2627, 14),
        EngineErrorKind::NotNullViolation => (515, 16),
        EngineErrorKind::CheckViolation | EngineErrorKind::ForeignKeyViolation => (547, 16),
        EngineErrorKind::Deadlock => (1205, 13),
        EngineErrorKind::LockNotAvailable | EngineErrorKind::LockWaitTimeout => (1222, 16),
        EngineErrorKind::SerializationFailure => (3960, 16),
        EngineErrorKind::DivisionByZero => (8134, 16),
        EngineErrorKind::NumericValueOutOfRange => (8115, 16),
        EngineErrorKind::DataError | EngineErrorKind::InvalidTextRepresentation => (245, 16),
        EngineErrorKind::InsufficientPrivilege => (229, 14),
        EngineErrorKind::ReadOnlySqlTransaction => (3906, 16),
        EngineErrorKind::DuplicateObject => (2714, 16),
        EngineErrorKind::InFailedTransaction => (3930, 16),
        EngineErrorKind::DiskFull => (1105, 17),
        EngineErrorKind::ObjectInUse
        | EngineErrorKind::Cancelled
        | EngineErrorKind::LimitExceeded
        | EngineErrorKind::FeatureNotSupported
        | EngineErrorKind::Internal => (SERVER_MESSAGE_NUMBER, 16),
    }
}
