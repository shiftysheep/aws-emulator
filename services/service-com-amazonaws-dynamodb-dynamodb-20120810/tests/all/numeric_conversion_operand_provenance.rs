// SPDX-License-Identifier: CC0-1.0

//! WHERE the operand in the numeric-conversion refusal comes from, on the two read surfaces that
//! take a key value straight from the request.
//!
//! The rule, one level above the recorded case (one read whose only key value carries one
//! malformed text):
//!
//! > A text an `N` carries that denotes no number at all is refused `ValidationException` (400)
//! > with the fixed sentence "The parameter cannot be converted to a numeric value", the `: `
//! > separator that belongs to it, and — behind that separator — the text THE REQUEST CARRIED for
//! > the value that was refused, taken from wherever in the request that value sat. The sentence
//! > and its separator are the fixed half of the template and that text the variable one, so a
//! > request that carried no characters at all is answered the fixed half with nothing behind it.
//!
//! [`crate::numeric_conversion_message_template`] spans the FORMS the text takes and the surfaces
//! it arrives on; what this suite spans is its PROVENANCE: which key attribute of a read's key
//! carried it, and which slot of a transactional read carried it. Those are the dimensions a
//! message built from a fixed string, or from the first value a request happens to hold, gets
//! wrong while still looking right on a single-value request — and on a transaction of up to a
//! hundred gets the echoed text is the only thing in the refusal that tells a caller which slot
//! was refused.
//!
//! Every call goes over the wire through the same router the emulator's front doors use, and each
//! test serves the same request shape with convertible texts, so neither passes by refusing
//! everything.

use serde_json::{json, Value};

use crate::emulator::{call, error_code, error_type, message, ok};
use crate::table_items::create_active_table;

/// The fixed half of the template, the separator it introduces the text with included.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value: ";

/// The whole `__type` a validation refusal carries on the wire.
const VALIDATION_TYPE: &str = "com.amazon.coral.validate#ValidationException";

/// The texts an `N` can carry that denote no number at all: no characters, whitespace, a word, a
/// sign with no digits, two decimal points, a hexadecimal spelling, an exponent with no mantissa,
/// and the not-a-number word. The forms differ, the clause does not — what each row varies here
/// is which value of the request carries the text.
const UNREADABLE: [(&str, &str); 8] = [
    ("no characters at all", ""),
    ("a space", " "),
    ("a word", "abc"),
    ("a sign with no digits", "-"),
    ("two decimal points", "1.2.3"),
    ("a hexadecimal spelling", "0x10"),
    ("an exponent with no mantissa", "e2"),
    ("the not-a-number word", "NaN"),
];

/// Assert that `answered` is the numeric-conversion refusal naming exactly `text`.
fn assert_names_the_text(case: &str, status: u16, answered: &Value, text: &str) {
    let expected = format!("{NOT_NUMERIC}{text}");
    assert_eq!(
        (status, error_code(answered).as_str(), error_type(answered)),
        (400, "ValidationException", VALIDATION_TYPE.to_string()),
        "case {case:?}: expected 400 {VALIDATION_TYPE}, got {status} with {answered}"
    );
    let stated = message(answered);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

/// The table the key rows address: BOTH key attributes are numbers, so a malformed text can
/// arrive as either half of one key and the clause has a choice of values to name.
const PAIRED_NUMBERS: &str = "NumericOperandProvenanceKeys";

/// RULE: the refused text is the one the request carried for the key value that was refused,
/// whichever half of the key schema carried it.
#[tokio::test]
async fn the_refusal_names_the_text_the_refused_key_attribute_carried() {
    let router = emulator_with_paired_number_keys().await;

    for (form, text) in UNREADABLE {
        // (which key attribute carries the malformed text, the key the read addresses)
        let placements: [(&str, Value); 2] = [
            (
                "the partition key",
                json!({"pk": {"N": text}, "sk": {"N": "7"}}),
            ),
            (
                "the sort key",
                json!({"pk": {"N": "7"}, "sk": {"N": text}}),
            ),
        ];
        for (placement, key) in placements {
            let case = format!("{form} as {placement} of a GetItem key");
            let (status, answered) = call(
                &router,
                "GetItem",
                json!({"TableName": PAIRED_NUMBERS, "Key": key}),
            )
            .await;
            assert_names_the_text(&case, status, &answered, text);
        }
    }

    // The control: the same read with convertible texts in both halves is SERVED, so the
    // refusals above are about the text and not about the request around it.
    let answered = ok(
        &router,
        "GetItem",
        json!({"TableName": PAIRED_NUMBERS, "Key": {"pk": {"N": "7"}, "sk": {"N": "7"}}}),
    )
    .await;
    assert_eq!(
        answered.get("Item"),
        None,
        "case a convertible key: the read is served and reports no item, got {answered}"
    );
}

/// RULE: on a transactional read the refused text is the one the offending SLOT carried, wherever
/// that slot sits among the gets — the transaction is refused as a whole, so the echoed text is
/// what identifies the slot.
#[tokio::test]
async fn the_refusal_names_the_text_the_offending_transaction_slot_carried() {
    let router = emulator_with_paired_number_keys().await;

    // Three gets, each addressing a key of its own (a transaction may not name one item twice),
    // with the malformed text put in one slot at a time.
    const PARTITIONS: [&str; 3] = ["10", "20", "30"];

    for (form, text) in UNREADABLE {
        for offending in 0..PARTITIONS.len() {
            let case = format!("{form} in slot {offending} of three gets");
            let slots: Vec<Value> = PARTITIONS
                .iter()
                .enumerate()
                .map(|(at, partition)| {
                    let sort = if at == offending { text } else { "7" };
                    json!({"Get": {"TableName": PAIRED_NUMBERS,
                                   "Key": {"pk": {"N": partition}, "sk": {"N": sort}}}})
                })
                .collect();
            let (status, answered) = call(
                &router,
                "TransactGetItems",
                json!({"TransactItems": slots}),
            )
            .await;
            assert_names_the_text(&case, status, &answered, text);
        }
    }

    // The control: the same three slots with convertible texts are served, one response per get.
    let slots: Vec<Value> = PARTITIONS
        .iter()
        .map(|partition| {
            json!({"Get": {"TableName": PAIRED_NUMBERS,
                           "Key": {"pk": {"N": partition}, "sk": {"N": "7"}}}})
        })
        .collect();
    let answered = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": slots}),
    )
    .await;
    assert_eq!(
        answered["Responses"].as_array().map(Vec::len),
        Some(PARTITIONS.len()),
        "case convertible keys in every slot: one response per get, got {answered}"
    );
}

/// The emulator both tests drive, holding [`PAIRED_NUMBERS`] ready to read.
async fn emulator_with_paired_number_keys() -> smithy_server_runtime::MultiServiceRouter {
    let router = crate::emulator::emulator();
    create_active_table(
        &router,
        PAIRED_NUMBERS,
        &[("pk", "HASH", "N"), ("sk", "RANGE", "N")],
    )
    .await;
    router
}
