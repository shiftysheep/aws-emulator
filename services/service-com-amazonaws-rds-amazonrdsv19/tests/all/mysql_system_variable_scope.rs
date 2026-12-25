// SPDX-License-Identifier: CC0-1.0

//! The SCOPE a MySQL system-variable reference carries, on the read path and on the write path,
//! and what a reference to a variable this server does not have is answered with.
//!
//! RULE under test: **`@@<scope>.<name>` names the variable `<name>`, wherever the reference
//! appears — the scope says WHERE the variable is read or written and is no part of its name — so
//! an assignment in session scope and a read of the bare name are about ONE value, in every
//! spelling MySQL admits (`@@name`, `@@SESSION.name`, `@@LOCAL.name`, and the scope word written
//! in any case). A reference whose name is no system variable of this server is ANSWERED, whatever
//! characters it is written with, and the session goes on serving statements.**
//!
//! The rows span what the rule generalises over: which scope the reference carries, the case it is
//! written in, whether the value is read or assigned, and the characters the name is made of — a
//! name carrying a multibyte character among them, which an unquoted MySQL identifier may contain
//! and which no reading of a reference may read as bytes it does not have.
//!
//! Every statement goes over a real TCP connection to the address and port the control plane
//! published, speaking the MySQL protocol as a stock driver speaks it.

use crate::db_instance_engine_endpoint::{
    available_instance, mysql_login, MySqlSession, Transport, DATABASE, MASTER_PASSWORD,
    MASTER_USER,
};
use crate::db_instances::emulator;

/// One reference, and the value a read of it must answer.
struct Read {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The reference the client reads, as it writes it.
    reference: &'static str,
    /// The value the server must answer for it.
    expected: &'static str,
}

#[tokio::test]
async fn a_scoped_reference_and_a_bare_one_name_one_value() {
    let router = emulator();
    let (address, port) =
        available_instance(&router, "emu-variable-scope-mysql", "mysql", &[]).await;
    let mut session = login("the scoped reference", &address, port).await;
    // The session's own `autocommit` is turned OFF through the system-variable form, in the
    // scope spelling and the case a client may send: every row below then reads the value that
    // one assignment set, whichever spelling it asks with.
    run(
        "the scoped assignment",
        &mut session,
        "SET @@SESSION.autocommit = 0",
    )
    .await;
    // The rows span the spellings a reference to that same variable is written in. MySQL answers
    // a boolean system variable as 0 or 1.
    let rows: &[Read] = &[
        Read {
            case: "the bare reference",
            reference: "@@autocommit",
            expected: "0",
        },
        Read {
            case: "the session scope",
            reference: "@@SESSION.autocommit",
            expected: "0",
        },
        Read {
            case: "its synonym",
            reference: "@@LOCAL.autocommit",
            expected: "0",
        },
        Read {
            case: "the scope word in lower case",
            reference: "@@session.autocommit",
            expected: "0",
        },
    ];
    for Read {
        case,
        reference,
        expected,
    } in rows
    {
        let answered = session
            .query(&format!("SELECT {reference}"))
            .await
            .unwrap_or_else(|refusal| panic!("case {case:?}: {reference} must be read, got {refusal:?}"));
        let value = answered.rows.first().and_then(|row| row.first()).cloned();
        assert_eq!(
            value.flatten().as_deref(),
            Some(*expected),
            "case {case:?}: expected {reference} to read {expected:?}, got {answered:?}"
        );
    }
    // And turning it back on through the same form is read back by the bare reference too.
    run(
        "the scoped assignment that turns it back on",
        &mut session,
        "SET @@LOCAL.autocommit = 1",
    )
    .await;
    let answered = session
        .query("SELECT @@autocommit")
        .await
        .expect("the bare reference must be read");
    let value = answered.rows.first().and_then(|row| row.first()).cloned();
    assert_eq!(
        value.flatten().as_deref(),
        Some("1"),
        "the bare reference must read the value the scoped assignment set, got {answered:?}"
    );
}

/// The references whose NAME is no system variable of this server, including the one carrying a
/// multibyte character: each is answered — served or refused — and neither ends the session.
const UNKNOWN_REFERENCES: &[&str] = &[
    "SELECT @@aaaaé",
    "SET @@aaaaé = 1",
    "SELECT @@globaé",
    "SET @@globaé = 1",
    "SELECT @@sessioné.autocommit",
    "SET @@é = 1",
    "SELECT @@no_such_variable_here",
    "SET @@no_such_variable_here = 1",
];

#[tokio::test]
async fn a_reference_to_a_variable_this_server_does_not_have_is_answered() {
    let router = emulator();
    let (address, port) =
        available_instance(&router, "emu-variable-unknown-mysql", "mysql", &[]).await;
    let mut session = login("an unknown variable", &address, port).await;
    for statement in UNKNOWN_REFERENCES {
        // Served or refused is the server's own answer to give; what the rule requires is that
        // the client gets one.
        let answered = session.query(statement).await;
        let served = match &answered {
            Ok(rows) => format!("served {rows:?}"),
            Err(refusal) => format!("refused {refusal:?}"),
        };
        // ... and that the session is still the session afterwards, which is what a client that
        // sent one such statement goes on to do.
        let still_serving = session
            .query("SELECT 1")
            .await
            .unwrap_or_else(|refusal| {
                panic!("case {statement:?}: the session must go on serving after {served}, got {refusal:?}")
            });
        let value = still_serving.rows.first().and_then(|row| row.first()).cloned();
        assert_eq!(
            value.flatten().as_deref(),
            Some("1"),
            "case {statement:?}: after {served} the session must still answer SELECT 1, got \
             {still_serving:?}"
        );
    }
}

/// Run one statement that must be served.
async fn run(case: &str, session: &mut MySqlSession, sql: &str) {
    session
        .query(sql)
        .await
        .unwrap_or_else(|refusal| panic!("case {case:?}: {sql:?} must run, got {refusal:?}"));
}

/// A session on the published endpoint, as a stock driver opens one.
async fn login(case: &str, address: &str, port: u16) -> MySqlSession {
    mysql_login(
        address,
        port,
        Transport::Plaintext,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("case {case:?}: the published endpoint must admit the master user, got {refusal:?}")
    })
}
