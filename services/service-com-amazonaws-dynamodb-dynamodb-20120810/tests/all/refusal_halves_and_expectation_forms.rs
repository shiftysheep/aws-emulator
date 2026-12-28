// SPDX-License-Identifier: CC0-1.0

//! The two halves of a refusal this service words itself, over the surfaces that word them:
//! the SEPARATOR that introduces the text a number could not be read from, and the FORM a
//! keyed write states a clause about one `Expected` entry's expectation in.
//!
//! THE RULES:
//!
//! 1. the sentence a text that denotes no number earns ("The parameter cannot be converted to
//!    a numeric value") carries its `: ` separator whatever text follows it, the text of NO
//!    characters included — the sentence and the separator are the fixed half of the template
//!    and the text the request carried is the variable one, so a request that carried nothing
//!    is named behind the separator as the nothing it is;
//! 2. a clause about the EXPECTATION one `Expected` entry states (`Value` beside `Exists`) is
//!    COUNTED in the `<N> validation error(s) detected: ` envelope — `Expected` is a member of
//!    the request the write validates, so a clause about one of its entries is one of that
//!    request's counted validation errors — by every write that states its condition through
//!    that map, the keyed DELETE included.
//!
//! The rows span what each rule generalises over: for rule 1, the FORM the unreadable text
//! takes (no characters, whitespace, a word, a sign, a hexadecimal spelling) and the POSITION
//! it arrives in (a read's key, a write's item, a write's key), each stating its clause in that
//! position's own form; for rule 2, every clause of the expectation family and all three writes
//! that carry the legacy map.
//!
//! Both rules carry a CONTROL that is served rather than refused, so neither passes by refusing
//! everything.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, ok, validation_envelope};
use crate::probe::refusal;
use crate::table_items::create_active_table;

/// The table every row addresses: `pk` (S) HASH, `sk` (N) RANGE, so an `N` arrives as a key
/// as well as as an attribute.
const TABLE: &str = "RefusalHalvesAndForms";

/// The fixed text of the numeric-conversion class, which the text the request carried follows
/// behind the `: ` separator belonging to it.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

/// The clause every refusal of a parameter value opens with.
const INVALID: &str = "One or more parameter values were invalid";

/// The count preamble a write's refusal of its own `Expected` map opens with.
const ENVELOPE: &str = "1 validation error detected: ";

/// An emulator holding [`TABLE`], ready to serve.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;
    router
}

/// RULE 1: the separator belongs to the sentence, so the text the request carried follows it
/// wherever the value arrives — a text of no characters included.
#[tokio::test]
async fn the_numeric_sentence_carries_its_separator_whatever_text_follows_it() {
    let router = seeded().await;

    // The forms a text that denotes no number takes, the text of NO characters among them.
    for text in ["", " ", "abc", "-", "0x10"] {
        let clause = format!("{NOT_NUMERIC}: {text}");
        // (position, operation, request, the whole message that position states)
        let positions: Vec<(&str, &str, Value, String)> = vec![
            (
                "a key of a keyed read",
                "GetItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": text}}}),
                clause.clone(),
            ),
            (
                "a key of a keyed write",
                "DeleteItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": text}}}),
                validation_envelope(std::slice::from_ref(&clause)),
            ),
            (
                "an attribute of an item a write stores",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "v": {"N": text}}}),
                validation_envelope(std::slice::from_ref(&clause)),
            ),
        ];
        for (position, operation, request, expected) in positions {
            let case = format!("the text {text:?} as {position}");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The control: a text that IS a number is served, so the rows above are about the text.
    let (status, answered) = call(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a number as an item's key: it is served, got {status} with {answered}"
    );
}

/// RULE 2: every clause of the expectation family is the same sentence on all three writes, and
/// each is COUNTED in that write's `<N> validation error(s) detected: ` envelope — an entry whose
/// `Value`/`Exists` pair cannot be read as an expectation is one violated parameter of the member
/// the write states its condition through.
#[tokio::test]
async fn an_expectations_clause_is_stated_in_the_form_the_write_words_it_in() {
    let router = seeded().await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "a"}, "sk": {"N": "1"},
                                            "s": {"S": "beta"}}}),
    )
    .await;

    // (case, the entry, the clause it earns)
    let entries: Vec<(&str, Value, String)> = vec![
        (
            "an expectation of existence with no value",
            json!({"Exists": true}),
            format!(
                "{ENVELOPE}{INVALID}: Value must be provided when Exists is true for Attribute: \
                 guard"
            ),
        ),
        (
            "a value beside an expectation of absence",
            json!({"Exists": false, "Value": {"S": "beta"}}),
            format!(
                "{ENVELOPE}{INVALID}: Value cannot be used when Exists is false for Attribute: \
                 guard"
            ),
        ),
        (
            "an entry stating neither member",
            json!({}),
            format!(
                "{ENVELOPE}{INVALID}: Value must be provided when Exists is null for Attribute: \
                 guard"
            ),
        ),
    ];

    for (case, entry, clause) in entries {
        // (the write, its request beside the condition, the form it states the clause in)
        let writes: Vec<(&str, Value, String)> = vec![
            (
                "DeleteItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "Expected": {"guard": entry.clone()}}),
                clause.clone(),
            ),
            (
                "PutItem",
                json!({"TableName": TABLE, "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "Expected": {"guard": entry.clone()}}),
                clause.clone(),
            ),
            (
                "UpdateItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "AttributeUpdates": {"s": {"Action": "PUT", "Value": {"S": "g"}}},
                       "Expected": {"guard": entry.clone()}}),
                clause.clone(),
            ),
        ];
        for (operation, request, expected) in writes {
            let case = format!("{case} on {operation}");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The control: an entry this service CAN read states a condition that is evaluated, so the
    // rows above are about the entry's shape and not about carrying the legacy map at all.
    let (status, answered) = call(
        &router,
        "DeleteItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
               "Expected": {"s": {"Value": {"S": "beta"}}}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a readable entry the item satisfies: the delete is served, got {status} with \
         {answered}"
    );
}
