// SPDX-License-Identifier: CC0-1.0

//! A condition FUNCTION a single-item PartiQL write states beside the key it addresses, over
//! a KEY attribute.
//!
//! The rule pinned here:
//!
//! > In a single-item PartiQL `UPDATE`/`DELETE`, the `WHERE` clause addresses one item by
//! > COMPARING each key attribute with a value, so only a second comparison of one key
//! > attribute asks for an item no key names and earns the duplicate-key refusal. A term that
//! > applies one of the expression language's condition functions, or asks whether an
//! > attribute is missing, compares nothing: it is part of the condition the write is held to
//! > whichever attribute it names, so a key attribute may stand in it. The write applies when
//! > that condition holds of the addressed item — `RETURNING ALL OLD *` reporting its
//! > pre-image — and is refused with HTTP 400 `ConditionalCheckFailedException` and the
//! > message "The conditional request failed", leaving the item untouched, when it does not;
//! > inside `ExecuteTransaction` the same unmet condition cancels the whole transaction with
//! > HTTP 400 `TransactionCanceledException`.
//!
//! `ExecuteStatement` models `ConditionalCheckFailedException` as a client error at HTTP 400
//! (`smithy_query(query="operation", operation="ExecuteStatement")`), and
//! `ExecuteTransaction` models `TransactionCanceledException` the same way
//! (`smithy_query(query="operation", operation="ExecuteTransaction")`).
//!
//! The functions the rows span are the whole catalog the expression language defines for a
//! condition — `attribute_exists`, `attribute_not_exists`, `attribute_type`, `begins_with`
//! and `contains` (the "Condition expressions" function set the `ConditionExpression` member
//! documents: `smithy_query(query="doc", shape="com.amazonaws.dynamodb#UpdateItemInput",
//! member="ConditionExpression")`) — plus the `IS [NOT] MISSING` form of the statement
//! language, each crossed with the key attribute it names (the partition key and the sort
//! key), with whether it holds, and with the two single-item write verbs — on the single, the
//! batched and the transactional statement surfaces, which plan a statement the same way.
//! Every request goes over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row drives: a composite key, so both a partition and a sort key attribute
/// can be named by a condition.
const TABLE: &str = "PartiqlWriteConditions";

/// The sort-key value every stored item carries, which the conditions are stated over.
const SORT: &str = "c1";

/// The fixed sentence an unmet condition earns, which carries no variable part.
const CONDITION_FAILED: &str = "The conditional request failed";

/// The item stored at `key` before a row runs.
fn item(key: &str) -> Value {
    json!({"pk": {"S": key}, "sk": {"S": SORT}, "v": {"N": "7"}})
}

/// An emulator holding the table every row writes to.
async fn tabled() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, TABLE, TABLE).await;
    router
}

/// Store the item a row is about, so each row starts from the same state at a key of its own.
async fn seed(router: &MultiServiceRouter, key: &str) {
    ok(
        router,
        "PutItem",
        json!({"TableName": TABLE, "Item": item(key)}),
    )
    .await;
}

/// The item stored at `key`, or `Value::Null` when the key holds none.
async fn stored(router: &MultiServiceRouter, key: &str) -> Value {
    ok(
        router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {"pk": {"S": key}, "sk": {"S": SORT}},
            "ConsistentRead": true,
        }),
    )
    .await
    .get("Item")
    .cloned()
    .unwrap_or(Value::Null)
}

/// One row: the term the clause states beside its key, and whether it holds of the stored
/// item.
struct Row {
    case: &'static str,
    /// The term, naming a key attribute of the table.
    condition: &'static str,
    holds: bool,
}

/// The rows: every condition function of the language over each of the two key attributes,
/// in both the holding and the failing reading, plus the `IS MISSING` form and a negated
/// function.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a negated prefix test on the sort key that holds",
            condition: "NOT begins_with(\"sk\", 'z')",
            holds: true,
        },
        Row {
            case: "a negated prefix test on the sort key that fails",
            condition: "NOT begins_with(\"sk\", 'c')",
            holds: false,
        },
        Row {
            case: "a prefix test on the sort key that holds",
            condition: "begins_with(\"sk\", 'c')",
            holds: true,
        },
        Row {
            case: "a prefix test on the sort key that fails",
            condition: "begins_with(\"sk\", 'z')",
            holds: false,
        },
        Row {
            case: "an existence test on the sort key that holds",
            condition: "attribute_exists(\"sk\")",
            holds: true,
        },
        Row {
            case: "an absence test on the sort key that fails",
            condition: "attribute_not_exists(\"sk\")",
            holds: false,
        },
        Row {
            case: "an existence test on the partition key that holds",
            condition: "attribute_exists(\"pk\")",
            holds: true,
        },
        Row {
            case: "an absence test on the partition key that fails",
            condition: "attribute_not_exists(\"pk\")",
            holds: false,
        },
        Row {
            case: "a type test on the sort key that holds",
            condition: "attribute_type(\"sk\", 'S')",
            holds: true,
        },
        Row {
            case: "a type test on the sort key that fails",
            condition: "attribute_type(\"sk\", 'N')",
            holds: false,
        },
        Row {
            case: "a substring test on the sort key that holds",
            condition: "contains(\"sk\", '1')",
            holds: true,
        },
        Row {
            case: "a substring test on the sort key that fails",
            condition: "contains(\"sk\", 'z')",
            holds: false,
        },
        Row {
            case: "an IS NOT MISSING test on the sort key that holds",
            condition: "sk IS NOT MISSING",
            holds: true,
        },
        Row {
            case: "an IS MISSING test on the partition key that fails",
            condition: "pk IS MISSING",
            holds: false,
        },
    ]
}

/// The two single-item write verbs, each as the statement it addresses `key` with and the
/// pre-image its `RETURNING ALL OLD *` clause reports.
fn statements(key: &str, condition: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "DELETE",
            format!(
                "DELETE FROM \"{TABLE}\" WHERE pk = '{key}' AND sk = '{SORT}' AND {condition} \
                 RETURNING ALL OLD *"
            ),
        ),
        (
            "UPDATE",
            format!(
                "UPDATE \"{TABLE}\" SET v = 8 WHERE pk = '{key}' AND sk = '{SORT}' AND \
                 {condition} RETURNING ALL OLD *"
            ),
        ),
    ]
}

#[tokio::test]
async fn a_condition_function_over_a_key_attribute_decides_a_single_item_write() {
    let router = tabled().await;

    for (index, row) in rows().into_iter().enumerate() {
        let key = format!("k{index}");
        for (verb, statement) in statements(&key, row.condition) {
            let case = format!("{} on an {verb}", row.case);
            seed(&router, &key).await;

            let (status, answered) = call(
                &router,
                "ExecuteStatement",
                json!({"Statement": statement}),
            )
            .await;

            if row.holds {
                assert_eq!(
                    status, 200,
                    "case {case:?} ({statement:?}): a condition that holds is served, got \
                     {status} with {answered}"
                );
                assert_eq!(
                    answered["Items"],
                    json!([item(&key)]),
                    "case {case:?}: RETURNING ALL OLD * reports the pre-image, got {answered}"
                );
                let after = stored(&router, &key).await;
                let expected = if verb == "DELETE" {
                    Value::Null
                } else {
                    json!({"pk": {"S": key}, "sk": {"S": SORT}, "v": {"N": "8"}})
                };
                assert_eq!(
                    after, expected,
                    "case {case:?}: the write applied, expected {expected}, got {after}"
                );
            } else {
                assert_eq!(
                    (status, error_code(&answered).as_str(), message(&answered).as_str()),
                    (400, "ConditionalCheckFailedException", CONDITION_FAILED),
                    "case {case:?} ({statement:?}): an unmet condition is the conditional \
                     refusal, got {status} with {answered}"
                );
                let after = stored(&router, &key).await;
                assert_eq!(
                    after,
                    item(&key),
                    "case {case:?}: a refused write leaves the item untouched, got {after}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_second_comparison_of_one_key_attribute_is_still_refused() {
    let router = tabled().await;
    seed(&router, "twice").await;

    /// The sentence a clause comparing one key attribute twice earns, over that attribute.
    fn multiple_conditions(attribute: &str) -> String {
        format!(
            "Multiple conditions on same key {attribute}. Only single item Update/Insert/Delete \
             are supported"
        )
    }

    // The CONTRAST to the rows above: a term that COMPARES a key attribute a second time is
    // the refusal, whichever form the comparison takes, so the served rows are about the
    // FORM of the term and not about key attributes being named at all.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a second equality on the sort key",
            format!(
                "DELETE FROM \"{TABLE}\" WHERE pk = 'twice' AND sk = '{SORT}' AND sk = 'c2'"
            ),
            "sk",
        ),
        (
            "a range comparison beside the sort key's equality",
            format!(
                "UPDATE \"{TABLE}\" SET v = 8 WHERE pk = 'twice' AND sk = '{SORT}' AND sk > 'a'"
            ),
            "sk",
        ),
        (
            "a membership test beside the partition key's equality",
            format!(
                "DELETE FROM \"{TABLE}\" WHERE pk = 'twice' AND sk = '{SORT}' AND \
                 pk IN ['twice', 'other']"
            ),
            "pk",
        ),
        (
            "a range on the sort key inside a negation",
            format!(
                "UPDATE \"{TABLE}\" SET v = 8 WHERE pk = 'twice' AND sk = '{SORT}' AND \
                 NOT sk > 'z'"
            ),
            "sk",
        ),
    ];

    for (case, statement, attribute) in rows {
        let (status, answered) = call(
            &router,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        let expected = multiple_conditions(attribute);
        assert_eq!(
            (status, error_code(&answered).as_str(), message(&answered)),
            (400, "ValidationException", expected.clone()),
            "case {case:?} ({statement:?}): expected {expected:?}, got {status} with {answered}"
        );
        let after = stored(&router, "twice").await;
        assert_eq!(
            after,
            item("twice"),
            "case {case:?}: a refused statement writes nothing, got {after}"
        );
    }
}

#[tokio::test]
async fn a_condition_function_over_a_key_attribute_decides_a_batched_write() {
    let router = tabled().await;
    for key in ["batched-held", "batched-failed"] {
        seed(&router, key).await;
    }

    // The batched surface plans each statement the way the single one does, so the same two
    // readings decide its slots: the write applies, or the slot carries the conditional
    // failure, in statement order.
    let answered = ok(
        &router,
        "BatchExecuteStatement",
        json!({"Statements": [
            {"Statement": format!(
                "UPDATE \"{TABLE}\" SET v = 8 WHERE pk = 'batched-held' AND sk = '{SORT}' AND \
                 NOT begins_with(\"sk\", 'z')"
            )},
            {"Statement": format!(
                "DELETE FROM \"{TABLE}\" WHERE pk = 'batched-failed' AND sk = '{SORT}' AND \
                 attribute_not_exists(\"sk\")"
            )},
        ]}),
    )
    .await;

    assert_eq!(
        answered["Responses"][0]["Error"],
        Value::Null,
        "case a batched write whose condition holds: the slot carries no error, got {answered}"
    );
    assert_eq!(
        (
            answered["Responses"][1]["Error"]["Code"].as_str(),
            answered["Responses"][1]["Error"]["Message"].as_str(),
        ),
        (
            Some("ConditionalCheckFailed"),
            Some(CONDITION_FAILED),
        ),
        "case a batched write whose condition fails: the slot carries the conditional failure, \
         got {answered}"
    );
    assert_eq!(
        stored(&router, "batched-held").await,
        json!({"pk": {"S": "batched-held"}, "sk": {"S": SORT}, "v": {"N": "8"}}),
        "case a batched write whose condition holds: the write applied"
    );
    assert_eq!(
        stored(&router, "batched-failed").await,
        item("batched-failed"),
        "case a batched write whose condition fails: the item is untouched"
    );
}

#[tokio::test]
async fn a_condition_function_over_a_key_attribute_decides_a_transaction() {
    for (case, condition, holds) in [
        (
            "a prefix test on the sort key that holds",
            "NOT begins_with(\"sk\", 'z')",
            true,
        ),
        (
            "a type test on the sort key that fails",
            "attribute_type(\"sk\", 'N')",
            false,
        ),
    ] {
        let router = tabled().await;
        seed(&router, "transacted").await;
        let statement = format!(
            "UPDATE \"{TABLE}\" SET v = 8 WHERE pk = 'transacted' AND sk = '{SORT}' AND \
             {condition}"
        );

        let (status, answered) = call(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": [{"Statement": statement}]}),
        )
        .await;

        if holds {
            assert_eq!(
                status, 200,
                "case {case:?}: a transaction whose condition holds commits, got {status} with \
                 {answered}"
            );
            let after = stored(&router, "transacted").await;
            assert_eq!(
                after,
                json!({"pk": {"S": "transacted"}, "sk": {"S": SORT}, "v": {"N": "8"}}),
                "case {case:?}: the committed statement changed the item, got {after}"
            );
        } else {
            // One reason code per transact statement, in statement order, inside the fixed
            // sentence the cancellation states.
            assert_eq!(
                (
                    status,
                    error_code(&answered).as_str(),
                    message(&answered).as_str(),
                ),
                (
                    400,
                    "TransactionCanceledException",
                    "Transaction cancelled, please refer cancellation reasons for specific \
                     reasons [ConditionalCheckFailed]",
                ),
                "case {case:?}: an unmet condition cancels the transaction, got {status} with \
                 {answered}"
            );
            let after = stored(&router, "transacted").await;
            assert_eq!(
                after,
                item("transacted"),
                "case {case:?}: a cancelled transaction writes nothing, got {after}"
            );
        }
    }
}
