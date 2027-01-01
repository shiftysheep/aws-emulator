// SPDX-License-Identifier: CC0-1.0

//! Where a write that breaks a VECTOR INDEX's shape is refused, and in WHICH sentence.
//!
//! One rule decides what a table carrying a vector index accepts — the indexed attribute
//! holds a list of exactly `VectorIndex$Dimensions` 32-bit floats — and these suites pin
//! WHO answers for a breach of it and HOW that answer is worded, which follows the surface
//! the write arrived on and where the refused value came from:
//!
//! 1. `BatchWriteItem` applies the rest of the batch and hands the offending `PutRequest`
//!    back in `UnprocessedItems` (a `BatchWriteItemRequestMap`), answering 200; a batch of
//!    which NOTHING could be applied is refused whole with the item API's parameter
//!    sentence, which is what resending that one request alone earns;
//! 2. a transactional action that breaks it CANCELS the transaction —
//!    `TransactionCanceledException`, the bracketed reason codes in action order, and a
//!    `CancellationReasons` entry for that action under `ValidationError` — rather than
//!    refusing the call;
//! 3. an `UpdateItem` that COMPUTES the value it leaves (a `list_append`, an assignment to
//!    one element of the stored list, a removal from it) breaks the index's SCHEMA and is
//!    refused as that, while one that SPELLS the whole value is refused as the parameter it
//!    sent;
//! 4. a PartiQL statement states the refusal in its own doubled-sentence form, per statement
//!    in `BatchExecuteStatement` while the other statements of the batch still apply.
//!
//! Every rule is asserted over a SET of inputs — which action of a batch or transaction
//! breaks it, how the count is wrong, which clause computed the value, which surface ran the
//! statement — of which the recorded case is one row.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The dimensions every index below is created with.
const DIMENSIONS: usize = 3;

/// The vector index every table below carries.
const INDEX: &str = "emb-idx";

/// A vector of `count` components, each a number any 32-bit float holds.
fn vector(count: usize) -> Value {
    json!({"L": (0..count).map(|at| json!({"N": at.to_string()})).collect::<Vec<Value>>()})
}

/// An item carrying `key` under `pk` and `count` vector components under `emb`.
fn item(key: &str, count: usize) -> Value {
    json!({"pk": {"S": key}, "emb": vector(count)})
}

/// One `PutRequest` for that item, as a `BatchWriteItem` entry.
fn put_request(key: &str, count: usize) -> Value {
    json!({"PutRequest": {"Item": item(key, count)}})
}

/// The sentence the ITEM API states a wrong-dimension vector with: the attribute reported as
/// the parameter at fault, both counts, and the index that requires otherwise.
fn item_sentence(actual: usize) -> String {
    format!(
        "One or more parameter values were invalid. Invalid size for parameter emb, Expected: \
         {DIMENSIONS}, Actual: {actual} IndexName: {INDEX}"
    )
}

/// The sentence a PartiQL statement — and a transaction's cancellation reason — states the
/// same breach with: the request's own clause ahead of the parameter clause, and the index
/// named after a stop.
fn statement_sentence(actual: usize) -> String {
    format!(
        "One or more parameter values are not valid. One or more parameter values were invalid \
         . Invalid size for parameter emb, Expected: {DIMENSIONS}, Actual: {actual}. IndexName: \
         {INDEX}"
    )
}

/// The sentence a value the WRITE COMPUTED earns: the item it would leave is off the index's
/// schema, which is not a parameter the caller sent.
const SCHEMA_VIOLATION: &str = "Schema violation";

/// Create a table with one vector index of [`DIMENSIONS`] dimensions over `emb`, and wait
/// for it to become `ACTIVE`.
async fn vector_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "VectorIndexes": [{
                "IndexName": INDEX,
                "VectorAttribute": {"AttributeName": "emb"},
                "Dimensions": DIMENSIONS,
                "DistanceFunction": "COSINE",
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// What `table` holds under `key`, read back consistently — `Value::Null` for a key holding
/// no item.
async fn held(router: &MultiServiceRouter, table: &str, key: &str) -> Value {
    let read = ok(
        router,
        "GetItem",
        json!({"TableName": table, "Key": {"pk": {"S": key}}, "ConsistentRead": true}),
    )
    .await;
    read.get("Item").cloned().unwrap_or(Value::Null)
}

// ===========================================================================
// RULE 1. BatchWriteItem hands the offending PutRequest back
// ===========================================================================

/// One row of the batch table: the case, the requests the batch states, which of them the
/// call must hand back in `UnprocessedItems`, which keys hold an item afterwards, and the
/// sentence a batch that could apply nothing is refused whole with.
type BatchRow = (
    &'static str,
    Vec<Value>,
    Vec<usize>,
    Vec<&'static str>,
    Option<String>,
);

#[tokio::test]
async fn a_batch_hands_back_the_put_the_vector_index_cannot_hold() {
    let router = emulator();
    let table = "BatchVectorWrites";
    vector_table(&router, table).await;
    // The item a row's `DeleteRequest` removes, stored before the batch runs.
    ok(
        &router,
        "PutItem",
        json!({"TableName": table, "Item": item("deletable", DIMENSIONS)}),
    )
    .await;

    // Rows differ along WHAT the batch asks for: a bad put between two good ones, a bad put
    // beside a delete, every put of the batch bad, and the offending request resent on its
    // own — plus how the count is wrong (one long, one short, none at all). `unprocessed`
    // indexes the requests the call must hand back, in the form they were sent; `refused`
    // is the sentence a batch that could apply NOTHING is refused whole with.
    let rows: [BatchRow; 5] = [
        (
            "a bad put between two good ones",
            vec![
                put_request("alpha", DIMENSIONS),
                put_request("long", DIMENSIONS + 1),
                put_request("gamma", DIMENSIONS),
            ],
            vec![1],
            vec!["alpha", "gamma"],
            None,
        ),
        (
            "a bad put beside a delete",
            vec![
                json!({"DeleteRequest": {"Key": {"pk": {"S": "deletable"}}}}),
                put_request("short", DIMENSIONS - 1),
            ],
            vec![1],
            vec![],
            None,
        ),
        (
            "an empty vector beside a good put",
            vec![put_request("empty", 0), put_request("delta", DIMENSIONS)],
            vec![0],
            vec!["delta"],
            None,
        ),
        (
            "every put of the batch refused",
            vec![put_request("one", 1), put_request("four", DIMENSIONS + 1)],
            vec![],
            vec![],
            Some(item_sentence(1)),
        ),
        (
            "the offending request resent on its own",
            vec![put_request("long", DIMENSIONS + 1)],
            vec![],
            vec![],
            Some(item_sentence(DIMENSIONS + 1)),
        ),
    ];

    for (case, requests, unprocessed, stored, refused) in rows {
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": {table: requests.clone()}}),
        )
        .await;
        match refused {
            Some(expected) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), message(&body)),
                    (400, "ValidationException", expected.clone()),
                    "case {case:?}: expected the item API's parameter sentence, got {status} \
                     with {body}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the batch served, got {status} with {body}"
                );
                let expected: Vec<Value> = unprocessed
                    .iter()
                    .map(|at| requests[*at].clone())
                    .collect();
                let handed = body["UnprocessedItems"]
                    .get(table)
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                assert_eq!(
                    handed,
                    Value::Array(expected),
                    "case {case:?}: expected the offending requests handed back as sent, got \
                     {body}"
                );
            }
        }

        // Whatever the call answered, the writes it did not apply left nothing: every key a
        // refused put addressed still holds no item, and the good puts of an accepted batch
        // hold theirs.
        for (at, request) in requests.iter().enumerate() {
            let Some(key) = request["PutRequest"]["Item"]["pk"]["S"].as_str() else {
                continue;
            };
            let present = !held(&router, table, key).await.is_null();
            assert_eq!(
                present,
                stored.contains(&key),
                "case {case:?}: request {at} addressing {key:?} must be \
                 {} after the call, got {present}",
                if stored.contains(&key) {
                    "stored"
                } else {
                    "absent"
                }
            );
        }
    }

    // The delete of the first accepting row DID apply, so the request handed back is the
    // only part of that batch that did not.
    assert!(
        held(&router, table, "deletable").await.is_null(),
        "case \"a bad put beside a delete\": the delete beside it must have applied"
    );
}

// ===========================================================================
// RULE 2. A transactional action that breaks it cancels the transaction
// ===========================================================================

/// The reason codes and the message of the reason at `at`, of a cancelled transaction.
async fn cancellation(
    router: &MultiServiceRouter,
    case: &str,
    body: Value,
    at: usize,
) -> (Vec<String>, String, String) {
    let (status, answered) = call(router, "TransactWriteItems", body).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "TransactionCanceledException"),
        "case {case:?}: expected the transaction cancelled, got {status} with {answered}"
    );
    let reasons = answered["CancellationReasons"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let codes: Vec<String> = reasons
        .iter()
        .map(|reason| reason["Code"].as_str().unwrap_or_default().to_string())
        .collect();
    let stated = reasons
        .get(at)
        .and_then(|reason| reason["Message"].as_str())
        .unwrap_or("<no message>")
        .to_string();
    (codes, stated, message(&answered))
}

#[tokio::test]
async fn a_transaction_cancels_for_the_action_whose_vector_the_index_cannot_hold() {
    let router = emulator();
    let table = "TransactVectorWrites";
    vector_table(&router, table).await;

    // Rows differ along WHICH action of the transaction breaks the rule and HOW its count is
    // wrong: the second of two, the first of two, and the middle of three.
    let rows: [(&str, Vec<usize>, usize); 3] = [
        ("the second of two actions", vec![DIMENSIONS, 2], 1),
        ("the first of two actions", vec![DIMENSIONS + 1, DIMENSIONS], 0),
        (
            "the middle of three actions",
            vec![DIMENSIONS, 0, DIMENSIONS],
            1,
        ),
    ];

    for (case, counts, at) in rows {
        let keys: Vec<String> = (0..counts.len())
            .map(|index| format!("{}-{index}", case.replace(' ', "-")))
            .collect();
        let actions: Vec<Value> = counts
            .iter()
            .zip(&keys)
            .map(|(count, key)| json!({"Put": {"TableName": table, "Item": item(key, *count)}}))
            .collect();
        let (codes, stated, top) =
            cancellation(&router, case, json!({"TransactItems": actions}), at).await;

        let expected_codes: Vec<String> = (0..counts.len())
            .map(|index| {
                if index == at {
                    "ValidationError".to_string()
                } else {
                    "None".to_string()
                }
            })
            .collect();
        assert_eq!(
            codes, expected_codes,
            "case {case:?}: expected one reason per action, naming the one that failed, got \
             {codes:?}"
        );
        assert_eq!(
            top,
            format!(
                "Transaction cancelled, please refer cancellation reasons for specific reasons \
                 [{}]",
                expected_codes.join(", ")
            ),
            "case {case:?}: expected the cancellation to list its reason codes, got {top:?}"
        );
        assert_eq!(
            stated,
            statement_sentence(counts[at]),
            "case {case:?}: expected the cancellation reason's own sentence, got {stated:?}"
        );
        for key in &keys {
            assert!(
                held(&router, table, key).await.is_null(),
                "case {case:?}: a cancelled transaction stores nothing, got {key:?} written"
            );
        }
    }

    // The control: the same actions with vectors of the index's own shape are applied.
    ok(
        &router,
        "TransactWriteItems",
        json!({
            "TransactItems": [
                {"Put": {"TableName": table, "Item": item("north", DIMENSIONS)}},
                {"Put": {"TableName": table, "Item": item("south", DIMENSIONS)}},
            ],
        }),
    )
    .await;
    for key in ["north", "south"] {
        assert!(
            !held(&router, table, key).await.is_null(),
            "case \"the index's own shape\": expected {key:?} stored"
        );
    }
}

// ===========================================================================
// RULE 3. An update that COMPUTES the value breaks the index's schema
// ===========================================================================

#[tokio::test]
async fn an_update_that_computes_the_vector_is_refused_for_the_schema() {
    let router = emulator();
    let table = "UpdatedVectorWrites";
    vector_table(&router, table).await;

    // Rows differ along WHAT the update's clause does to the vector — appending to the
    // stored list, appending to two values of its own, assigning one element of it,
    // removing one — and whether the request SPELLED the whole value it wrote. The
    // expectation is the sentence that defect earns; `None` is a write the index admits.
    let rows: [(&str, Value, Option<String>); 8] = [
        (
            "a list_append onto the stored vector",
            json!({
                "UpdateExpression": "SET emb = list_append(emb, :more)",
                "ExpressionAttributeValues": {":more": vector(1)},
            }),
            Some(SCHEMA_VIOLATION.to_string()),
        ),
        (
            "a list_append of two spelled values, one too many",
            json!({
                "UpdateExpression": "SET emb = list_append(:head, :tail)",
                "ExpressionAttributeValues": {":head": vector(DIMENSIONS), ":tail": vector(1)},
            }),
            Some(SCHEMA_VIOLATION.to_string()),
        ),
        (
            "a list_append of two spelled values landing the index's own count",
            json!({
                "UpdateExpression": "SET emb = list_append(:head, :tail)",
                "ExpressionAttributeValues": {
                    ":head": vector(DIMENSIONS - 1),
                    ":tail": vector(1),
                },
            }),
            None,
        ),
        (
            "a string into one element of the stored vector",
            json!({
                "UpdateExpression": "SET emb[1] = :word",
                "ExpressionAttributeValues": {":word": {"S": "up"}},
            }),
            Some(SCHEMA_VIOLATION.to_string()),
        ),
        (
            "a number into one element of the stored vector",
            json!({
                "UpdateExpression": "SET emb[1] = :component",
                "ExpressionAttributeValues": {":component": {"N": "5"}},
            }),
            None,
        ),
        (
            "one element removed from the stored vector",
            json!({"UpdateExpression": "REMOVE emb[2]"}),
            Some(SCHEMA_VIOLATION.to_string()),
        ),
        (
            "the whole vector spelled, one component long",
            json!({
                "UpdateExpression": "SET emb = :whole",
                "ExpressionAttributeValues": {":whole": vector(DIMENSIONS + 1)},
            }),
            Some(item_sentence(DIMENSIONS + 1)),
        ),
        (
            "the whole vector spelled, one component short",
            json!({
                "UpdateExpression": "SET emb = :whole",
                "ExpressionAttributeValues": {":whole": vector(DIMENSIONS - 1)},
            }),
            Some(item_sentence(DIMENSIONS - 1)),
        ),
    ];

    for (case, clauses, refused) in rows {
        let key = case.replace(' ', "-");
        ok(
            &router,
            "PutItem",
            json!({"TableName": table, "Item": item(&key, DIMENSIONS)}),
        )
        .await;
        let stored = held(&router, table, &key).await;
        let mut request = json!({"TableName": table, "Key": {"pk": {"S": key.clone()}}});
        for (member, value) in clauses.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let (status, body) = call(&router, "UpdateItem", request).await;
        match refused {
            Some(expected) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), message(&body)),
                    (400, "ValidationException", expected.clone()),
                    "case {case:?}: expected {expected:?}, got {status} with {body}"
                );
                assert_eq!(
                    held(&router, table, &key).await,
                    stored,
                    "case {case:?}: a refused update leaves the stored item as it was"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update served, got {status} with {body}"
                );
                assert_eq!(
                    held(&router, table, &key).await["emb"]["L"]
                        .as_array()
                        .map(Vec::len),
                    Some(DIMENSIONS),
                    "case {case:?}: expected the index's own count stored"
                );
            }
        }
    }
}

// ===========================================================================
// RULE 4. A PartiQL statement states its own sentence, per statement in a batch
// ===========================================================================

#[tokio::test]
async fn a_statement_states_the_partiql_sentence_for_a_vector_it_cannot_store() {
    let router = emulator();
    let table = "StatementVectorWrites";
    vector_table(&router, table).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": table, "Item": item("updatable", DIMENSIONS)}),
    )
    .await;

    // Rows differ along the statement that writes the vector — an `INSERT` carrying it and
    // an `UPDATE` spelling it — and how its count is wrong.
    let rows: [(&str, Value, usize); 3] = [
        (
            "an INSERT one component short",
            json!({
                "Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'emb': ?}}"),
                "Parameters": [{"S": "inserted"}, vector(DIMENSIONS - 1)],
            }),
            DIMENSIONS - 1,
        ),
        (
            "an INSERT with no components at all",
            json!({
                "Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'emb': ?}}"),
                "Parameters": [{"S": "empty"}, vector(0)],
            }),
            0,
        ),
        (
            "an UPDATE spelling one component long",
            json!({
                "Statement": format!(
                    "UPDATE \"{table}\" SET emb = ? WHERE pk = 'updatable'"
                ),
                "Parameters": [vector(DIMENSIONS + 1)],
            }),
            DIMENSIONS + 1,
        ),
    ];

    for (case, statement, actual) in rows {
        let (status, body) = call(&router, "ExecuteStatement", statement).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body)),
            (400, "ValidationException", statement_sentence(actual)),
            "case {case:?}: expected the statement's own sentence, got {status} with {body}"
        );
    }
    assert_eq!(
        held(&router, table, "updatable").await["emb"]["L"]
            .as_array()
            .map(Vec::len),
        Some(DIMENSIONS),
        "case \"an UPDATE spelling one component long\": the refused statement wrote nothing"
    );
    assert!(
        held(&router, table, "inserted").await.is_null(),
        "case \"an INSERT one component short\": the refused statement wrote nothing"
    );

    // In a BATCH the same failure is one slot's own error, reported against the table it
    // reached, while the statements beside it still apply.
    let answered = ok(
        &router,
        "BatchExecuteStatement",
        json!({
            "Statements": [
                {
                    "Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'emb': ?}}"),
                    "Parameters": [{"S": "batched-good"}, vector(DIMENSIONS)],
                },
                {
                    "Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': ?, 'emb': ?}}"),
                    "Parameters": [{"S": "batched-bad"}, vector(DIMENSIONS - 1)],
                },
            ],
        }),
    )
    .await;
    let responses = answered["Responses"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        responses.len(),
        2,
        "case \"a batch of statements\": expected one slot per statement, got {answered}"
    );
    assert!(
        responses[0].get("Error").is_none(),
        "case \"a batch of statements\": the statement beside it still applies, got {answered}"
    );
    assert_eq!(
        (
            responses[1]["Error"]["Code"].as_str(),
            responses[1]["Error"]["Message"].as_str(),
            responses[1]["TableName"].as_str(),
        ),
        (
            Some("ValidationError"),
            Some(statement_sentence(DIMENSIONS - 1).as_str()),
            Some(table),
        ),
        "case \"a batch of statements\": expected the slot's own error against its table, got \
         {answered}"
    );
    assert!(
        !held(&router, table, "batched-good").await.is_null(),
        "case \"a batch of statements\": expected the accepted statement's item stored"
    );
    assert!(
        held(&router, table, "batched-bad").await.is_null(),
        "case \"a batch of statements\": the refused statement wrote nothing"
    );
}
