// SPDX-License-Identifier: CC0-1.0

//! That a transaction gives its items back when its call ENDS — including when the call is
//! dropped before it could answer.
//!
//! RULE: a transactional write holds the items it is committing for as long as that
//! transaction is in flight, and a request that reaches one of them meanwhile is refused
//! because "the operation was rejected because there is an ongoing transaction for the item"
//! (`TransactionConflictException`,
//! `smithy_query(query="shape",shape="TransactionConflictException")`). The converse is the
//! other half of the same sentence: once there is no ongoing transaction for the item,
//! nothing is refused for one — so the items go back when the call ends, whether it ended by
//! answering or by being dropped before it could (a client that disconnected, an outer
//! timeout, an aborted task), and the next writer of those items is served.
//!
//! `transaction_item_conflicts.rs` pins the first half, over the surfaces a racing write
//! arrives on. This suite pins the second half for the end a handler cannot write code after:
//! the one where its future is dropped at the await inside its commit window, which only a
//! release carried by the lease itself survives
//! (`crate::state::HeldTransactionItems`).
//!
//! Nothing here measures the wall clock: the transaction is driven as a task, the probe that
//! shows its items are held is a request, and the abort is awaited rather than waited out.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, ok};

const TABLE: &str = "LeaseHandedBack";

/// How many transactions the test may start before it gives up on catching one inside its
/// commit window: a probe is one in-process request against a window of tens of
/// milliseconds, so the first attempt lands inside it, and the retries are only there so a
/// host that preempted the probe does not fail the suite.
const ATTEMPTS: usize = 32;

/// The transaction each attempt runs: one `Put` of `key`, which is the item it holds.
fn transaction(key: &str) -> Value {
    json!({
        "TransactItems": [{
            "Put": {
                "TableName": TABLE,
                "Item": {"pk": {"S": key}, "v": {"S": "committed"}},
            },
        }],
    })
}

/// A single-item write at `key`, the probe that asks whether the item is held.
async fn write_at(router: &MultiServiceRouter, key: &str) -> (u16, Value) {
    call(
        router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": key}, "v": {"S": "racer"}}}),
    )
    .await
}

#[tokio::test]
async fn a_transaction_dropped_inside_its_commit_window_hands_its_items_back() {
    let router = Arc::new(emulator());
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the table under test", TABLE).await;

    for attempt in 0..ATTEMPTS {
        let key = format!("held{attempt}");
        // The transaction runs as a task of its own, so this test can be inside its commit
        // window: by the time the probe below has been served, the task has taken the item
        // and is waiting out that window.
        let running = {
            let router = Arc::clone(&router);
            let key = key.clone();
            tokio::spawn(async move { call(&router, "TransactWriteItems", transaction(&key)).await })
        };
        let (status, probed) = {
            // One yield per poll the task needs to reach its commit window: the spawned
            // transaction runs only when this test gives the runtime the chance, and it
            // takes the item before it waits that window out. Yielding rather than waiting
            // is what keeps this clock-free.
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            write_at(&router, &key).await
        };
        if status == 200 {
            // The transaction had already finished — its items were handed back, which is
            // the rule, but not the END this suite is about. Let the task finish and start
            // another one.
            let _ = running.await;
            continue;
        }
        assert_eq!(
            (status, error_code(&probed).as_str()),
            (400, "TransactionConflictException"),
            "case \"a write reaching an item a transaction is committing\": expected the \
             ongoing-transaction refusal, got {status} with {probed}"
        );

        // The transaction is DROPPED where it was: inside its commit window, at the await no
        // code after it runs for. Awaiting the handle is what makes this clock-free — it
        // answers once the task is gone, so what follows asks the emulator about a
        // transaction that has ended, not about one that may still be running.
        running.abort();
        let ended = running.await;
        assert!(
            ended.is_err(),
            "case \"an aborted transaction\": the task must end as cancelled, got {ended:?}"
        );

        // ...and the item it held is free the moment that call ended: a later writer is
        // served rather than refused for a transaction nothing is running.
        let (status, served) = write_at(&router, &key).await;
        assert_eq!(
            status, 200,
            "case \"a write after the transaction was dropped\": its items went back with it, \
             so this write is served, got {status} with {served}"
        );
        // The item carries what that writer stored, so the write was applied and not merely
        // answered.
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": TABLE,
                   "Key": {"pk": {"S": &key}},
                   "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read["Item"]["v"],
            json!({"S": "racer"}),
            "case \"a write after the transaction was dropped\": the item carries what it \
             stored, got {read}"
        );

        // A transaction that ANSWERS hands its items back too, which is the end the same
        // guard covers on its ordinary path.
        let answered = call(&router, "TransactWriteItems", transaction("answered")).await;
        assert_eq!(
            answered.0, 200,
            "case \"a transaction that answers\": it commits, got {} with {}",
            answered.0, answered.1
        );
        let (status, after) = write_at(&router, "answered").await;
        assert_eq!(
            status, 200,
            "case \"a write after a transaction answered\": the items are back, so this write \
             is served, got {status} with {after}"
        );
        return;
    }
    panic!(
        "case \"a write reaching an item a transaction is committing\": {ATTEMPTS} \
         transactions were started and none was caught inside its commit window, so the \
         refusal this suite builds on was never observed"
    );
}
