// SPDX-License-Identifier: CC0-1.0

//! Whether the Data API AUTHENTICATES the credentials the request's secret holds, driven end
//! to end against the services that own the cluster, the secret and the key it is sealed under
//! (the `Cloud` harness of `tests/all/call_preconditions.rs`).
//!
//! RULE under test: a Data API call connects to the database as the user name and password the
//! secret carries, so the database authenticates BOTH halves against the cluster's own login
//! before anything is run: a secret whose password is not the one the control plane holds for
//! that user opens no transaction, runs no statement and ends none — it is refused HTTP 400
//! `DatabaseErrorException` carrying the engine's own authentication diagnostic (for an Aurora
//! PostgreSQL cluster, "password authentication failed for user" under the SQLSTATE of an
//! invalid password) — while the same calls through a secret holding that login are served.
//!
//! What the rows span: every operation that authenticates with a secret (all five), and HOW
//! the credential differs from the cluster's (another password, the password in another case,
//! no password at all, another user). Beside them: the refusal does not depend on an earlier
//! call having succeeded, and the secret is read on EVERY call, so correcting its value heals
//! exactly the calls it was refusing.

use serde_json::{json, Value};

use crate::call_preconditions::{authentication_failed, error_code, message, Cloud, DATABASE, MASTER_USER};

/// The engine the cluster of these cases runs.
const POSTGRESQL: &str = "aurora-postgresql";

/// The table the cases write into, so what a refused call did NOT write is visible after it.
const LEDGER: &str = "CREATE TABLE ledger (id INT PRIMARY KEY)";

/// Every operation that authenticates with the secret the call names, by the path it is bound
/// to and the members that make a call of it — `transaction_id` being the id the three that
/// take one quote.
fn every_operation(transaction_id: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "ExecuteStatement",
            "/Execute",
            json!({"sql": "INSERT INTO ledger (id) VALUES (11)"}),
        ),
        (
            "BatchExecuteStatement",
            "/BatchExecute",
            json!({
                "sql": "INSERT INTO ledger (id) VALUES (:id)",
                "parameterSets": [[{"name": "id", "value": {"longValue": 12}}]],
            }),
        ),
        ("BeginTransaction", "/BeginTransaction", json!({})),
        (
            "CommitTransaction",
            "/CommitTransaction",
            json!({"transactionId": transaction_id}),
        ),
        (
            "RollbackTransaction",
            "/RollbackTransaction",
            json!({"transactionId": transaction_id}),
        ),
    ]
}

/// RULE: a secret whose credentials the cluster does not authenticate is refused on every
/// operation, before anything is opened, run or ended — and the same calls through the
/// cluster's own login are served.
#[tokio::test]
async fn a_secret_the_cluster_does_not_authenticate_is_refused_on_every_operation() {
    let cloud = Cloud::new();
    let (cluster, managed) = cloud
        .create_cluster_running("authenticated-login", POSTGRESQL, true)
        .await;
    let held = cloud.held_password(&managed).await;
    let own = cloud
        .create_secret_for_the_login("authenticated-own", &managed)
        .await;
    cloud
        .run(json!({
            "resourceArn": cluster,
            "secretArn": managed,
            "database": DATABASE,
            "sql": LEDGER,
        }))
        .await;

    // (case, the name of the secret, the credentials it holds, the user the refusal names)
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "the cluster's user with another password",
            "authenticated-another-password",
            json!({"username": MASTER_USER, "password": format!("{held}x")}).to_string(),
            MASTER_USER.to_string(),
        ),
        (
            "the cluster's user with the password in another case",
            "authenticated-cased-password",
            json!({"username": MASTER_USER, "password": held.to_uppercase()}).to_string(),
            MASTER_USER.to_string(),
        ),
        (
            "the cluster's user with no password at all",
            "authenticated-no-password",
            json!({"username": MASTER_USER, "password": ""}).to_string(),
            MASTER_USER.to_string(),
        ),
        (
            "another user with the cluster's password",
            "authenticated-another-user",
            json!({"username": "stranger", "password": held.clone()}).to_string(),
            "stranger".to_string(),
        ),
    ];

    for (case, name, credentials, user) in rows {
        let secret = cloud.create_secret_holding(name, &credentials).await;
        // A transaction the cluster's OWN login opened, so each refusal below is also a
        // refusal to END a transaction that really is there.
        let transaction = opened_with(&cloud, &cluster, &own, case).await;
        let expected = authentication_failed(&user);

        for (operation, path, members) in every_operation(&transaction) {
            let mut body = members;
            body["resourceArn"] = json!(cluster);
            body["secretArn"] = json!(secret);
            if body.get("transactionId").is_none() {
                body["database"] = json!(DATABASE);
            }
            // The refusal does not depend on an earlier call: the SAME call is refused the
            // same way twice over, with a call the cluster's own login made in between.
            for attempt in ["the first attempt", "a repeat after a served call"] {
                let (status, refused) = cloud.call(path, body.clone()).await;
                assert_eq!(
                    (status, error_code(&refused), message(&refused)),
                    (400, "DatabaseErrorException", expected.as_str()),
                    "case {case:?} on {operation} ({attempt}): expected 400 \
                     DatabaseErrorException and {expected:?}, got {status} with {refused}"
                );
                // A call through the cluster's own login, which must still be served.
                let served = cloud
                    .run(json!({
                        "resourceArn": cluster,
                        "secretArn": own,
                        "database": DATABASE,
                        "sql": "SELECT count(*) AS rows FROM ledger",
                    }))
                    .await;
                assert_eq!(
                    served["records"],
                    json!([[{"longValue": 0}]]),
                    "case {case:?} on {operation} ({attempt}): no row of a refused call may be \
                     written, got {served}"
                );
            }
        }

        // Not one of those calls reached the transaction: its own login still ends it.
        let (status, committed) = cloud
            .call(
                "/CommitTransaction",
                json!({
                    "resourceArn": cluster,
                    "secretArn": own,
                    "transactionId": transaction,
                }),
            )
            .await;
        assert_eq!(
            (status, committed["transactionStatus"].as_str()),
            (200, Some("Transaction Committed")),
            "case {case:?}: the opening login still commits the transaction, got {status} with \
             {committed}"
        );
    }
}

/// RULE's other half: the secret's value is read on EVERY call, so a secret corrected to the
/// cluster's own login authenticates the very same calls it was refusing — and one rotated
/// away from it stops authenticating them.
#[tokio::test]
async fn a_corrected_secret_authenticates_the_calls_it_was_refusing() {
    let cloud = Cloud::new();
    let (cluster, managed) = cloud
        .create_cluster_running("authenticated-rotation", POSTGRESQL, true)
        .await;
    let held = cloud.held_password(&managed).await;
    cloud
        .run(json!({
            "resourceArn": cluster,
            "secretArn": managed,
            "database": DATABASE,
            "sql": LEDGER,
        }))
        .await;
    let secret = cloud
        .create_secret_holding(
            "authenticated-rotated",
            &json!({"username": MASTER_USER, "password": "Was-Rotated-Away"}).to_string(),
        )
        .await;
    let statement = json!({
        "resourceArn": cluster,
        "secretArn": secret,
        "database": DATABASE,
        "sql": "INSERT INTO ledger (id) VALUES (21)",
    });

    let expected = authentication_failed(MASTER_USER);
    let (status, refused) = cloud.execute(statement.clone()).await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (400, "DatabaseErrorException", expected.as_str()),
        "case \"a secret rotated away from the cluster's login\": expected the refusal, got \
         {status} with {refused}"
    );

    put_value(
        &cloud,
        &secret,
        &json!({"username": MASTER_USER, "password": held}).to_string(),
    )
    .await;
    let (status, served) = cloud.execute(statement.clone()).await;
    assert_eq!(
        status, 200,
        "case \"a secret corrected to the cluster's login\": expected the same call served, got \
         {status} with {served}"
    );

    put_value(
        &cloud,
        &secret,
        &json!({"username": MASTER_USER, "password": "Rotated-Away-Again"}).to_string(),
    )
    .await;
    let (status, refused) = cloud
        .execute(json!({
            "resourceArn": cluster,
            "secretArn": secret,
            "database": DATABASE,
            "sql": "INSERT INTO ledger (id) VALUES (22)",
        }))
        .await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (400, "DatabaseErrorException", expected.as_str()),
        "case \"a secret rotated away again\": expected the refusal, got {status} with {refused}"
    );

    // Exactly the one statement the authenticated secret ran is in the table.
    let read = cloud
        .run(json!({
            "resourceArn": cluster,
            "secretArn": managed,
            "database": DATABASE,
            "sql": "SELECT id FROM ledger ORDER BY id",
        }))
        .await;
    assert_eq!(
        read["records"],
        json!([[{"longValue": 21}]]),
        "case \"after the rotations\": expected only the authenticated statement's row, got {read}"
    );
}

/// Open a transaction with `secret_arn` and answer its id.
async fn opened_with(cloud: &Cloud, resource_arn: &str, secret_arn: &str, case: &str) -> String {
    let (status, opened) = cloud
        .call(
            "/BeginTransaction",
            json!({
                "resourceArn": resource_arn,
                "secretArn": secret_arn,
                "database": DATABASE,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: BeginTransaction must be served, got {status} with {opened}"
    );
    opened["transactionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an opened transaction reports its id: {opened}"))
        .to_string()
}

/// Write `value` into the secret `secret_arn`, as a rotation does.
async fn put_value(cloud: &Cloud, secret_arn: &str, value: &str) {
    cloud
        .secrets()
        .put_secret_value()
        .secret_id(secret_arn)
        .secret_string(value)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "PutSecretValue {secret_arn} must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
}
