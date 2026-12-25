// SPDX-License-Identifier: CC0-1.0

//! What a MySQL session's `autocommit` mode decides about the writes it has already made, as a
//! client drives it over the served endpoint's own wire.
//!
//! RULE under test: **a statement a MySQL session runs while `autocommit` is ON commits on its
//! own, so a `ROLLBACK` after it ends no transaction and undoes nothing; a session that turned
//! the mode OFF (`SET autocommit = 0`) "always has a transaction open", so its writes are its
//! own until that transaction ends — and turning the mode back ON ends it by COMMITTING, which
//! MySQL lists among the statements that cause an implicit commit, "if the value is not already
//! 1". Every spelling MySQL admits for an assignment in SESSION scope sets the same variable.**
//!
//! The rows span what the rule generalises over: whether the mode was ever turned off, what ends
//! the transaction a session with it off has open (nothing, an explicit `COMMIT`, a `ROLLBACK`,
//! and the assignment that turns the mode back on), the spelling the assignment is written in
//! (`SET <name>`, `SET SESSION <name>`, `SET @@SESSION.<name>`), and a transaction the session
//! opened ITSELF while the mode was already on — which that assignment does not end, because there
//! is no mode to turn on. Each row runs on a session and a row of its own, over a real TCP
//! connection to the address and port the control plane published, so what is driven is the
//! endpoint a stock driver connects to.

use crate::db_instance_engine_endpoint::{
    available_instance, mysql_login, MySqlSession, Transport, DATABASE, MASTER_PASSWORD,
    MASTER_USER,
};
use crate::db_instances::emulator;

/// The value every row's own table row starts out holding.
const ORIGINAL: &str = "original";

/// The value its `UPDATE` writes.
const WRITTEN: &str = "committed";

/// One autocommit case: the statements the client sends after its `UPDATE`, and the value the
/// row holds once they are through.
struct Case {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// What the session sends BEFORE the update — the assignment that puts it in the mode under
    /// test, in the spelling this row is about, and nothing for a session that leaves the
    /// server's own default (`autocommit` is ON) alone.
    before: &'static [&'static str],
    /// What it sends AFTER the update.
    after: &'static [&'static str],
    /// The value the row then holds, read back by the session itself.
    expected: &'static str,
    /// The value ANOTHER session reads for it then: the same value for everything the writer
    /// committed, and the value before the update while the write is still inside a transaction
    /// only the writer can see.
    expected_elsewhere: &'static str,
}

/// The cases, run against every engine of the MySQL family.
const CASES: &[Case] = &[
    Case {
        case: "autocommit left on, then rolled back",
        before: &[],
        after: &["ROLLBACK"],
        expected: WRITTEN,
        expected_elsewhere: WRITTEN,
    },
    Case {
        case: "autocommit turned on explicitly, then rolled back",
        before: &["SET autocommit = 1"],
        after: &["ROLLBACK"],
        expected: WRITTEN,
        expected_elsewhere: WRITTEN,
    },
    Case {
        case: "autocommit off and rolled back",
        before: &["SET autocommit = 0"],
        after: &["ROLLBACK"],
        expected: ORIGINAL,
        expected_elsewhere: ORIGINAL,
    },
    Case {
        case: "autocommit off and committed",
        before: &["SET autocommit = 0"],
        after: &["COMMIT", "ROLLBACK"],
        expected: WRITTEN,
        expected_elsewhere: WRITTEN,
    },
    Case {
        case: "autocommit off, then turned back on before the rollback",
        before: &["SET autocommit = 0"],
        after: &["SET autocommit = 1", "ROLLBACK"],
        expected: WRITTEN,
        expected_elsewhere: WRITTEN,
    },
    Case {
        case: "the same, in the scope-word spelling",
        before: &["SET SESSION autocommit = 0"],
        after: &["SET SESSION autocommit = 1", "ROLLBACK"],
        expected: WRITTEN,
        expected_elsewhere: WRITTEN,
    },
    Case {
        case: "the same, in the system-variable spelling",
        before: &["SET @@SESSION.autocommit = 0"],
        after: &["SET @@SESSION.autocommit = 1", "ROLLBACK"],
        expected: WRITTEN,
        expected_elsewhere: WRITTEN,
    },
    Case {
        case: "autocommit off with nothing ending the transaction",
        before: &["SET autocommit = 0"],
        after: &[],
        expected: WRITTEN,
        expected_elsewhere: ORIGINAL,
    },
    Case {
        case: "a transaction the session opened itself while autocommit was already on",
        before: &["START TRANSACTION"],
        after: &["SET autocommit = 1", "ROLLBACK"],
        expected: ORIGINAL,
        expected_elsewhere: ORIGINAL,
    },
];

#[tokio::test]
async fn a_rollback_undoes_only_what_a_mysql_session_had_not_committed() {
    let router = emulator();
    let (address, port) = available_instance(&router, "emu-autocommit-mysql", "mysql", &[]).await;
    run_the_cases("mysql", &address, port).await;
}

#[tokio::test]
async fn the_mariadb_endpoint_reads_autocommit_the_same_way() {
    let router = emulator();
    let (address, port) = available_instance(&router, "emu-autocommit-mariadb", "mariadb", &[]).await;
    run_the_cases("mariadb", &address, port).await;
}

/// Seed the table and run every case on a row of its own.
async fn run_the_cases(engine: &str, address: &str, port: u16) {
    let mut seeding = login(engine, address, port).await;
    run(
        engine,
        &mut seeding,
        "CREATE TABLE ledger (id INT PRIMARY KEY, note VARCHAR(32))",
    )
    .await;
    for (index, Case { case, .. }) in CASES.iter().enumerate() {
        let _ = case;
        run(
            engine,
            &mut seeding,
            &format!("INSERT INTO ledger (id, note) VALUES ({index}, '{ORIGINAL}')"),
        )
        .await;
    }
    for (
        index,
        Case {
            case,
            before,
            after,
            expected,
            expected_elsewhere,
        },
    ) in CASES.iter().enumerate()
    {
        let case = format!("{engine}: {case}");
        // A session of its own, so the mode one row leaves the session in decides nothing for
        // the next — the mode is the SESSION's.
        let mut session = login(&case, address, port).await;
        for statement in *before {
            run(&case, &mut session, statement).await;
        }
        run(
            &case,
            &mut session,
            &format!("UPDATE ledger SET note = '{WRITTEN}' WHERE id = {index}"),
        )
        .await;
        for statement in *after {
            run(&case, &mut session, statement).await;
        }
        let read = session
            .query(&format!("SELECT note FROM ledger WHERE id = {index}"))
            .await
            .unwrap_or_else(|refusal| panic!("case {case:?}: the read back: {refusal:?}"));
        let actual = read.rows.clone();
        let want = vec![vec![Some((*expected).to_string())]];
        assert_eq!(
            actual, want,
            "case {case:?}: expected the row to read {expected:?}, got {actual:?}"
        );
        // And what ANOTHER session reads is what the writer COMMITTED: a write still inside a
        // transaction is the writer's own until that transaction ends.
        let mut observer = login(&case, address, port).await;
        let observed = observer
            .query(&format!("SELECT note FROM ledger WHERE id = {index}"))
            .await
            .unwrap_or_else(|refusal| panic!("case {case:?}: another session's read: {refusal:?}"));
        let want_elsewhere = vec![vec![Some((*expected_elsewhere).to_string())]];
        assert_eq!(
            observed.rows, want_elsewhere,
            "case {case:?}: another session must read {expected_elsewhere:?}, got {:?}",
            observed.rows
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
