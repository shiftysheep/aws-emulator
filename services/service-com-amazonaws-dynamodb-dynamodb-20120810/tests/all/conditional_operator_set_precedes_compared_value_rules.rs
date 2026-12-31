// SPDX-License-Identifier: CC0-1.0

//! WHEN the legacy combining member's value-set clause is answered, and over WHICH set — on a
//! request that also breaks a rule about the VALUES the condition map beside it compares
//! against.
//!
//! RULE under test: a `ConditionalOperator` outside the member's own enum
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConditionalOperator")` gives
//! `AND OR`) is refused on the request's own members, ahead of every rule about the values that
//! map compares against — the documented nesting ceiling and the set rules among them — and the
//! clause states the set the FORM that clause takes publishes: the member path and the rejected
//! value over the values the enum declares, or the requirement ALONE over the set that form
//! publishes, in which the combining value is spelled the way the legacy condition's own prose
//! writes it. WHICH form is a fact of the carrier, recorded per operation. Neither set widens
//! what the member ACCEPTS, and the refused call stores nothing.
//!
//! The rows span what the rule generalises over:
//!
//! * the OPERATION that carried the member — all five, so both clause forms and both envelopes
//!   are driven;
//! * the FORM of the rejected value — a spelling of no enum, a declared value in the wrong case,
//!   and the spelling the requirement-alone clause itself lists, which the member still does not
//!   accept;
//! * the second defect the same request carries — a compared value one level past the documented
//!   nesting ceiling, one far past it, and a set with no members — because the rule is about
//!   which check answers rather than about one of them.
//!
//! The CONTRAST drives the same maps with a DECLARED operator, which is what makes the rows
//! above about precedence: the compared value's own sentence is what such a request is told,
//! in the form the member the map arrived in states it in. The CONTROL is the same request with
//! a sound map, which is served.
//!
//! Everything is driven over the wire, so nothing is asserted that a client could not observe.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::probe::{enum_value_set_clause, refusal};
use crate::table_items::create_active_table;

/// The table every row below drives.
const TABLE: &str = "OperatorSetBeforeComparedValues";

/// The envelope the single-item WRITES count a clause about a member they state their intent
/// through in, and the two paged READS state none.
const ENVELOPE: &str = "1 validation error detected: ";

/// AWS's fixed sentence for the documented nesting ceiling ("DynamoDB supports nested attributes
/// up to 32 levels deep").
const NESTING: &str = "Nesting Levels have exceeded supported limits: Attributes in the item \
                       have nested levels beyond supported limit";

/// The values the member's enum DECLARES — the set the clause naming the member path and the
/// rejected value publishes, and the only values any request may carry.
const DECLARED: [&str; 2] = ["AND", "OR"];

/// The set the clause stating the REQUIREMENT ALONE publishes, as that clause spells it: the
/// combining value the way the legacy condition's own prose writes it, which is this service's
/// own rendering and not the set the member accepts.
const REQUIREMENT_ALONE_SET: &str = "[ALL, OR]";

/// The documented depth a compared value may nest to, read off the service so the rows cannot
/// drift from the ceiling it holds.
const MAX_ATTRIBUTE_DEPTH: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_ATTRIBUTE_DEPTH;

/// The member path the request validator reports the combining member under.
const MEMBER_PATH: &str = "conditionalOperator";

/// A value nesting `levels` deep, counting the value itself: `levels - 1` one-element maps
/// around a scalar leaf.
fn nested(levels: usize) -> Value {
    let mut value = json!({"S": "leaf"});
    for _ in 1..levels {
        value = json!({"M": {"a": value}});
    }
    value
}

/// One `EQ` entry comparing against `value` — the one entry shape both generations of condition
/// map accept, so the same map can be sent through every carrier below.
fn entry(value: Value) -> Value {
    json!({"ComparisonOperator": "EQ", "AttributeValueList": [value]})
}

/// A condition map of TWO entries, so the combining member has something to combine and the
/// clause under test is the one about its value rather than the arity sentence a map of fewer
/// entries earns: the first entry compares against `value`, the second against a sound scalar.
fn two_entries(value: Value) -> Value {
    json!({"a": entry(value), "b": entry(json!({"S": "leaf"}))})
}

/// A condition map of two sound entries, which is what the CONTROL sends.
fn sound_entries() -> Value {
    two_entries(json!({"S": "other"}))
}

/// The expectation map a WRITE's control sends: two entries that hold for the item it addresses,
/// so the control is served on its condition rather than refused by it.
fn held_expectations() -> Value {
    json!({"absent_one": {"Exists": false}, "absent_two": {"Exists": false}})
}

/// One surface the member arrives on: the operation, and a request of it carrying `operator`
/// beside `conditions` — the map that operation's own generation of filter or expectation
/// arrives in. `suffix` keeps the rows of one operation on keys of their own.
type Carrier = (&'static str, fn(&str, &Value, &str) -> Value);

fn scan_request(operator: &str, conditions: &Value, _suffix: &str) -> Value {
    json!({"TableName": TABLE, "ConditionalOperator": operator, "ScanFilter": conditions.clone()})
}

fn query_request(operator: &str, conditions: &Value, _suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "KeyConditions": {"pk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "k1"}]}},
        "ConditionalOperator": operator,
        "QueryFilter": conditions.clone(),
    })
}

fn put_request(operator: &str, conditions: &Value, suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "Item": {"pk": {"S": format!("p{suffix}")}, "doc": {"S": "written"}},
        "ConditionalOperator": operator,
        "Expected": conditions.clone(),
    })
}

fn delete_request(operator: &str, conditions: &Value, suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "Key": {"pk": {"S": format!("d{suffix}")}},
        "ConditionalOperator": operator,
        "Expected": conditions.clone(),
    })
}

fn update_request(operator: &str, conditions: &Value, suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "Key": {"pk": {"S": format!("u{suffix}")}},
        "AttributeUpdates": {"doc": {"Action": "PUT", "Value": {"S": "gamma"}}},
        "ConditionalOperator": operator,
        "Expected": conditions.clone(),
    })
}

/// Every surface the member arrives on: the table WALK and the KEYED read, which carry it beside
/// the filter map they narrow their result with, and the three single-item writes, which carry it
/// beside the expectation map they state their intent through.
const CARRIERS: [Carrier; 5] = [
    ("Scan", scan_request),
    ("Query", query_request),
    ("PutItem", put_request),
    ("DeleteItem", delete_request),
    ("UpdateItem", update_request),
];

/// The WHOLE message `operation` states for a combining member carrying `value`: the clause its
/// own form publishes, inside the envelope that operation counts such a clause in.
///
/// The KEYED read, the keyed UPDATE and the keyed DELETE name the member path and the rejected
/// value; the table WALK and the single-item PUT state the requirement alone. The three
/// single-item writes count the clause; the two paged reads state it bare.
fn operator_refusal(operation: &str, value: &str) -> String {
    let clause = match operation {
        "Scan" | "PutItem" => format!(
            "Failed to satisfy constraint: Member must satisfy enum value set: \
             {REQUIREMENT_ALONE_SET}"
        ),
        _ => enum_value_set_clause(value, MEMBER_PATH, &DECLARED),
    };
    format!("{}{clause}", envelope(operation))
}

/// The envelope `operation` states a clause about one of its condition members inside.
fn envelope(operation: &str) -> &'static str {
    match operation {
        "Scan" | "Query" => "",
        _ => ENVELOPE,
    }
}

/// An emulator holding one active table and one item for the keyed read to find and the
/// expectation maps to be read against.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "k1"}, "doc": {"S": "beta"}}}),
    )
    .await;
    router
}

/// The seeded item as it stands right now, so a refused call can be shown to have stored
/// nothing.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}}, "ConsistentRead": true}),
    )
    .await
    .get("Item")
    .cloned()
    .unwrap_or(Value::Null)
}

/// The spellings of the combining operator the rows below reject: a value of no enum, a declared
/// value in the wrong case, and the spelling the requirement-alone clause itself lists — which
/// that clause's own set names and the member's enum does not declare, so it is refused like any
/// other value outside the set.
const REJECTED: [&str; 3] = ["XOR", "and", "ALL"];

#[tokio::test]
async fn the_combining_members_value_set_is_answered_before_the_compared_value_rules() {
    let router = seeded().await;
    let before = stored(&router).await;

    // Each row: the second defect the request carries beside the rejected operator, and the map
    // carrying it. The rows vary the RULE that second value breaks — the documented nesting
    // ceiling at one level past it and far past it, and a set with no members — because the rule
    // under test is about which check answers.
    let defects: [(&str, Value); 3] = [
        (
            "a compared value one level past the documented nesting depth",
            two_entries(nested(MAX_ATTRIBUTE_DEPTH + 1)),
        ),
        (
            "a compared value far past the documented nesting depth",
            two_entries(nested(MAX_ATTRIBUTE_DEPTH + 8)),
        ),
        (
            "a compared string set with no members",
            two_entries(json!({"SS": []})),
        ),
    ];

    for (index, value) in REJECTED.iter().enumerate() {
        for (defect, conditions) in &defects {
            for (operation, request) in CARRIERS {
                let case = format!("{operation} carrying {value:?} beside {defect}");
                let expected = operator_refusal(operation, value);
                let suffix = index.to_string();
                let stated = refusal(
                    &router,
                    &case,
                    operation,
                    request(value, conditions, &suffix),
                )
                .await;
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case \"the seeded item\": a refused call must store nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The CONTRAST: the same maps with a DECLARED operator are told about the compared value
/// instead, in the form the member the map arrived in states such a clause in — which is what
/// makes the rows above about precedence rather than about carrying a deep value at all.
#[tokio::test]
async fn a_declared_operator_leaves_the_compared_value_rule_to_answer() {
    let router = seeded().await;
    let before = stored(&router).await;

    let conditions = two_entries(nested(MAX_ATTRIBUTE_DEPTH + 1));
    for (index, operator) in DECLARED.iter().enumerate() {
        for (operation, request) in CARRIERS {
            let case = format!("{operation} carrying the declared {operator:?} beside a deep value");
            let expected = format!("{}{NESTING}", envelope(operation));
            let suffix = format!("c{index}");
            let stated = refusal(
                &router,
                &case,
                operation,
                request(operator, &conditions, &suffix),
            )
            .await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case \"the seeded item\": a refused call must store nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The CONTROL: every declared value, beside a map this service can read, is SERVED on each
/// carrier — so the rows above refuse what they refuse because of the member's value and the
/// compared value, and not because the requests themselves cannot be served.
#[tokio::test]
async fn a_declared_operator_beside_a_sound_map_is_served_on_every_carrier() {
    let router = seeded().await;

    for (index, operator) in DECLARED.iter().enumerate() {
        for (operation, request) in CARRIERS {
            let case = format!("{operation} carrying the declared {operator:?}");
            // A write states its intent through the expectation map, so the control sends one
            // that HOLDS for the item it addresses; a read narrows its result with a filter,
            // which selects whatever it selects.
            let conditions = match operation {
                "Scan" | "Query" => sound_entries(),
                _ => held_expectations(),
            };
            let answered = ok(
                &router,
                operation,
                request(operator, &conditions, &format!("s{index}")),
            )
            .await;
            assert!(
                answered.is_object(),
                "case {case:?}: expected a served answer, got {answered}"
            );
        }
    }

    // The seeded item is still the one the suite seeded: the controls address keys of their own.
    let stored_now = stored(&router).await;
    assert_eq!(
        stored_now,
        json!({"pk": {"S": "k1"}, "doc": {"S": "beta"}}),
        "case \"the seeded item\": the controls address keys of their own, got {stored_now:?}"
    );
}
