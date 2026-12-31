// SPDX-License-Identifier: CC0-1.0

//! How a single-item write words the refusals its legacy `Expected` map earns: the count
//! preamble every one of them opens with, and the form the member that COMBINES its entries
//! is refused in.
//!
//! Two rules are pinned here, each over a TABLE spanning what it generalises over rather than
//! one recorded request:
//!
//! * RULE 1 — every refusal a malformed entry of the legacy `Expected` map earns on a
//!   single-item write carries the `<N> validation error(s) detected: ` count preamble, then the
//!   fixed `One or more parameter values were invalid: ` frame and then the service's own
//!   sentence for the rule the entry broke with the attribute it was keyed by — the one part
//!   taken from the request. A clause about the COMPARISON the entry names is one violated
//!   parameter of the member that write states its CONDITION through, and so is a clause about
//!   what the entry EXPECTS (`Value` beside `Exists`), so every one of them opens with the
//!   `<N> validation error(s) detected: ` count preamble. That holds
//!   on `PutItem`, `UpdateItem` and `DeleteItem` equally.
//!
//! * RULE 2 — the clause a `ConditionalOperator` outside its value set earns on that same path
//!   follows the OPERATION: the table WALK and the single-item PUT state the requirement ALONE,
//!   over the set that form publishes, while the keyed UPDATE and the keyed DELETE name the
//!   member path and the
//!   rejected value over the values the member's enum declares. Either way it is counted in that
//!   write's preamble, and either way it is answered AHEAD of the documented nesting ceiling that
//!   a compared value nested past the limit breaks on its own — a defect of the request's own
//!   members precedes every rule about what those members compare.
//!
//! The rows span the entry's member combination, the attribute the entry is keyed by, the
//! rejected operator's spelling and all three writes; the depth arm is driven at one level past
//! the documented ceiling and far past it, so the precedence is about the ORDER of the two
//! checks rather than about one depth. Everything is driven over the wire through the same
//! `MultiServiceRouter` the emulator's front doors use, and the seeded item is read back, so a
//! refused write is shown to have stored nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::probe::{enum_value_set_clause, refusal, refusal_coded};
use crate::table_items::create_active_table;

/// The table every row addresses.
const TABLE: &str = "ExpectedRefusalPreamble";

/// The count preamble a write's refusal of its own `Expected` map opens with.
const PREAMBLE: &str = "1 validation error detected: ";

/// The frame every refusal of a parameter VALUE carries behind that preamble.
const INVALID: &str = "One or more parameter values were invalid";

/// The values the combining member's own enum DECLARES, which the clause that names the member
/// path and the rejected value publishes
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConditionalOperator")` gives
/// `AND OR`).
const DECLARED: [&str; 2] = ["AND", "OR"];

/// The set the clause that states the REQUIREMENT ALONE publishes for the same member: the
/// combining value spelled the way the legacy condition's own prose writes it. The two forms of
/// that member's clause publish two sets, so each is pinned where it is stated rather than
/// derived from the other.
const PUBLISHED: [&str; 2] = ["ALL", "OR"];

/// AWS's fixed sentence for the documented nesting ceiling, the refusal the compared value below
/// earns on its own.
const NESTING: &str = "Nesting Levels have exceeded supported limits: Attributes in the item \
                       have nested levels beyond supported limit";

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

/// The emulator with [`TABLE`] holding one item, so a condition this service CAN read has
/// something to be evaluated against.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "k1"}, "s": {"S": "beta"}}}),
    )
    .await;
    router
}

/// The seeded item as it stands right now, for the assertion that a refused write changed
/// nothing.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": key(), "ConsistentRead": true}),
    )
    .await
    .get("Item")
    .cloned()
    .unwrap_or(Value::Null)
}

/// The three single-item writes that carry the legacy `Expected` map.
const WRITES: [&str; 3] = ["PutItem", "UpdateItem", "DeleteItem"];

/// One request of `operation` carrying `condition`'s members beside the payload that
/// operation's own model requires — `Expected` and the expression members cannot be used in one
/// request, so the update states its change the legacy way too.
fn request(operation: &str, condition: &Value) -> Value {
    let mut body = match operation {
        "PutItem" => json!({"Item": {"pk": {"S": "k1"}, "s": {"S": "written"}}}),
        "UpdateItem" => json!({
            "Key": key(),
            "AttributeUpdates": {"s": {"Action": "PUT", "Value": {"S": "gamma"}}},
        }),
        _ => json!({"Key": key()}),
    };
    body["TableName"] = json!(TABLE);
    for (member, value) in condition
        .as_object()
        .expect("a condition is an object of request members")
    {
        body[member.as_str()] = value.clone();
    }
    body
}

/// RULE 1: every refusal a malformed `Expected` entry earns opens with the parameter-value
/// frame behind the count preamble, on every write that carries the map — for a clause about the
/// COMPARISON the entry names and for one about what the entry EXPECTS alike.
#[tokio::test]
async fn every_expected_entry_refusal_opens_with_the_parameter_value_frame() {
    let router = seeded().await;
    let before = stored(&router).await;

    // (case, the entry, the service's sentence for the rule it broke, whether the clause is
    // counted in the write's envelope — every one of them is, since each is one violation of the
    // `Expected` member the write stated its condition through). The rows span every
    // member combination an entry can get wrong: the three about what the entry EXPECTS, and
    // the ones about the comparison it names.
    let entries: Vec<(&str, Value, &str, bool)> = vec![
        (
            "an expectation of existence with no value",
            json!({"Exists": true}),
            "Value must be provided when Exists is true for Attribute",
            true,
        ),
        (
            "a value beside an expectation of absence",
            json!({"Exists": false, "Value": {"S": "beta"}}),
            "Value cannot be used when Exists is false for Attribute",
            true,
        ),
        (
            "an entry stating neither member",
            json!({}),
            "Value must be provided when Exists is null for Attribute",
            true,
        ),
        (
            "an existence test beside a comparison",
            json!({"Exists": true, "ComparisonOperator": "NOT_NULL"}),
            "Exists and ComparisonOperator cannot be used together for Attribute",
            true,
        ),
        (
            "a value beside the operands of a comparison",
            json!({"ComparisonOperator": "EQ", "Value": {"S": "beta"},
                   "AttributeValueList": [{"S": "beta"}]}),
            "Value and AttributeValueList cannot be used together for Attribute",
            true,
        ),
    ];

    // The attribute the entry is keyed by is the clause's one variable part, so each row is
    // driven under two names of different shapes.
    for (case, entry, sentence, counted) in entries {
        for attribute in ["attr", "a.b[0]#c"] {
            for operation in WRITES {
                let case = format!("{case} keyed by {attribute:?} on {operation}");
                let condition = json!({"Expected": {attribute: entry.clone()}});
                let stated = refusal(&router, &case, operation, request(operation, &condition))
                    .await;
                let preamble = if counted { PREAMBLE } else { "" };
                let expected = format!("{preamble}{INVALID}: {sentence}: {attribute}");
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected the message {expected:?}, got {stated:?}"
                );
            }
        }
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case the seeded item: every refused write above must change nothing, expected \
         {before:?}, got {after:?}"
    );
}

/// The CONTROL for RULE 1: an entry this service CAN read states a condition that is EVALUATED,
/// so the rows above are about how a refusal is worded and not about carrying a legacy map.
#[tokio::test]
async fn an_expected_entry_the_service_can_read_is_evaluated_instead() {
    let router = seeded().await;

    // A condition the stored item does not satisfy: the evaluated refusal, a different error
    // class from every row above, and the item stays as it was.
    let stated = refusal_coded(
        &router,
        "a readable entry the item does not satisfy",
        "DeleteItem",
        request(
            "DeleteItem",
            &json!({"Expected": {"s": {"Value": {"S": "not-what-is-stored"}}}}),
        ),
        "ConditionalCheckFailedException",
    )
    .await;
    assert_eq!(
        stated, "The conditional request failed",
        "case a readable entry the item does not satisfy: expected the evaluated refusal, got \
         {stated:?}"
    );

    // ...and a condition that HOLDS is served, so the map really is being read.
    ok(
        &router,
        "PutItem",
        request(
            "PutItem",
            &json!({"Expected": {"s": {"Value": {"S": "beta"}}}}),
        ),
    )
    .await;
    let after = stored(&router).await;
    assert_eq!(
        after["s"],
        json!({"S": "written"}),
        "case a readable entry the item satisfies: expected the write to land, got {after:?}"
    );
}

/// The whole message `operation` states for a combining member carrying `value`: the keyed
/// UPDATE and the keyed DELETE name the member path and the rejected value, while the
/// single-item PUT states the requirement ALONE over the set that form publishes — the words the
/// check the SERVICE makes of that member states. Both inside that write's own preamble.
fn combining_refusal(operation: &str, value: &str) -> String {
    if operation == "PutItem" {
        return format!(
            "{PREAMBLE}Failed to satisfy constraint: Member must satisfy enum value set: [{}]",
            PUBLISHED.join(", ")
        );
    }
    let clause = enum_value_set_clause(value, "conditionalOperator", &DECLARED);
    format!("{PREAMBLE}{clause}")
}

/// RULE 2: the form of the combining member's clause follows the operation, and the clause is
/// answered ahead of the nesting ceiling a compared value breaks on its own.
#[tokio::test]
async fn the_combining_members_clause_follows_the_write_and_precedes_the_nesting_ceiling() {
    let router = seeded().await;
    let before = stored(&router).await;

    // Two entries, so the member HAS a map to combine and the clause under test is the one
    // about its VALUE. The rows vary the rejected spelling — a value of no enum, a declared
    // value in the wrong case, a value of another enum, and the spelling the legacy condition's
    // own prose writes the combining value in, which the member's enum does not declare.
    let two = json!({"a": {"Exists": false}, "b": {"Exists": false}});
    for value in ["XOR", "and", "ALL_OLD", "ALL"] {
        for operation in WRITES {
            let case = format!("{operation} carrying the operator {value:?}");
            let condition = json!({"ConditionalOperator": value, "Expected": two.clone()});
            let stated = refusal(&router, &case, operation, request(operation, &condition)).await;
            let expected = combining_refusal(operation, value);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // ...and the same clause is answered where the request ALSO carries a compared value past
    // the documented nesting ceiling, which that value earns on its own once the operator is
    // one the member accepts. Driven one level past the ceiling and far past it.
    for levels in [MAX_ATTRIBUTE_DEPTH + 1, MAX_ATTRIBUTE_DEPTH + 8] {
        let deep = json!({
            "a": {"ComparisonOperator": "EQ", "AttributeValueList": [nested(levels)]},
            "b": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "leaf"}]},
        });
        for operation in WRITES {
            let case = format!("{operation} combining a value {levels} levels deep");
            // The operator outside the set is reported, not the depth — in the form that
            // operation states such a clause in.
            let condition = json!({"ConditionalOperator": "XOR", "Expected": deep.clone()});
            let stated = refusal(&router, &case, operation, request(operation, &condition)).await;
            let expected = combining_refusal(operation, "XOR");
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the operator's own clause {expected:?}, got {stated:?}"
            );

            // ...and with an operator the member DOES accept, the same request earns the
            // depth's own sentence, so the rows above report the operator because it is read
            // first and not because the depth goes unchecked.
            let case = format!("{case} under an accepted operator");
            let accepted = json!({"ConditionalOperator": "OR", "Expected": deep.clone()});
            let stated = refusal(&router, &case, operation, request(operation, &accepted)).await;
            let expected = format!("{PREAMBLE}{NESTING}");
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the nesting sentence {expected:?}, got {stated:?}"
            );
        }
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case the seeded item: every refused write above must change nothing, expected \
         {before:?}, got {after:?}"
    );
}
