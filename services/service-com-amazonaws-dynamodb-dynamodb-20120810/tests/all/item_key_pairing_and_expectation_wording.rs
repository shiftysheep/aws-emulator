// SPDX-License-Identifier: CC0-1.0

//! How a SINGLE-ITEM write words a refusal about the key it reads out of the item, and how
//! it words a refusal about what one entry of the legacy `Expected` map expects.
//!
//! Every suite here is a TABLE spanning what its rule generalises over rather than one
//! recorded request, and every assertion names its case and the value it actually read.
//!
//! RULE 1 — a primary key is an ORDERED pair of values (a partition key and, where the
//! schema declares one, a sort key), so the key values an `Item` carries for the attributes
//! the `KeySchema` declares are read in that schema's order and the n-th value read is held
//! to the type the n-th element is declared with, BEFORE any element the item gives no value
//! for is reported. An item SHORT of a declared key attribute therefore hands an element a
//! value read for another attribute, and a pairing whose two types differ is refused as that
//! element's type mismatch ("One or more parameter values were invalid: Type mismatch for key
//! <element> expected: <declared> actual: <supplied>", naming the ELEMENT); only a pairing
//! whose types agree reaches the element the item carries no value for, which is named by
//! the sentence for that defect ("One or more parameter values were invalid: Missing the key
//! <name> in the item"). The rows span the schema's arity, WHICH declared key the item
//! carries, whether the paired types agree, and the item that carries no key attribute at
//! all. The members that name the key as a WHOLE keep their one key-schema sentence,
//! whichever of the two defects it was.
//!
//! The shape that establishes RULE 1 is a table keyed `pk` (`HASH`, `S`) and `sk` (`RANGE`,
//! `N`) written with an item carrying `sk` alone: the service answers the mismatch of the
//! PARTITION key against the type that sort-key value carries ("expected: S actual: N"),
//! naming an attribute the item does not carry at all, which is why the pairing — and not a
//! per-name lookup — is what the walk implements.
//!
//! RULE 2 — a refusal about an expectation one `Expected` entry STATES through the two
//! members an expectation is read off (`Value` beside `Exists`) is read by the condition code
//! itself and counts no violation of the request, so it is stated BARE, outside the
//! `<N> validation error(s) detected: ` count preamble a refusal about the COMPARISON an entry
//! names carries: the parameter-value clause and the rule's sentence alone. An entry that
//! states NO expectation at all is the other half: the condition code read nothing, so what is
//! reported is the `Expected` member the request sent, counted in that preamble. The rows span
//! the `Value`/`Exists` combinations and the three single-item writes. A violated model
//! CONSTRAINT on the same requests states the preamble, which is the control the last row
//! reads back.

use serde_json::{json, Value};

use crate::emulator::{emulator, ok};
use crate::probe::{enum_value_set_clause, refusal};
use crate::table_items::create_active_table;

/// The clause every refusal of a parameter value in this service opens with.
const INVALID_PARAMETER: &str = "One or more parameter values were invalid";

/// The count preamble a refusal about a member of a write's own request opens with.
const COUNT_PREAMBLE: &str = "1 validation error detected: ";

/// The one sentence a key that is not the table's primary key is refused with, which the
/// members naming the key as a whole state for either defect.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The sentence a key attribute of another type than the schema declares earns, naming the
/// ELEMENT it was read for.
fn type_mismatch(element: &str, declared: &str, supplied: &str) -> String {
    format!(
        "{INVALID_PARAMETER}: Type mismatch for key {element} expected: {declared} actual: \
         {supplied}"
    )
}

/// The sentence an element the item carries no value for earns, naming that element.
fn missing_the_key(element: &str) -> String {
    format!("{INVALID_PARAMETER}: Missing the key {element} in the item")
}

// ===========================================================================
// RULE 1. The key values an item carries are paired with the schema in order
// ===========================================================================

#[tokio::test]
async fn an_item_short_of_a_key_attribute_is_held_to_the_element_it_was_paired_with() {
    let router = emulator();
    // The declared types differ between the two elements of `Pairs`, agree between those of
    // `Twins`, and `Simple` declares one element — so the rows below span both outcomes of
    // the pairing and both arities.
    create_active_table(&router, "Simple", &[("pk", "HASH", "S")]).await;
    create_active_table(&router, "Pairs", &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;
    create_active_table(&router, "Twins", &[("pk", "HASH", "S"), ("sk", "RANGE", "S")]).await;
    create_active_table(&router, "Numbers", &[("pk", "HASH", "N"), ("sk", "RANGE", "S")]).await;

    // Each row: the case, the table, the item the write carries, and the whole message the
    // refusal must state.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            // The sort key's value is paired with the partition key the item left out, and
            // the two types differ: the refusal names the ELEMENT it was paired with and
            // the type that value carries.
            "only the sort key, whose type the partition key does not declare",
            "Pairs",
            json!({"sk": {"N": "1"}}),
            type_mismatch("pk", "S", "N"),
        ),
        (
            "only the sort key, with a spare attribute beside it",
            "Pairs",
            json!({"sk": {"N": "1"}, "note": {"S": "plain"}}),
            type_mismatch("pk", "S", "N"),
        ),
        (
            // The same pairing the other way round: the partition key is declared `N` here,
            // so the `S` value read for the sort key is the mismatch.
            "only the sort key against a numeric partition key",
            "Numbers",
            json!({"sk": {"S": "s"}}),
            type_mismatch("pk", "N", "S"),
        ),
        (
            // The pairing's types AGREE, so the walk reaches the element the item carries
            // no value for, which it names: the partition key.
            "only the sort key, whose type the partition key also declares",
            "Twins",
            json!({"sk": {"S": "s"}}),
            missing_the_key("pk"),
        ),
        (
            // The partition key's own value is paired with its own element, so the element
            // with nothing left to pair is the sort key the item left out.
            "only the partition key",
            "Pairs",
            json!({"pk": {"S": "k"}}),
            missing_the_key("sk"),
        ),
        (
            // No key attribute at all: nothing is paired, and the element the schema
            // declares first is reported as the key the item gave no value for.
            "no key attribute at all",
            "Pairs",
            json!({"note": {"S": "plain"}}),
            missing_the_key("pk"),
        ),
        ("an empty item", "Pairs", json!({}), missing_the_key("pk")),
        (
            "no key attribute at all against a one-element schema",
            "Simple",
            json!({"note": {"S": "plain"}}),
            missing_the_key("pk"),
        ),
        (
            // One element, carried with a type the schema does not declare for it: the
            // element is paired with its OWN value, which is the mismatch this rule states
            // for a complete item too.
            "the only key attribute, of another type",
            "Simple",
            json!({"pk": {"N": "1"}}),
            type_mismatch("pk", "S", "N"),
        ),
    ];

    for (case, table, item, expected) in rows {
        let stated = refusal(
            &router,
            case,
            "PutItem",
            json!({"TableName": table, "Item": item}),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The members that name the key as a WHOLE state their one key-schema sentence for
    // either defect, so the rows above are about the `Item` member's own wording.
    let whole_key: Vec<(&str, &str, Value)> = vec![
        (
            "a batched put carrying only the sort key",
            "BatchWriteItem",
            json!({"RequestItems": {"Pairs": [{"PutRequest": {"Item": {"sk": {"N": "1"}}}}]}}),
        ),
        (
            "a key member carrying only the sort key",
            "GetItem",
            json!({"TableName": "Pairs", "Key": {"sk": {"N": "1"}}}),
        ),
    ];
    for (case, operation, body) in whole_key {
        let stated = refusal(&router, case, operation, body).await;
        assert_eq!(
            stated, KEY_SCHEMA_MISMATCH,
            "case {case:?}: expected {KEY_SCHEMA_MISMATCH:?}, got {stated:?}"
        );
    }

    // An item giving every declared key a value of its declared type is written and reads
    // back, so every row above is about the key the item was short of.
    ok(
        &router,
        "PutItem",
        json!({"TableName": "Pairs", "Item": {"pk": {"S": "k"}, "sk": {"N": "1"}}}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": "Pairs", "Key": {"pk": {"S": "k"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        read["Item"],
        json!({"pk": {"S": "k"}, "sk": {"N": "1"}}),
        "case a complete item: expected the item back, got {read}"
    );
}

// ===========================================================================
// RULE 2. What an `Expected` entry expects is refused with the sentence alone
// ===========================================================================

#[tokio::test]
async fn an_expectation_refusal_states_the_sentence_alone() {
    let router = emulator();
    create_active_table(&router, "Expectations", &[("pk", "HASH", "S")]).await;
    let key = json!({"pk": {"S": "k"}});

    // Each row: the case, the `Expected` entry, the sentence behind the parameter-value
    // clause, and the preamble that sentence is stated under. The rows span the
    // `Value`/`Exists` combinations an entry can state an expectation through, including the
    // entry that states NONE of them, which is the one counted in the preamble.
    let entries: Vec<(&str, Value, &str, &str)> = vec![
        (
            "Exists true with no Value",
            json!({"Exists": true}),
            "Value must be provided when Exists is true for Attribute: attr",
            "",
        ),
        (
            "neither Value nor Exists",
            json!({}),
            "Value must be provided when Exists is null for Attribute: attr",
            COUNT_PREAMBLE,
        ),
        (
            "Exists false beside a Value",
            json!({"Exists": false, "Value": {"S": "v"}}),
            "Value cannot be used when Exists is false for Attribute: attr",
            "",
        ),
    ];

    // Each write that carries the map, with the request members it states its key through.
    let writes: Vec<(&str, Value)> = vec![
        (
            "PutItem",
            json!({"TableName": "Expectations", "Item": {"pk": {"S": "k"}}}),
        ),
        (
            "DeleteItem",
            json!({"TableName": "Expectations", "Key": key.clone()}),
        ),
        (
            // The legacy `Expected` map may not be combined with an expression member, so
            // the update states its change through the legacy map beside it.
            "UpdateItem",
            json!({"TableName": "Expectations", "Key": key.clone(),
                   "AttributeUpdates": {"note": {"Action": "PUT", "Value": {"S": "x"}}}}),
        ),
    ];

    for (case, entry, sentence, preamble) in &entries {
        for (operation, request) in &writes {
            let mut body = request.clone();
            body["Expected"] = json!({"attr": entry});
            let stated = refusal(&router, case, operation, body).await;
            let expected = format!("{preamble}{INVALID_PARAMETER}: {sentence}");
            assert_eq!(
                stated, expected,
                "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The control: a violated CONSTRAINT the model declares on an input member of the same
    // request states the count preamble, so the rows above state the expectation's own
    // sentence bare rather than this operation dropping every preamble.
    let stated = refusal(
        &router,
        "a value outside a modelled enum",
        "DeleteItem",
        json!({"TableName": "Expectations", "Key": key, "ReturnItemCollectionMetrics": "Q"}),
    )
    .await;
    let expected = format!(
        "{COUNT_PREAMBLE}{}",
        enum_value_set_clause("Q", "returnItemCollectionMetrics", &["SIZE", "NONE"])
    );
    assert_eq!(
        stated, expected,
        "case a value outside a modelled enum: expected {expected:?}, got {stated:?}"
    );
}
