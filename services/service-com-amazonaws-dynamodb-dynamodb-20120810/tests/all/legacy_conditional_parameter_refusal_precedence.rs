// SPDX-License-Identifier: CC0-1.0

//! How a single-item write refuses the LEGACY CONDITIONAL PARAMETERS it states its condition
//! through, driven end to end.
//!
//! RULE under test: a refusal about the legacy members a single-item write states its CONDITION
//! through — one `Expected` entry's shape, a value that entry compares against, and the
//! `ConditionalOperator` that combines the map's entries — is settled from the REQUEST alone, so
//! it is answered identically whether or not the table the request named exists, and it is stated
//! inside the `<N> validation error(s) detected: ` envelope, exactly as a clause about that
//! write's `ConditionExpression` is. The same request with a condition this service CAN read
//! reaches the store instead: the missing table where the table is missing, and the evaluated
//! condition where it is there.
//!
//! The rows span what the rule generalises over:
//!
//! * the CLAUSE FAMILY: a comparison with nothing to compare, operands naming no comparison, the
//!   documented nesting ceiling of a compared value (reached through `Value` and through
//!   `AttributeValueList`), and both arity sentences of the combining member;
//! * the parameter VALUES inside a family — two comparators and two attribute names, both of
//!   which the clause echoes off the request;
//! * the OPERATION: all three single-item writes, each carrying the payload its own model
//!   requires beside the condition;
//! * whether the table the request names EXISTS, which is the axis the precedence half of the
//!   rule is about, so every row is driven BOTH ways;
//! * the documented depth itself, at the published ceiling and one past it.
//!
//! The one clause of the family that is not one sentence for all three writes — the value-set
//! clause of the combining member, whose FORM and whose published set follow the operation — is
//! driven both ways too.
//!
//! Everything is driven over the wire, and the seeded item is read back at the end, so a refused
//! write is shown to have stored nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::probe::{refusal, refusal_coded};
use crate::table_items::create_active_table;

/// The table the "present" half of every row addresses.
const TABLE: &str = "LegacyConditionalParameters";

/// A table name nothing here creates, which is what makes the existence check decide.
const ABSENT: &str = "NoSuchLegacyConditionTable";

/// The envelope a refusal about a member a write states its INTENT through is counted in.
const ENVELOPE: &str = "1 validation error detected: ";

/// The lead-in every refusal of a legacy condition PARAMETER VALUE opens with.
const INVALID: &str = "One or more parameter values were invalid";

/// AWS's fixed sentence for the documented nesting ceiling: the quota and the clause saying
/// what about the value was nested too deeply.
const NESTING: &str = "Nesting Levels have exceeded supported limits: Attributes in the item \
                       have nested levels beyond supported limit";

/// The sentence a combining member sent with no map to combine earns.
const WITHOUT_MAP: &str = "ConditionalOperator cannot be used without Filter or Expected";

/// The sentence it earns beside a map holding exactly one condition.
const NEEDS_TWO: &str =
    "ConditionalOperator can only be used when Filter or Expected has two or more elements";

/// AWS's fixed data-plane sentence for a table that is not there.
const NOT_FOUND: &str = "Requested resource not found";

/// AWS's fixed sentence for a condition this service read and the item did not satisfy.
const CONDITION_FAILED: &str = "The conditional request failed";

/// The wire code for a condition the store evaluated and found false.
const CONDITION_FAILED_CODE: &str = "ConditionalCheckFailedException";

/// The wire code for a table this account does not hold.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The documented depth a value may nest to, read off the service so the rows cannot drift from
/// the ceiling it holds.
const MAX_ATTRIBUTE_DEPTH: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_ATTRIBUTE_DEPTH;

/// The seeded item's key, which the update and the delete rows address.
fn key() -> Value {
    json!({"pk": {"S": "k1"}})
}

/// A value nesting `levels` deep, counting the value itself: `levels - 1` one-element maps
/// around a scalar leaf.
fn nested(levels: usize) -> Value {
    let mut value = json!({"S": "leaf"});
    for _ in 1..levels {
        value = json!({"M": {"a": value}});
    }
    value
}

/// The emulator with [`TABLE`] holding one item, so a condition this service can read has
/// something to be evaluated against.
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

/// The seeded item as it stands right now.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(router, "GetItem", json!({"TableName": TABLE, "Key": key()}))
        .await
        .get("Item")
        .cloned()
        .unwrap_or(Value::Null)
}

fn put(table: &str) -> Value {
    json!({"TableName": table, "Item": {"pk": {"S": "k1"}, "doc": {"S": "written"}}})
}

fn update(table: &str) -> Value {
    json!({"TableName": table, "Key": key(),
           "AttributeUpdates": {"doc": {"Action": "PUT", "Value": {"S": "gamma"}}}})
}

fn delete(table: &str) -> Value {
    json!({"TableName": table, "Key": key()})
}

/// One single-item write under test: the operation, and the request it carries its condition in,
/// built over the table a row names.
type Write = (&'static str, fn(&str) -> Value);

/// The three single-item writes, each with the payload its own model requires beside the
/// condition: `Expected` and the expression members cannot be used in one request, so the update
/// states its write the legacy way too.
const WRITES: [Write; 3] = [
    ("PutItem", put),
    ("UpdateItem", update),
    ("DeleteItem", delete),
];

/// `request` carrying the condition members of `condition`, which is an object of the members a
/// row sends.
fn carrying(mut request: Value, condition: &Value) -> Value {
    for (member, value) in condition.as_object().expect("the condition is an object of members") {
        request[member.as_str()] = value.clone();
    }
    request
}

/// One row: the case, the condition members it sends, and the CLAUSE every write earns for them.
struct Row {
    case: String,
    condition: Value,
    clause: String,
}

/// The clause a comparison with nothing to compare earns, over the operator and the attribute
/// name the request carried — the two variable parts of that sentence.
fn comparator_arity_clause(operator: &str, attribute: &str) -> String {
    format!(
        "{INVALID}: Value or AttributeValueList must be used with ComparisonOperator: \
         {operator} for Attribute: {attribute}"
    )
}

/// Every row of the family, spanning the clause families, the parameter values inside them and
/// both arity sentences of the combining member.
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    // A comparison stating no operand, over two comparators that DO compare a value
    // ("EQ : Equal", "BEGINS_WITH : Checks for a prefix" — the `ComparisonOperator` doc) and
    // two attribute names, both echoed off the request.
    for (operator, attribute) in [("EQ", "alpha"), ("BEGINS_WITH", "bravo")] {
        rows.push(Row {
            case: format!("a {operator} comparison of {attribute} with nothing to compare"),
            condition: json!({"Expected": {attribute: {"ComparisonOperator": operator}}}),
            clause: comparator_arity_clause(operator, attribute),
        });
    }
    rows.push(Row {
        case: "operands naming no comparison".to_string(),
        condition: json!({"Expected": {"charlie": {"AttributeValueList": [{"S": "x"}]}}}),
        clause: format!(
            "{INVALID}: AttributeValueList can only be used with a ComparisonOperator for \
             Attribute: charlie"
        ),
    });
    // The documented nesting ceiling, reached through each of the two members an `Expected`
    // entry can carry a compared value in.
    rows.push(Row {
        case: "a Value one level past the documented nesting depth".to_string(),
        condition: json!({"Expected": {"delta": {"Value": nested(MAX_ATTRIBUTE_DEPTH + 1)}}}),
        clause: NESTING.to_string(),
    });
    rows.push(Row {
        case: "an operand one level past the documented nesting depth".to_string(),
        condition: json!({"Expected": {"echo": {
            "ComparisonOperator": "EQ",
            "AttributeValueList": [nested(MAX_ATTRIBUTE_DEPTH + 1)],
        }}}),
        clause: NESTING.to_string(),
    });
    // The combining member's two arity sentences, selected on how many entries the map it was
    // sent to combine holds.
    rows.push(Row {
        case: "the combining member with no map to combine".to_string(),
        condition: json!({"ConditionalOperator": "AND"}),
        clause: WITHOUT_MAP.to_string(),
    });
    rows.push(Row {
        case: "the combining member beside a single condition".to_string(),
        condition: json!({"ConditionalOperator": "OR",
                          "Expected": {"foxtrot": {"Exists": false}}}),
        clause: NEEDS_TWO.to_string(),
    });
    rows
}

/// RULE: every such refusal is the same counted sentence on every write, whichever table the
/// request named.
#[tokio::test]
async fn a_legacy_conditional_parameter_refusal_is_counted_and_precedes_the_table_lookup() {
    let router = seeded().await;
    let before = stored(&router).await;

    for row in rows() {
        let expected = format!("{ENVELOPE}{}", row.clause);
        for (operation, build) in WRITES {
            for table in [TABLE, ABSENT] {
                let case = format!("{} on {operation} against {table:?}", row.case);
                let stated = refusal(
                    &router,
                    &case,
                    operation,
                    carrying(build(table), &row.condition),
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
        "case \"the seeded item\": a refused write must store nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The one clause of the family whose FORM follows the operation: a combining member outside its
/// value set. The keyed update and the keyed delete name the member path and the rejected value
/// over the set that form publishes, the single-item put states the requirement alone over the
/// set THAT form publishes, and the clause is settled before the table is looked up.
#[tokio::test]
async fn the_combining_members_value_set_clause_follows_its_form_on_either_table() {
    let router = seeded().await;
    let before = stored(&router).await;

    // Two entries, so the member HAS a map to combine and the clause under test is the one about
    // its value rather than about the map's size.
    let two = json!({"a": {"Exists": false}, "b": {"Exists": false}});

    // The rows vary the rejected value's form — a value of no enum, and a declared value in the
    // wrong case — because the clause is about the set and not about the spelling refused.
    for value in ["XOR", "and"] {
        for (operation, build) in WRITES {
            // The clause each write states: the member path and the value it refused over the
            // set that form publishes, and for the single-item put the requirement alone over
            // the set the requirement-alone form publishes.
            let expected = if operation == "PutItem" {
                format!(
                    "{ENVELOPE}Failed to satisfy constraint: Member must satisfy enum value set: \
                     [ALL, OR]"
                )
            } else {
                format!(
                    "{ENVELOPE}Value '{value}' at 'conditionalOperator' failed to satisfy \
                     constraint: Member must satisfy enum value set: [AND, OR]"
                )
            };
            for table in [TABLE, ABSENT] {
                let case = format!("{operation} carrying {value:?} against {table:?}");
                let condition = json!({"ConditionalOperator": value, "Expected": two.clone()});
                let stated = refusal(&router, &case, operation, carrying(build(table), &condition))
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
        "case \"the seeded item\": a refused write must store nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The BOUNDARY and the CONTROL: a condition this service CAN read is not refused at all — it
/// reaches the store, which answers the missing table where the table is missing and the
/// evaluated condition where it is there. Driven at the published depth as well as with a plain
/// scalar, so the rows above are about one level PAST the ceiling and not about carrying a
/// nested value.
#[tokio::test]
async fn a_readable_legacy_condition_reaches_the_store_on_either_table() {
    let router = seeded().await;
    let before = stored(&router).await;

    // Each condition names a value the seeded item does not hold, so where the table is there the
    // answer is the evaluated refusal rather than a write.
    let conditions = [
        (
            "a scalar value the item does not hold",
            json!({"Expected": {"doc": {"Value": {"S": "not-what-is-stored"}}}}),
        ),
        (
            "a value AT the documented nesting depth",
            json!({"Expected": {"doc": {"Value": nested(MAX_ATTRIBUTE_DEPTH)}}}),
        ),
        (
            "a comparison given the one operand it takes",
            json!({"Expected": {"doc": {
                "ComparisonOperator": "EQ",
                "AttributeValueList": [nested(MAX_ATTRIBUTE_DEPTH)],
            }}}),
        ),
    ];

    for (case, condition) in conditions {
        for (operation, build) in WRITES {
            let present = format!("{case} on {operation} against the table that is there");
            let stated = refusal_coded(
                &router,
                &present,
                operation,
                carrying(build(TABLE), &condition),
                CONDITION_FAILED_CODE,
            )
            .await;
            assert_eq!(
                stated, CONDITION_FAILED,
                "case {present:?}: expected {CONDITION_FAILED:?}, got {stated:?}"
            );

            let missing = format!("{case} on {operation} against the table that is not");
            let stated = refusal_coded(
                &router,
                &missing,
                operation,
                carrying(build(ABSENT), &condition),
                NOT_FOUND_CODE,
            )
            .await;
            assert_eq!(
                stated, NOT_FOUND,
                "case {missing:?}: expected {NOT_FOUND:?}, got {stated:?}"
            );
        }
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case \"the seeded item\": an unmet condition must store nothing, expected {before:?}, \
         got {after:?}"
    );
}
