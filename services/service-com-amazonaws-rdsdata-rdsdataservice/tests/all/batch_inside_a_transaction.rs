// SPDX-License-Identifier: CC0-1.0

//! What a `BatchExecuteStatement` the DATABASE refuses does to the transaction it ran in,
//! over the real wire: the batch is one nested unit of work inside the caller's
//! transaction, so the refusal takes the whole batch back and leaves the transaction where
//! it was — holding its earlier writes and still accepting statements — while a single
//! statement that fails in a transaction still terminates it.
//!
//! Every call goes through the router; the client harness is the one `sql_data_api` builds.

use serde_json::{json, Value};

use crate::sql_data_api::{error_code, list, parameter, DataApi};

/// The sentence the database answers a statement of a transaction that has already failed
/// with — what a POISONED transaction reports, and so what none of the calls below may see.
const TRANSACTION_POISONED: &str =
    "ERROR: current transaction is aborted, commands ignored until end of transaction block; \
     SQLState: 25P02";

/// The table every case writes into: a key the database enforces, and a label it requires
/// and keeps unique, so one statement text can fail for three different reasons depending
/// on the values a parameter set binds.
const ACCOUNTS: &str = "CREATE TABLE accounts (id INT PRIMARY KEY, label TEXT NOT NULL UNIQUE)";

/// The statement every batch of these cases runs, once per parameter set.
const INSERT: &str = "INSERT INTO accounts (id, label) VALUES (:id, :label)";

/// The row committed before any transaction is opened, so what a transaction holds is
/// visible beside what the database already held.
const COMMITTED_ID: i64 = 1;

/// The row the transaction writes BEFORE its batch is refused, which it must still hold
/// afterwards.
const TRANSACTION_ID_ROW: i64 = 10;

/// The row the transaction writes AFTER the refusal, which is what says it still accepts
/// statements.
const AFTER_THE_REFUSAL: i64 = 99;

/// One parameter set binding `id` and `label`.
fn set(id: i64, label: &str) -> Value {
    json!([
        parameter("id", json!({"longValue": id})),
        parameter("label", json!({"stringValue": label})),
    ])
}

/// One parameter set whose `label` is NULL, which the column may not hold.
fn set_without_a_label(id: i64) -> Value {
    json!([
        parameter("id", json!({"longValue": id})),
        parameter("label", json!({"isNull": true})),
    ])
}

/// RULE: one `BatchExecuteStatement` runs as its own NESTED unit of work inside the
/// transaction a call quotes, so a statement of the batch the database refuses takes the
/// whole batch back and nothing else: none of its parameter sets lands, the transaction
/// keeps every write it had made, it still serves further statements and reads its own
/// rows, and its commit installs exactly those rows. (A single statement that fails in a
/// transaction terminates it instead — the case below this one.)
///
/// The rows differ along WHICH parameter set the database refuses (the last, the first, a
/// middle one, the only one), how many sets the batch carries, and WHY that set is refused
/// (a duplicate primary key, a duplicate value under another unique constraint, a NULL in a
/// column that may not hold one, and a relation that does not exist — each the engine's own
/// diagnostic for that condition).
#[tokio::test]
async fn a_refused_batch_leaves_its_transaction_usable() {
    // (case, the statement, the parameter sets, the diagnostic the refusal carries)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "the last set duplicates the primary key",
            INSERT,
            json!([set(11, "eleven"), set(12, "twelve"), set(COMMITTED_ID, "again")]),
            "ERROR: duplicate key value violates unique constraint \"accounts_pkey\"; \
             SQLState: 23505",
        ),
        (
            "the first set duplicates a value another unique constraint holds",
            INSERT,
            json!([set(21, "committed"), set(22, "twenty-two")]),
            "ERROR: duplicate key value violates unique constraint \"accounts_label_key\"; \
             SQLState: 23505",
        ),
        (
            "a middle set carries a NULL the column may not hold",
            INSERT,
            json!([
                set(31, "thirty-one"),
                set_without_a_label(32),
                set(33, "thirty-three"),
                set(34, "thirty-four"),
            ]),
            "ERROR: null value in column \"label\" of relation \"accounts\" violates not-null \
             constraint; SQLState: 23502",
        ),
        (
            "the only set names a relation that does not exist",
            "INSERT INTO absent (id, label) VALUES (:id, :label)",
            json!([set(41, "forty-one")]),
            "ERROR: relation \"absent\" does not exist; Position: 13; SQLState: 42P01",
        ),
    ];

    for (case, sql, sets, diagnostic) in rows {
        let api = DataApi::new();
        api.run(json!({"sql": ACCOUNTS})).await;
        api.run(json!({
            "sql": INSERT,
            "parameters": set(COMMITTED_ID, "committed"),
        }))
        .await;

        let transaction = api.begin_transaction(None).await;
        let (status, inside) = api
            .execute(json!({
                "sql": INSERT,
                "parameters": set(TRANSACTION_ID_ROW, "ten"),
                "transactionId": transaction.clone(),
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the transaction's own insert must be served, got {status} {inside}"
        );

        // The batch the database refuses: the whole batch, in the engine's own words.
        let (status, refused) = api
            .batch(json!({
                "sql": sql,
                "parameterSets": sets,
                "transactionId": transaction.clone(),
            }))
            .await;
        assert_eq!(
            (status, error_code(&refused), refused["message"].clone()),
            (400, "DatabaseErrorException", json!(diagnostic)),
            "case {case:?}: expected 400 DatabaseErrorException and {diagnostic:?}, got \
             {status} {refused}"
        );

        // The transaction is still THERE: it serves a read, and that read answers with the
        // row it wrote itself beside the row the database already held — so the batch took
        // back every set and nothing else.
        let read = api
            .execute(json!({
                "sql": "SELECT id FROM accounts ORDER BY id",
                "transactionId": transaction.clone(),
            }))
            .await;
        assert_eq!(
            (read.0, ids_of(&read.1)),
            (200, vec![COMMITTED_ID, TRANSACTION_ID_ROW]),
            "case {case:?}: the transaction must still read its own rows, got {} {}",
            read.0,
            read.1
        );

        // ... and it still ACCEPTS statements, both a single one and another batch.
        let (status, after) = api
            .execute(json!({
                "sql": INSERT,
                "parameters": set(AFTER_THE_REFUSAL, "after"),
                "transactionId": transaction.clone(),
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the transaction must still accept a statement, got {status} {after}"
        );
        let (status, batched) = api
            .batch(json!({
                "sql": INSERT,
                "parameterSets": [set(AFTER_THE_REFUSAL + 1, "after one"), set(AFTER_THE_REFUSAL + 2, "after two")],
                "transactionId": transaction.clone(),
            }))
            .await;
        assert_eq!(
            (status, list(&batched, "updateResults").len()),
            (200, 2),
            "case {case:?}: the transaction must still accept a batch, got {status} {batched}"
        );

        // And its COMMIT installs exactly the rows it kept — none of the refused batch's.
        let (status, committed) = api.commit(&transaction).await;
        assert_eq!(
            (status, committed["transactionStatus"].as_str()),
            (200, Some("Transaction Committed")),
            "case {case:?}: the transaction must still commit, got {status} {committed}"
        );
        let stored = stored_ids(&api).await;
        assert_eq!(
            stored,
            vec![
                COMMITTED_ID,
                TRANSACTION_ID_ROW,
                AFTER_THE_REFUSAL,
                AFTER_THE_REFUSAL + 1,
                AFTER_THE_REFUSAL + 2,
            ],
            "case {case:?}: the commit installs what the transaction kept and no row of the \
             refused batch, got {stored:?}"
        );
    }
}

/// RULE: only the caller's own `RollbackTransaction` discards what a transaction wrote, so
/// a transaction whose batch was refused and which is then rolled back leaves the database
/// holding nothing of it — neither the refused batch's sets nor the writes the transaction
/// made around them.
#[tokio::test]
async fn a_rollback_after_a_refused_batch_discards_the_transactions_own_writes() {
    let api = DataApi::new();
    api.run(json!({"sql": ACCOUNTS})).await;
    api.run(json!({"sql": INSERT, "parameters": set(COMMITTED_ID, "committed")}))
        .await;

    let transaction = api.begin_transaction(None).await;
    api.run(json!({
        "sql": INSERT,
        "parameters": set(TRANSACTION_ID_ROW, "ten"),
        "transactionId": transaction.clone(),
    }))
    .await;
    let (status, refused) = api
        .batch(json!({
            "sql": INSERT,
            "parameterSets": [set(51, "fifty-one"), set(COMMITTED_ID, "again")],
            "transactionId": transaction.clone(),
        }))
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "DatabaseErrorException"),
        "case a batch refused before a rollback: got {status} {refused}"
    );

    let (status, rolled_back) = api.rollback(&transaction).await;
    assert_eq!(
        (status, rolled_back["transactionStatus"].as_str()),
        (200, Some("Rollback complete")),
        "case a rollback after a refused batch: got {status} {rolled_back}"
    );
    let stored = stored_ids(&api).await;
    assert_eq!(
        stored,
        vec![COMMITTED_ID],
        "case a rollback after a refused batch: expected only the committed row, got {stored:?}"
    );
}

/// RULE: a SINGLE statement that fails inside a transaction still terminates it — "a
/// transaction is terminated when a statement in it fails" — so the database ignores every
/// further command of that transaction until a commit or a rollback ends it. This is what
/// the batch's nested unit of work differs from, and the two paths are asserted against the
/// same failure.
#[tokio::test]
async fn a_single_failed_statement_still_terminates_its_transaction() {
    let api = DataApi::new();
    api.run(json!({"sql": ACCOUNTS})).await;
    api.run(json!({"sql": INSERT, "parameters": set(COMMITTED_ID, "committed")}))
        .await;

    let transaction = api.begin_transaction(None).await;
    api.run(json!({
        "sql": INSERT,
        "parameters": set(TRANSACTION_ID_ROW, "ten"),
        "transactionId": transaction.clone(),
    }))
    .await;
    let (status, refused) = api
        .execute(json!({
            "sql": INSERT,
            "parameters": set(COMMITTED_ID, "again"),
            "transactionId": transaction.clone(),
        }))
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "DatabaseErrorException"),
        "case a single statement that fails: got {status} {refused}"
    );

    let (status, after) = api
        .execute(json!({
            "sql": "SELECT id FROM accounts ORDER BY id",
            "transactionId": transaction.clone(),
        }))
        .await;
    assert_eq!(
        (status, error_code(&after), after["message"].clone()),
        (400, "DatabaseErrorException", json!(TRANSACTION_POISONED)),
        "case a statement after a single failed one: expected the database's own \
         aborted-transaction sentence, got {status} {after}"
    );
}

/// The ids a result set carries, in the order it reports them.
fn ids_of(body: &Value) -> Vec<i64> {
    list(body, "records")
        .iter()
        .map(|record| record[0]["longValue"].as_i64().unwrap_or(i64::MIN))
        .collect()
}

/// The ids the COMMITTED table holds now, in key order.
async fn stored_ids(api: &DataApi) -> Vec<i64> {
    let read = api
        .run(json!({"sql": "SELECT id FROM accounts ORDER BY id"}))
        .await;
    ids_of(&read)
}
