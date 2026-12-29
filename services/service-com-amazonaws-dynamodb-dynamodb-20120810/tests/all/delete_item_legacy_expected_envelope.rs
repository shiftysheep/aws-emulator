// SPDX-License-Identifier: CC0-1.0

//! How `DeleteItem` states a refusal about the legacy `Expected` map it guards the delete
//! with, driven end to end.
//!
//! The rule under test: a refusal about the COMPARISON an entry of that map names (that it has
//! operands at all, how many it takes and of which types) is COUNTED in the
//! `<N> validation error(s) detected: ` envelope, exactly as it is on every other write that
//! carries the map — `Expected` is the member this write states its CONDITION through — and so
//! is the refusal of an entry that states NO expectation at all, which the condition code read
//! nothing of; a refusal about an expectation the entry DOES state (`Value` beside `Exists`) is
//! stated BARE, as the condition code's own sentence about the two members it read.
//!
//! The rows span what the rule generalises over on this one operation:
//!
//! * both families — the members an expectation is stated through, and the operands of a
//!   comparison it named — so both are read side by side in one emulator;
//! * every clause of each family, each keyed by its own attribute name, so a clause that
//!   hard-codes one name or states the wrong envelope on one branch fails;
//! * and the CONTROLS: the same operand list inside a READ's legacy filter earns the same
//!   CLAUSE, stated bare because a read narrows a result rather than stating an intent, while
//!   the write that hands over a payload counts it exactly as this delete does, and an entry
//!   this service can read states a condition that is evaluated rather than refused.
//!
//! Nothing here is written back: the addressed item is read after every row to show the
//! refused delete removed nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every row addresses.
const TABLE: &str = "DeleteExpectedEnvelope";

/// The clause every refusal of a parameter value opens with.
const INVALID: &str = "One or more parameter values were invalid";

/// The envelope a write that states its condition through `Expected` counts a clause about one
/// of its entries in. A read's legacy filter states every one of them bare.
const ENVELOPE: &str = "1 validation error detected: ";

/// The one seeded item's key, which every row addresses.
fn key() -> Value {
    json!({"pk": {"S": "k1"}})
}

/// The emulator with [`TABLE`] holding one item carrying text and a number, so a readable
/// `Expected` entry has something to compare against.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "k1"}, "s": {"S": "beta"}, "n": {"N": "3"}}}),
    )
    .await;
    router
}

/// The seeded item as it stands right now, for the assertion that a refused delete removed
/// nothing.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(router, "GetItem", json!({"TableName": TABLE, "Key": key()}))
        .await
        .get("Item")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The whole `DeleteItem` request for one `Expected` map: the key alone, which is all this
/// operation carries beside its condition.
fn delete(expected: Value) -> Value {
    json!({"TableName": TABLE, "Key": key(), "Expected": expected})
}

/// RULE: a clause a `DeleteItem` request's `Expected` map earns about the COMPARISON an entry
/// names is counted in this write's validation envelope, and one about what an entry EXPECTS is
/// stated bare.
#[tokio::test]
async fn every_clause_a_deletes_expected_map_earns_is_counted_in_the_envelope() {
    let router = seeded().await;
    let before = stored(&router).await;

    // (case, the entry's attribute name, the entry, the whole message it earns)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an expectation of existence with no value",
            "alpha",
            json!({"Exists": true}),
            format!(
                "{INVALID}: Value must be provided when Exists is true for Attribute: \
                 alpha"
            ),
        ),
        (
            "a value beside an expectation of absence",
            "bravo",
            json!({"Exists": false, "Value": {"S": "beta"}}),
            format!(
                "{INVALID}: Value cannot be used when Exists is false for Attribute: \
                 bravo"
            ),
        ),
        (
            "an entry stating neither member",
            "charlie",
            json!({}),
            format!(
                "{ENVELOPE}{INVALID}: Value must be provided when Exists is null for Attribute: \
                 charlie"
            ),
        ),
        (
            "an existence test beside a comparison",
            "delta",
            json!({"Exists": true, "ComparisonOperator": "NOT_NULL"}),
            format!(
                "{ENVELOPE}{INVALID}: Exists and ComparisonOperator cannot be used together for \
                 Attribute: delta"
            ),
        ),
        (
            "a value beside the operands of a comparison",
            "echo",
            json!({"ComparisonOperator": "EQ", "Value": {"S": "beta"},
                   "AttributeValueList": [{"S": "beta"}]}),
            format!(
                "{ENVELOPE}{INVALID}: Value and AttributeValueList cannot be used together for \
                 Attribute: echo"
            ),
        ),
        (
            "a comparison with nothing to compare",
            "foxtrot",
            json!({"ComparisonOperator": "EQ"}),
            format!(
                "{ENVELOPE}{INVALID}: Value or AttributeValueList must be used with \
                 ComparisonOperator: EQ for Attribute: foxtrot"
            ),
        ),
        (
            "operands naming no comparison",
            "golf",
            json!({"AttributeValueList": [{"S": "beta"}]}),
            format!(
                "{ENVELOPE}{INVALID}: AttributeValueList can only be used with a \
                 ComparisonOperator for Attribute: golf"
            ),
        ),
        (
            "operands of two different types",
            "hotel",
            json!({"ComparisonOperator": "IN",
                   "AttributeValueList": [{"S": "beta"}, {"N": "3"}]}),
            format!(
                "{ENVELOPE}{INVALID}: AttributeValues inside AttributeValueList must be of \
                 same type"
            ),
        ),
    ];

    for (case, attribute, entry, clause) in rows {
        let expected = clause.clone();
        let stated = crate::probe::refusal(
            &router,
            case,
            "DeleteItem",
            delete(json!({attribute: entry})),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case the seeded item: a refused delete must remove nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The CONTROL on the rule: the CLAUSE does not depend on the member the condition arrived
/// in nor on the operation that carried it — the same operand list earns the same sentence
/// inside a READ's legacy filter and inside every write that carries the legacy `Expected`
/// map. What DOES follow the operation is the envelope around it: a read states the sentence
/// as it is, and every write that states its condition through `Expected` counts it.
#[tokio::test]
async fn a_read_and_every_expected_bearing_write_state_the_one_clause_alike() {
    let router = seeded().await;
    let mixed = json!({"ComparisonOperator": "IN",
                       "AttributeValueList": [{"S": "beta"}, {"N": "3"}]});
    let clause = format!("{INVALID}: AttributeValues inside AttributeValueList must be of same type");

    let on_the_read = crate::probe::refusal(
        &router,
        "a scan filtering on operands of two different types",
        "Scan",
        json!({"TableName": TABLE, "ScanFilter": {"s": mixed.clone()}}),
    )
    .await;
    assert_eq!(
        on_the_read, clause,
        "case a read's legacy filter: expected the clause on its own, got {on_the_read:?}"
    );

    // And the same list inside each write that carries the `Expected` map earns the very same
    // sentence, in the very same emulator: one list, one clause, whichever member the condition
    // was stated through — in the form the write that carried it states such a clause in.
    for (case, operation, request, expected) in [
        (
            "a delete whose Expected map carries the same operands",
            "DeleteItem",
            delete(json!({"s": mixed.clone()})),
            format!("{ENVELOPE}{clause}"),
        ),
        (
            "a put whose Expected map carries the same operands",
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "k1"}, "s": {"S": "beta"}},
                   "Expected": {"s": mixed.clone()}}),
            format!("{ENVELOPE}{clause}"),
        ),
    ] {
        let stated = crate::probe::refusal(&router, case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// The CONTROL for the family: an entry this service CAN read states a condition that is
/// EVALUATED, so the rows above are about how a refusal is stated and not about carrying a
/// legacy map at all.
#[tokio::test]
async fn an_expected_entry_the_service_can_read_states_a_condition_that_is_evaluated() {
    let router = seeded().await;

    // A condition the stored item does not satisfy: the evaluated refusal, a different error
    // class from every row above, and the item stays where it was.
    let stated = crate::probe::refusal_coded(
        &router,
        "a readable entry the item does not satisfy",
        "DeleteItem",
        delete(json!({"s": {"Value": {"S": "not-what-is-stored"}}})),
        "ConditionalCheckFailedException",
    )
    .await;
    assert_eq!(
        stated, "The conditional request failed",
        "case a readable entry the item does not satisfy: expected the evaluated refusal, got \
         {stated:?}"
    );
    assert!(
        stored(&router).await.is_object(),
        "case the seeded item: the refused delete must remove nothing"
    );

    // And a condition that HOLDS deletes the item, so the map really is being evaluated.
    ok(
        &router,
        "DeleteItem",
        delete(json!({"s": {"Value": {"S": "beta"}}})),
    )
    .await;
    let after = stored(&router).await;
    assert_eq!(
        after,
        Value::Null,
        "case a readable entry the item satisfies: expected the item to be deleted, got {after:?}"
    );
}
