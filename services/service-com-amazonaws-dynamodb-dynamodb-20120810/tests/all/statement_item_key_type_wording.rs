// SPDX-License-Identifier: CC0-1.0

//! How the PartiQL statement surface words a key attribute the item an `INSERT` spells gave no
//! usable value for, driven end to end.
//!
//! RULE — a statement names a key attribute by its NAME and the TYPE the table's
//! `AttributeDefinitions` declare for it, so an `INSERT` whose item spells that attribute in
//! ANOTHER type gave no value for it at all: the statement is refused HTTP 400
//! `ValidationException` with the sentence the statement surface states for a key attribute the
//! item does not carry, "Key attribute should be present in the item: Key <name>", naming the
//! attribute the table's key schema declares. It is the same sentence an item that omits the
//! attribute outright earns (`tests/all/derived_key_schema_missing_key_wording.rs` reads that
//! half back), and it is NOT the item API's two-type mismatch, which a member carrying a typed
//! value per attribute states instead.
//!
//! The rows span what the rule generalises over: the type the schema DECLARES for the key
//! (`S`, `N`, `B`), the type the item spells it in (each of the other two), HOW the item came by
//! the value (a literal the statement's text spells and a `?` marker one `Parameters` entry
//! fills), the ROLE the attribute plays (`HASH` and `RANGE`), and the surface that runs the
//! statement (`ExecuteStatement` and one slot of `BatchExecuteStatement`). One row omits the
//! attribute instead of mistyping it, so the two defects are read back in one message.
//!
//! The CONTROL: the same insert with every key spelled in its declared type is served and reads
//! back, so the rows are about the type the item spelled and not about the insert.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The sentence the statement surface states for a key attribute its item gave no value for,
/// naming that attribute.
fn missing_the_statement_key(attribute: &str) -> String {
    format!("Key attribute should be present in the item: Key {attribute}")
}

/// The emulator holding one table per declared key type, and one with a composite key, so the
/// rule is read over every `AttributeDefinition$AttributeType` and over both key roles.
async fn tables() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, "str_keyed", &[("pk", "HASH", "S")]).await;
    create_active_table(&router, "num_keyed", &[("pk", "HASH", "N")]).await;
    create_active_table(&router, "bin_keyed", &[("pk", "HASH", "B")]).await;
    create_active_table(
        &router,
        "composite",
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;
    router
}

/// RULE: a key attribute an `INSERT`'s item spells in another type than the schema declares is
/// reported as the key attribute that item gave no value for, naming it.
#[tokio::test]
async fn a_statement_item_naming_a_key_in_another_type_names_that_key_as_absent() {
    let router = tables().await;

    // (case, the request, the key the refusal must name)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a string-keyed table whose item spells the key as a number literal",
            json!({"Statement": "INSERT INTO \"str_keyed\" VALUE {'pk': 7, 'v': 1}"}),
            "pk",
        ),
        (
            "a string-keyed table whose item binds the key from a number parameter",
            json!({"Statement": "INSERT INTO \"str_keyed\" VALUE {'pk': ?, 'v': 1}",
                   "Parameters": [{"N": "7"}]}),
            "pk",
        ),
        (
            "a string-keyed table whose item binds the key from a binary parameter",
            json!({"Statement": "INSERT INTO \"str_keyed\" VALUE {'pk': ?, 'v': 1}",
                   "Parameters": [{"B": "aGk="}]}),
            "pk",
        ),
        (
            "a number-keyed table whose item spells the key as a string literal",
            json!({"Statement": "INSERT INTO \"num_keyed\" VALUE {'pk': 'seven', 'v': 1}"}),
            "pk",
        ),
        (
            "a number-keyed table whose item binds the key from a binary parameter",
            json!({"Statement": "INSERT INTO \"num_keyed\" VALUE {'pk': ?, 'v': 1}",
                   "Parameters": [{"B": "aGk="}]}),
            "pk",
        ),
        (
            "a binary-keyed table whose item spells the key as a string literal",
            json!({"Statement": "INSERT INTO \"bin_keyed\" VALUE {'pk': 'hi', 'v': 1}"}),
            "pk",
        ),
        (
            "a binary-keyed table whose item binds the key from a number parameter",
            json!({"Statement": "INSERT INTO \"bin_keyed\" VALUE {'pk': ?, 'v': 1}",
                   "Parameters": [{"N": "7"}]}),
            "pk",
        ),
        (
            "a composite key whose SORT key is spelled in the other type",
            json!({"Statement": "INSERT INTO \"composite\" VALUE {'pk': 'k', 'sk': 'one'}"}),
            "sk",
        ),
        (
            "a composite key whose PARTITION key is spelled in the other type",
            json!({"Statement": "INSERT INTO \"composite\" VALUE {'pk': 1, 'sk': 1}"}),
            "pk",
        ),
        (
            // The same sentence for an item that leaves the attribute out altogether: a value
            // of another type is no value for that key attribute either.
            "a composite key whose SORT key is left out of the item",
            json!({"Statement": "INSERT INTO \"composite\" VALUE {'pk': 'k', 'v': 1}"}),
            "sk",
        ),
    ];

    for (case, request, named) in &rows {
        let expected = missing_the_statement_key(named);
        let (status, answered) = call(&router, "ExecuteStatement", request.clone()).await;
        assert_eq!(
            (status, error_code(&answered).as_str(), message(&answered)),
            (400, "ValidationException", expected.clone()),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {status} with \
             {answered}"
        );

        // The same statement inside ONE SLOT of a batch carries the same sentence, with the
        // call itself answering HTTP 200.
        let batched = ok(
            &router,
            "BatchExecuteStatement",
            json!({"Statements": [request]}),
        )
        .await;
        let slot = &batched["Responses"][0]["Error"];
        assert_eq!(
            (
                slot["Code"].as_str().unwrap_or("<no Code>"),
                slot["Message"].as_str().unwrap_or("<no Message>")
            ),
            ("ValidationError", expected.as_str()),
            "case {case:?} batched: expected the slot to carry {expected:?}, got {batched}"
        );
    }
}

/// The CONTROL: every table above accepts an item whose keys are spelled in the types it
/// declares, and the written item reads back — so the rows are about the type the item spelled.
#[tokio::test]
async fn an_item_spelling_each_key_in_its_declared_type_is_written_and_reads_back() {
    let router = tables().await;

    // (case, the insert, the read that must find it, the item it must find)
    let rows: Vec<(&str, Value, &str, Value)> = vec![
        (
            "a string key",
            json!({"Statement": "INSERT INTO \"str_keyed\" VALUE {'pk': 'k', 'v': 1}"}),
            "SELECT * FROM \"str_keyed\" WHERE pk = 'k'",
            json!({"pk": {"S": "k"}, "v": {"N": "1"}}),
        ),
        (
            "a number key",
            json!({"Statement": "INSERT INTO \"num_keyed\" VALUE {'pk': 7, 'v': 1}"}),
            "SELECT * FROM \"num_keyed\" WHERE pk = 7",
            json!({"pk": {"N": "7"}, "v": {"N": "1"}}),
        ),
        (
            "a composite key",
            json!({"Statement": "INSERT INTO \"composite\" VALUE {'pk': 'k', 'sk': 1}"}),
            "SELECT * FROM \"composite\" WHERE pk = 'k' AND sk = 1",
            json!({"pk": {"S": "k"}, "sk": {"N": "1"}}),
        ),
    ];

    for (case, insert, read, stored) in &rows {
        ok(&router, "ExecuteStatement", insert.clone()).await;
        let answered = ok(&router, "ExecuteStatement", json!({"Statement": read})).await;
        assert_eq!(
            answered["Items"],
            json!([stored]),
            "case {case:?}: expected the written item back, got {answered}"
        );
    }
}
