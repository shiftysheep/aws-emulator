// SPDX-License-Identifier: CC0-1.0

//! Two integrity rules of a request that carries state of its own.
//!
//! RULE 1 — a TRANSACTIONAL READ is cancelled where an item it reads is being committed by a
//! transaction. `TransactGetItems` "is a synchronous operation that atomically retrieves
//! multiple items from one or more tables" and models `TransactionCanceledException`
//! (`smithy_query(query="operation", operation="TransactGetItems")`), whose per-element reason
//! `TransactionConflict` is the one an ongoing operation on the same item earns: an item under
//! an uncommitted change leaves no consistent view for an atomic read to answer with, so the
//! transaction is cancelled with that reason against the contended element and `None` against
//! every other, rather than answering a torn one. A read whose items no transaction is
//! committing is served.
//!
//! RULE 2 — a `NextToken` continues THE REQUEST it was issued for. "Set this value to get
//! remaining results, if `NextToken` was returned in the statement response"
//! (`ExecuteStatement$NextToken`) — the remaining results of that statement as it was
//! parameterised, since one statement text stands for as many result sets as there are
//! parameter lists. So a token resent with other values, or with another statement, is refused
//! `ValidationException` and leaves the token usable for its OWN request, which still resumes
//! after the page it ended on.
//!
//! The rows span what rule 2 generalises over: which part of the request the resumed call
//! changes (the bound values, the statement text, neither) and which values it binds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The sentence a token that does not continue this request earns, fixed text.
const TOKEN_MISMATCH: &str = "NextToken does not match request";

/// Create one on-demand table keyed `pk`/`sk` and seed `items` of each partition.
async fn seeded(router: &MultiServiceRouter, table: &str, partitions: &[&str], rows: usize) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": table,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "sk", "KeyType": "RANGE"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"},
                                     {"AttributeName": "sk", "AttributeType": "S"}],
        }),
    )
    .await;
    describe_when_active(router, "the seeded table", table).await;
    for partition in partitions {
        for row in 0..rows {
            ok(
                router,
                "PutItem",
                json!({"TableName": table,
                       "Item": {"pk": {"S": partition}, "sk": {"S": format!("k{row}")}}}),
            )
            .await;
        }
    }
}

#[tokio::test]
async fn a_transactional_read_meeting_a_write_in_flight_is_cancelled_for_the_conflict() {
    let router = emulator();
    seeded(&router, "Contended", &["a", "b"], 1).await;

    let read = json!({"TransactItems": [
        {"Get": {"TableName": "Contended", "Key": {"pk": {"S": "a"}, "sk": {"S": "k0"}}}},
        {"Get": {"TableName": "Contended", "Key": {"pk": {"S": "b"}, "sk": {"S": "k0"}}}},
    ]});

    // With no transaction committing those items, the read is served and reports both.
    let served = ok(&router, "TransactGetItems", read.clone()).await;
    assert_eq!(
        served["Responses"].as_array().map(Vec::len),
        Some(2),
        "case no write in flight: the read answers one response per element, got {served}"
    );

    // A transactional WRITE holds the items it is committing across its commit, with the store
    // free, so a read that reaches one of them while that write is in flight observes it. The
    // two calls run as one task pair: the write is polled until it waits out its commit, and
    // the read then runs — no test here waits for a fixed time or looks at the clock.
    let write = call(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": [{"Put": {
            "TableName": "Contended",
            "Item": {"pk": {"S": "a"}, "sk": {"S": "k0"}, "v": {"S": "written"}},
        }}]}),
    );
    let cancelled = call(&router, "TransactGetItems", read.clone());
    let ((write_status, written), (read_status, answered)) = tokio::join!(write, cancelled);
    assert_eq!(
        write_status, 200,
        "case a write in flight: the write itself commits, got {write_status} with {written}"
    );
    assert_eq!(
        (read_status, error_code(&answered), message(&answered)),
        (
            400,
            "TransactionCanceledException".to_string(),
            "Transaction cancelled, please refer cancellation reasons for specific reasons \
             [TransactionConflict, None]"
                .to_string()
        ),
        "case a write in flight: the read is cancelled for the contended element, got \
         {read_status} with {answered}"
    );
    assert_eq!(
        answered["CancellationReasons"],
        json!([
            {"Code": "TransactionConflict", "Message": "Transaction is ongoing for the item"},
            {"Code": "None"},
        ]),
        "case a write in flight: the reason stands against the element that named the \
         contended item, got {answered}"
    );

    // The write landed and the read reads it once nothing is writing it any more.
    let served = ok(&router, "TransactGetItems", read).await;
    assert_eq!(
        served["Responses"][0]["Item"]["v"],
        json!({"S": "written"}),
        "case the write done: the read answers the item the write left, got {served}"
    );
}

/// One row of the resumed-call table: what the second call changes, the statement and the
/// parameters it sends, and whether the token still continues it.
struct Resumed {
    case: &'static str,
    statement: fn(&str) -> String,
    parameters: Value,
    continues: bool,
}

/// The statement the FIRST page runs: one partition's rows, parameterised.
fn by_partition(table: &str) -> String {
    format!("SELECT pk, sk FROM \"{table}\" WHERE pk = ?")
}

/// The same result set asked for with the predicate's sides swapped — a different statement
/// TEXT standing for the same rows.
fn by_partition_reversed(table: &str) -> String {
    format!("SELECT pk, sk FROM \"{table}\" WHERE ? = pk")
}

#[tokio::test]
async fn a_partiql_next_token_continues_only_the_request_it_was_issued_for() {
    let router = emulator();
    let table = "Paged";
    seeded(&router, table, &["harbor", "meadow"], 2).await;

    // The first page of `pk = harbor`, one row at a time, which hands back a cursor.
    let page = ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": by_partition(table),
               "Parameters": [{"S": "harbor"}],
               "Limit": 1}),
    )
    .await;
    let token = page["NextToken"]
        .as_str()
        .expect("a truncated page reports a NextToken")
        .to_string();
    assert_eq!(
        page["Items"],
        json!([{"pk": {"S": "harbor"}, "sk": {"S": "k0"}}]),
        "case the first page: it reports the first row of the partition it asked for, got {page}"
    );

    // Rows differ along what the resumed call changes: the values bound into the same
    // statement, the statement text itself, and neither.
    let rows: [Resumed; 4] = [
        Resumed {
            case: "the token resent with other values",
            statement: by_partition,
            parameters: json!([{"S": "meadow"}]),
            continues: false,
        },
        Resumed {
            case: "the token resent with a value that only looks like the one it was issued for",
            statement: by_partition,
            parameters: json!([{"S": "harbor "}]),
            continues: false,
        },
        Resumed {
            case: "the token resent with another statement for the same rows",
            statement: by_partition_reversed,
            parameters: json!([{"S": "harbor"}]),
            continues: false,
        },
        Resumed {
            case: "the token resent with the request that issued it",
            statement: by_partition,
            parameters: json!([{"S": "harbor"}]),
            continues: true,
        },
    ];

    for Resumed {
        case,
        statement,
        parameters,
        continues,
    } in rows
    {
        let request = json!({"Statement": statement(table),
                             "Parameters": parameters,
                             "NextToken": token,
                             "Limit": 1});
        let (status, answered) = call(&router, "ExecuteStatement", request).await;
        if continues {
            // The token resumes its own request strictly after the page it ended on.
            assert_eq!(
                (status, answered["Items"].clone()),
                (200, json!([{"pk": {"S": "harbor"}, "sk": {"S": "k1"}}])),
                "case {case:?}: expected the page after the one the token ended on, got {status} \
                 with {answered}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered), message(&answered)),
                (
                    400,
                    "ValidationException".to_string(),
                    TOKEN_MISMATCH.to_string()
                ),
                "case {case:?}: expected the token refused, got {status} with {answered}"
            );
        }
    }
}
