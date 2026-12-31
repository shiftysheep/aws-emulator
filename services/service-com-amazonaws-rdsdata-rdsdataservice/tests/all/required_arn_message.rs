// SPDX-License-Identifier: CC0-1.0

//! How the Data API refuses a request that carries NOTHING in one of the two ARN members
//! every one of its operations requires — the cluster it addresses and the secret it
//! authenticates with — over the real wire.
//!
//! The requirement is the ARN's, not one handler's, so every operation and both members
//! answer alike; a value that IS an identifier and names nothing is a different refusal,
//! which the last case below holds this one apart from.

use serde_json::{json, Value};

use crate::sql_data_api::{error_code, list, DataApi, RESOURCE_ARN, SECRET_ARN};

/// What the service tells a caller that sent a required ARN member as null or empty:
/// entirely fixed text, naming neither the member nor the value.
const ARN_MISSING: &str = "ARN cannot be null or empty";

/// The table the refused calls must leave alone.
const LEDGER: &str = "CREATE TABLE ledger (id INT PRIMARY KEY)";

/// A statement the refused calls carry, so a call that WERE served would be visible.
const INSERT: &str = "INSERT INTO ledger (id) VALUES (7)";

/// RULE: a request that leaves a required ARN member out, or sends it empty, is refused
/// with HTTP 400 `ValidationException` carrying the service's own sentence for that
/// requirement — not the framework's member-constraint sentence — and performs nothing.
///
/// The rows differ along WHICH operation was called, WHICH of the two ARN members carries
/// nothing, and HOW it carries nothing (the member absent, and the member present and
/// empty).
#[tokio::test]
async fn a_required_arn_that_carries_nothing_is_refused_with_the_services_own_sentence() {
    let api = DataApi::new();
    api.run(json!({"sql": LEDGER})).await;
    // A transaction of this cluster, so the two operations that quote one are refused for
    // their ARN rather than for the id they name — and so what a refused call left of it
    // can be read afterwards.
    let transaction = api.begin_transaction(None).await;

    // (case, path, the members the request carries)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a batch with no secretArn",
            "/BatchExecute",
            json!({
                "resourceArn": RESOURCE_ARN,
                "sql": INSERT,
                "parameterSets": [[]],
            }),
        ),
        (
            "a rollback with no secretArn",
            "/RollbackTransaction",
            json!({"resourceArn": RESOURCE_ARN, "transactionId": transaction.clone()}),
        ),
        (
            "a statement with no resourceArn",
            "/Execute",
            json!({"secretArn": SECRET_ARN, "sql": INSERT}),
        ),
        (
            "a transaction opened with no secretArn",
            "/BeginTransaction",
            json!({"resourceArn": RESOURCE_ARN}),
        ),
        (
            "a commit with no resourceArn",
            "/CommitTransaction",
            json!({"secretArn": SECRET_ARN, "transactionId": transaction.clone()}),
        ),
        (
            "a statement whose secretArn is empty",
            "/Execute",
            json!({"resourceArn": RESOURCE_ARN, "secretArn": "", "sql": INSERT}),
        ),
        (
            "a batch whose resourceArn is empty",
            "/BatchExecute",
            json!({
                "resourceArn": "",
                "secretArn": SECRET_ARN,
                "sql": INSERT,
                "parameterSets": [[]],
            }),
        ),
        (
            "a transaction opened with an empty resourceArn",
            "/BeginTransaction",
            json!({"resourceArn": "", "secretArn": SECRET_ARN}),
        ),
    ];

    for (case, path, members) in rows {
        let (status, refused) = api.post(path, members).await;
        assert_eq!(
            (status, error_code(&refused), refused["message"].clone()),
            (400, "ValidationException", json!(ARN_MISSING)),
            "case {case:?}: expected 400 ValidationException and {ARN_MISSING:?}, got \
             {status} {refused}"
        );
    }

    // Not one of those calls was carried out: no row was written, and the transaction the
    // two refused transaction calls quoted is still open and still serves a statement.
    let stored = stored_ids(&api).await;
    assert!(
        stored.is_empty(),
        "case after every refused call: no row may be written, got {stored:?}"
    );
    let (status, inside) = api
        .execute(json!({"sql": INSERT, "transactionId": transaction.clone()}))
        .await;
    assert_eq!(
        status, 200,
        "case after every refused call: the transaction must still be open, got {status} \
         {inside}"
    );
    let (status, committed) = api.commit(&transaction).await;
    assert_eq!(
        (status, committed["transactionStatus"].as_str()),
        (200, Some("Transaction Committed")),
        "case after every refused call: the transaction must still commit, got {status} \
         {committed}"
    );
}

/// RULE: the sentence above is about a member that carries NOTHING. A member carrying a
/// value that is not an ARN of the resource it names is refused by the leg of the
/// precondition chain that resolves it, which names the value it could not resolve — so a
/// caller can tell a missing credential ARN from one that names nothing.
#[tokio::test]
async fn an_arn_that_names_nothing_keeps_its_own_refusal() {
    let api = DataApi::new();

    // (case, the members, the message that refusal carries)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a secretArn of another vendor's resource",
            json!({
                "resourceArn": RESOURCE_ARN,
                "secretArn": "arn:aws:s3:::a-bucket",
                "sql": "SELECT 1",
            }),
            "Invalid secret arn: arn:aws:s3:::a-bucket".to_string(),
        ),
        (
            "a resourceArn that is no ARN at all",
            json!({
                "resourceArn": "not-an-arn-at-all",
                "secretArn": SECRET_ARN,
                "sql": "SELECT 1",
            }),
            "Invalid cluster arn: not-an-arn-at-all".to_string(),
        ),
    ];

    for (case, members, message) in rows {
        let (status, refused) = api.post("/Execute", members).await;
        assert_eq!(
            (status, error_code(&refused), refused["message"].clone()),
            (400, "ValidationException", json!(message)),
            "case {case:?}: expected 400 ValidationException and {message:?}, got {status} \
             {refused}"
        );
    }
}

/// The ids the table holds now, in key order.
async fn stored_ids(api: &DataApi) -> Vec<i64> {
    let read = api
        .run(json!({"sql": "SELECT id FROM ledger ORDER BY id"}))
        .await;
    list(&read, "records")
        .iter()
        .map(|record| record[0]["longValue"].as_i64().unwrap_or(i64::MIN))
        .collect()
}
