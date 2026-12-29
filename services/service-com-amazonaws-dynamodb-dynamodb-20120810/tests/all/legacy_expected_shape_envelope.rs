// SPDX-License-Identifier: CC0-1.0

//! How a refusal about the SHAPE of a legacy `Expected` entry is stated, driven end to end
//! over the three conditional writes.
//!
//! The rule under test: an `Expected` entry states its expectation through `Value`, `Exists`,
//! `ComparisonOperator` and `AttributeValueList` ("Value and Exists are incompatible with
//! AttributeValueList and ComparisonOperator. Note that if you use both sets of parameters at
//! once, DynamoDB will return a ValidationException"), and an entry whose members cannot be
//! read as an expectation is refused 400 `ValidationException` with the clause for the rule it
//! broke, opening with the fixed `One or more parameter values were invalid: ` and naming the
//! attribute whose entry carried it — the one part taken from the request. The CLAUSE is the
//! same on every write that carries the map, and so is the FORM each FAMILY of it takes: a
//! clause about the COMPARISON an entry names is a violation of the parameters of the member a
//! write states its CONDITION through, counted inside the `<N> validation error(s) detected: `
//! envelope on all three writes, while a clause about the EXPECTATION an entry states (`Value`
//! beside `Exists`) is the condition code's own sentence and is stated bare on all three.
//! The comparison clauses, raised by the same checks about the
//! legacy filter of a READ, are stated bare there too: a read narrows a result rather than
//! stating an intent.
//!
//! The rows span what the rule generalises over:
//!
//! * every clause of the family — an expectation of existence with no value, a value beside an
//!   expectation of absence, an entry stating neither member, the two pairs that state one half
//!   of the condition twice, a comparison with nothing to compare, and operands naming no
//!   comparison;
//! * both families, so both are read side by side;
//! * all three conditional writes, each carrying the payload its own model requires, so one
//!   clause set is read on every write that can carry the map;
//! * the ATTRIBUTE the entry is keyed by, which is the clause's only variable part — one row
//!   per clause keys the entry by a different name, so a clause that hard-codes one fails;
//! * the COUNT the envelope states, which is the number of defects folded into the one message:
//!   one entry stating one defect of the comparison it names is counted once by every write that
//!   carries the map, under attribute names of every shape the member admits;
//! * and the control: an entry this service CAN read states a condition that is evaluated, so
//!   the refusals above are about the entry's shape rather than about the legacy map itself.
//!
//! Nothing here is written back: every row reads the addressed item afterwards to show the
//! refused write stored nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every row addresses.
const TABLE: &str = "LegacyExpectedShape";

/// The clause every refusal of a parameter value opens with.
const INVALID: &str = "One or more parameter values were invalid";

/// The envelope a write that states its condition through `Expected` counts such a clause in.
const ENVELOPE: &str = "1 validation error detected: ";

/// The one seeded item's key, which every row addresses.
fn key() -> Value {
    json!({"pk": {"S": "k1"}})
}

/// The emulator with [`TABLE`] holding one item: `s` carries text, so a readable `Expected`
/// entry has something to compare against.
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

/// The seeded item as it stands right now, for the assertion that a refused write stored
/// nothing.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(router, "GetItem", json!({"TableName": TABLE, "Key": key()}))
        .await
        .get("Item")
        .cloned()
        .unwrap_or(Value::Null)
}

/// One conditional write, with the payload beside its condition that its own model requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    Put,
    Update,
    Delete,
}

/// Every conditional write that carries the legacy `Expected` map.
const WRITES: [Write; 3] = [Write::Put, Write::Update, Write::Delete];

impl Write {
    fn operation(self) -> &'static str {
        match self {
            Self::Put => "PutItem",
            Self::Update => "UpdateItem",
            Self::Delete => "DeleteItem",
        }
    }

    /// The whole request this write sends with `expected` as its condition: the item it
    /// stores, the legacy update it applies, or the key alone — `Expected` and the expression
    /// members cannot be used in one request, so the update states its write the legacy way.
    fn request(self, expected: Value) -> Value {
        let mut request = match self {
            Self::Put => json!({"Item": {"pk": {"S": "k1"}, "s": {"S": "written"}}}),
            Self::Update => json!({
                "Key": key(),
                "AttributeUpdates": {"s": {"Action": "PUT", "Value": {"S": "gamma"}}},
            }),
            Self::Delete => json!({"Key": key()}),
        };
        request["TableName"] = json!(TABLE);
        request["Expected"] = expected;
        request
    }
}

/// The whole message a write states a clause about an `Expected` entry in, per FAMILY:
/// `Expected` is the member each of them states its condition through, so a clause about the
/// COMPARISON an entry names is counted by every one of them — and so is one about an entry
/// that states NO expectation at all — while a clause about an expectation the entry DOES state
/// is the condition code's own sentence and is stated bare ([`Family`]).
fn message_for(clause: &str, family: Family) -> String {
    match family {
        Family::Expectation => clause.to_string(),
        Family::NoExpectation | Family::Comparison => format!("{ENVELOPE}{clause}"),
    }
}

/// Which part of an `Expected` entry a clause is about, kept as a column of the table below so
/// each row states which of the families it exercises — which is what decides whether the
/// clause is counted in the write's envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// The members an expectation is STATED through: `Value` beside `Exists`.
    Expectation,
    /// An entry stating NEITHER of those members, which states no expectation at all.
    NoExpectation,
    /// The comparison an entry names, and the operands it names it over.
    Comparison,
}

/// RULE: every clause of the `Expected`-entry shape family is the same sentence on all three
/// writes — the comparison family and the expectation family alike, with the attribute the
/// entry was keyed by as the one variable part — and each is stated in the form its own family
/// takes: the comparison family and the entry that states no expectation counted in that
/// write's validation envelope, the expectation family bare.
#[tokio::test]
async fn an_expected_entrys_shape_clause_is_stated_the_one_way_on_every_write() {
    let router = seeded().await;
    let before = stored(&router).await;

    // (case, the attribute the entry is keyed by, the entry, the clause it earns, the family it
    // belongs to). Every row keys its entry by its own attribute name, so a clause that states
    // some other name — or none — fails here.
    let rows: Vec<(&str, &str, Value, String, Family)> = vec![
        (
            "an expectation of existence with no value",
            "alpha",
            json!({"Exists": true}),
            format!("{INVALID}: Value must be provided when Exists is true for Attribute: alpha"),
            Family::Expectation,
        ),
        (
            "a value beside an expectation of absence",
            "bravo",
            json!({"Exists": false, "Value": {"S": "beta"}}),
            format!("{INVALID}: Value cannot be used when Exists is false for Attribute: bravo"),
            Family::Expectation,
        ),
        (
            "an entry stating neither member",
            "charlie",
            json!({}),
            format!("{INVALID}: Value must be provided when Exists is null for Attribute: charlie"),
            Family::NoExpectation,
        ),
        (
            "an existence test beside a comparison",
            "delta",
            json!({"Exists": true, "ComparisonOperator": "NOT_NULL"}),
            format!(
                "{INVALID}: Exists and ComparisonOperator cannot be used together for \
                 Attribute: delta"
            ),
            Family::Comparison,
        ),
        (
            "a value beside the operands of a comparison",
            "echo",
            json!({"ComparisonOperator": "EQ", "Value": {"S": "beta"},
                   "AttributeValueList": [{"S": "beta"}]}),
            format!(
                "{INVALID}: Value and AttributeValueList cannot be used together for \
                 Attribute: echo"
            ),
            Family::Comparison,
        ),
        (
            "a comparison with nothing to compare",
            "foxtrot",
            json!({"ComparisonOperator": "EQ"}),
            format!(
                "{INVALID}: Value or AttributeValueList must be used with ComparisonOperator: \
                 EQ for Attribute: foxtrot"
            ),
            Family::Comparison,
        ),
        (
            "operands naming no comparison",
            "golf",
            json!({"AttributeValueList": [{"S": "beta"}]}),
            format!(
                "{INVALID}: AttributeValueList can only be used with a ComparisonOperator for \
                 Attribute: golf"
            ),
            Family::Comparison,
        ),
    ];

    for (case, attribute, entry, clause, family) in rows {
        for write in WRITES {
            let case = format!("{case} ({family:?}) on {}", write.operation());
            let expected = message_for(&clause, family);
            let stated = crate::probe::refusal(
                &router,
                &case,
                write.operation(),
                write.request(json!({attribute: entry.clone()})),
            )
            .await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the message {expected:?}, got {stated:?}"
            );
        }
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case the seeded item: a refused write must store nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The CONTROL for the rule: an entry this service CAN read states a condition that is
/// EVALUATED, so each write above was refused for the entry's shape rather than for carrying a
/// legacy map at all.
#[tokio::test]
async fn an_expected_entry_the_service_can_read_states_a_condition_that_is_evaluated() {
    // A condition that HOLDS for the stored item, through each write: the request is served.
    // Each write gets its own seeded store, so one row's write cannot decide the next row's
    // condition.
    for write in [Write::Put, Write::Update] {
        let router = seeded().await;
        let case = format!("a readable entry on {}", write.operation());
        ok(
            &router,
            write.operation(),
            write.request(json!({"s": {"Value": {"S": "beta"}}})),
        )
        .await;
        let item = stored(&router).await;
        assert!(
            item.is_object(),
            "case {case:?}: the write the condition admitted must leave the item in place, got \
             {item:?}"
        );
    }

    let router = seeded().await;
    // And a condition the stored item does NOT satisfy is the evaluated refusal, which is a
    // different error class from every row above.
    let stated = crate::probe::refusal_coded(
        &router,
        "a readable entry the item does not satisfy",
        "DeleteItem",
        Write::Delete.request(json!({"s": {"Value": {"S": "not-what-is-stored"}}})),
        "ConditionalCheckFailedException",
    )
    .await;
    assert_eq!(
        stated, "The conditional request failed",
        "case a readable entry the item does not satisfy: expected the evaluated refusal, got \
         {stated:?}"
    );
    let item = stored(&router).await;
    assert!(
        item.is_object(),
        "case the seeded item: the refused delete must remove nothing, got {item:?}"
    );
}

/// RULE: the envelope states the COUNT of defects folded into the one message, so an `Expected`
/// map whose single entry states one defect of the COMPARISON it names is counted ONCE —
/// whatever the entry is keyed by and whichever write carried the map.
///
/// The rows vary the one variable part of the clause, the attribute name, over the shapes
/// `AttributeName` admits (`AttributeName` is a plain string, so a name of any length and any
/// character is a name this map can be keyed by), and each is read on all three writes.
#[tokio::test]
async fn one_defective_expected_entry_is_counted_once_on_every_write() {
    let router = seeded().await;

    // (case, the attribute the entry is keyed by). The names span what the member admits: a
    // plain one, one carrying the separators a path is written with, one of a single character,
    // and a long one.
    let names: Vec<(&str, String)> = vec![
        ("a plain name", "guard".to_string()),
        ("a name written like a path", "a.b[0]#c".to_string()),
        ("a single-character name", "x".to_string()),
        ("a long name", "n".repeat(255)),
    ];

    for (case, attribute) in &names {
        let attribute = attribute.as_str();
        for write in WRITES {
            let case = format!("{case} on {}", write.operation());
            let stated = crate::probe::refusal(
                &router,
                &case,
                write.operation(),
                write.request(json!({attribute: {"ComparisonOperator": "EQ"}})),
            )
            .await;
            let clause = format!(
                "{INVALID}: Value or AttributeValueList must be used with ComparisonOperator: EQ \
                 for Attribute: {attribute}"
            );
            let expected = message_for(&clause, Family::Comparison);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the message {expected:?}, got {stated:?}"
            );
            // The count is stated once: a message carrying the envelope twice, or a count of
            // anything but one where there is one, is a different sentence from AWS's.
            assert_eq!(
                stated.matches(ENVELOPE).count(),
                1,
                "case {case:?}: expected the one count this write states, got {stated:?}"
            );
        }
    }

    assert!(
        stored(&router).await.is_object(),
        "case the seeded item: every refused write above must leave the item in place"
    );
}
