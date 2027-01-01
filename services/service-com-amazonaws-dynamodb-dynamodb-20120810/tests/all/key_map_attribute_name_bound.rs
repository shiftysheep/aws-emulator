// SPDX-License-Identifier: CC0-1.0

//! What a `Key`-shaped member whose ATTRIBUTE NAME is too long is refused with, and how that
//! refusal is told apart from the one a key that does not match the table's schema earns.
//!
//! RULE: every attribute name a `Key`-shaped member carries — the names its map is keyed by and
//! the map keys their values nest alike — is held to the bound the model declares on the shape
//! that map's key targets (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#Key")`
//! gives a key of `AttributeName`, `@length` 0..65535) BEFORE the map is compared against the key
//! schema of the table it addresses. A name past that maximum earns the bound's own sentence —
//! `Attribute name is too large, must be less than 65536 bytes`, which states the first size that
//! is too large and nothing of the name — and never the sentence a map that is no key of this
//! table's schema earns (`The provided key element does not match the schema`): the two tell a
//! caller different things, one to shorten the name and the other to address the right key. The
//! refusal is `ValidationException` (HTTP 400) and nothing is written.
//!
//! Which ENVELOPE the sentence carries follows the operation, as it does for every other sentence
//! this service states about a value it was handed: the single-item WRITES state it inside the
//! counting envelope (`1 validation error detected: `) and the operations that state a clause
//! about a value they were handed bare — the keyed read and the batched calls — state the
//! sentence alone.
//!
//! The rows are a TABLE over what the rule generalises over: the OPERATION carrying the member (a
//! keyed read, a keyed delete, a keyed update, a batched read's key list, a batched write's
//! delete key), HOW the name passes the bound (one byte past it in ASCII, and one byte past it
//! spelled in two-byte characters, so the unit is pinned as BYTES rather than characters), and
//! WHERE in the member the name sits (a member name alone, a member name beside the key attribute
//! the schema declares, a map key inside the value a key attribute carries, and one nested a list
//! deeper still). The controls are the lengths and shapes the rule admits: a name AT the bound and
//! a short name that the schema declares no key for are both the schema's business, so they earn
//! the schema's own sentence, and the key the schema does declare is served.
//!
//! Every call is driven over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The longest an attribute NAME may be, in bytes (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#AttributeName")` gives `@length` 0..65535).
const MAX_ATTRIBUTE_NAME_BYTES: usize = 65535;

/// The table every row addresses.
const TABLE: &str = "KeyMapNames";

/// The counting envelope a single-item WRITE states such a sentence in.
const ENVELOPE: &str = "1 validation error detected: ";

/// AWS's sentence for a name past the bound: the first size that is too large, with no member
/// path and nothing of the name it refused.
fn too_large() -> String {
    format!(
        "Attribute name is too large, must be less than {} bytes",
        MAX_ATTRIBUTE_NAME_BYTES + 1
    )
}

/// AWS's sentence for a `Key` that is not this table's primary key, with nothing about WHICH
/// element differs.
const SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The head of a message: a refusal quoting a 64 KB name back would be no text to print whole.
fn head_of(text: &str) -> String {
    let head: String = text.chars().take(160).collect();
    if head.len() < text.len() {
        format!("{head}… [{} bytes]", text.len())
    } else {
        head
    }
}

/// The request each surface sends for the `Key` map `key`, and the envelope that surface states a
/// sentence about a value it was handed in.
fn surfaces(key: &Value) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "GetItem",
            "",
            json!({"TableName": TABLE, "Key": key.clone(), "ConsistentRead": true}),
        ),
        (
            "DeleteItem",
            ENVELOPE,
            json!({"TableName": TABLE, "Key": key.clone()}),
        ),
        (
            "UpdateItem",
            ENVELOPE,
            json!({"TableName": TABLE, "Key": key.clone(),
                   "UpdateExpression": "SET #attr = :one",
                   "ExpressionAttributeNames": {"#attr": "n"},
                   "ExpressionAttributeValues": {":one": {"N": "1"}}}),
        ),
        (
            "BatchGetItem",
            "",
            json!({"RequestItems": {TABLE: {"Keys": [key.clone()]}}}),
        ),
        (
            "BatchWriteItem",
            "",
            json!({"RequestItems": {TABLE: [{"DeleteRequest": {"Key": key.clone()}}]}}),
        ),
    ]
}

/// Call `operation`, require 400 `ValidationException`, and answer the message it stated.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
         {code:?} {head:?}",
        code = error_code(&body),
        head = head_of(&message(&body))
    );
    message(&body)
}

#[tokio::test]
async fn a_key_attribute_name_past_the_bound_names_the_bound_and_not_the_schema() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "seeded"}, "n": {"N": "0"}}}),
    )
    .await;

    // Each row: how the name passes the bound, and the whole `Key` map it sits in — alone, and
    // beside the key attribute the schema declares.
    let past_in_ascii = "m".repeat(MAX_ATTRIBUTE_NAME_BYTES + 1);
    // 'é' is two bytes in UTF-8, so half as many characters reach the same byte count.
    let past_in_two_byte_characters = "é".repeat(MAX_ATTRIBUTE_NAME_BYTES / 2 + 1);
    let rows: Vec<(String, Value)> = vec![
        (
            "one ASCII byte past the bound, alone".to_string(),
            json!({past_in_ascii.clone(): {"S": "x"}}),
        ),
        (
            "one ASCII byte past the bound, beside the declared key".to_string(),
            json!({"pk": {"S": "seeded"}, past_in_ascii.clone(): {"S": "x"}}),
        ),
        (
            "one byte past the bound in two-byte characters, alone".to_string(),
            json!({past_in_two_byte_characters.clone(): {"S": "x"}}),
        ),
        (
            "one byte past the bound in two-byte characters, beside the declared key".to_string(),
            json!({"pk": {"S": "seeded"},
                   past_in_two_byte_characters.clone(): {"S": "x"}}),
        ),
        (
            "one ASCII byte past the bound, as a map key inside the key's value".to_string(),
            json!({"pk": {"M": {past_in_ascii.clone(): {"S": "x"}}}}),
        ),
        (
            "one ASCII byte past the bound, nested in a list inside the key's value".to_string(),
            json!({"pk": {"L": [{"M": {past_in_ascii.clone(): {"S": "x"}}}]}}),
        ),
    ];

    for (case, key) in &rows {
        for (operation, envelope, request) in surfaces(key) {
            let case = format!("{case} ({operation})");
            let stated = refusal(&router, &case, operation, request).await;
            let expected = format!("{envelope}{}", too_large());
            assert_eq!(
                head_of(&stated),
                head_of(&expected),
                "case {case:?}: expected the bound's own sentence, got {got:?}",
                got = head_of(&stated)
            );
            assert!(
                !stated.contains(SCHEMA_MISMATCH),
                "case {case:?}: the bound is not the schema's business, got {got:?}",
                got = head_of(&stated)
            );
        }
    }

    // THE CONTROL on the LENGTH: a name AT the bound is one the model admits, so what answers for
    // it is the key schema it is read against — the sentence the rows above must never state.
    let at_the_bound = "m".repeat(MAX_ATTRIBUTE_NAME_BYTES);
    for (case, key) in [
        (
            "a name at the bound, alone",
            json!({at_the_bound.clone(): {"S": "x"}}),
        ),
        (
            "a short name the schema declares no key for",
            json!({"nope": {"S": "x"}}),
        ),
        (
            "a short name beside the declared key",
            json!({"pk": {"S": "seeded"}, "nope": {"S": "x"}}),
        ),
    ] {
        let stated = refusal(
            &router,
            case,
            "GetItem",
            json!({"TableName": TABLE, "Key": key.clone(), "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            head_of(&stated),
            SCHEMA_MISMATCH,
            "case {case:?}: expected the key-schema sentence, got {got:?}",
            got = head_of(&stated)
        );
    }

    // THE CONTROL on the SHAPE: the key the schema does declare is served by every surface, so
    // every refusal above is about the name and not about the request.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "seeded"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["n"],
        json!({"N": "0"}),
        "case \"the declared key\": the seeded item reads back whole, got {read}"
    );

    // And nothing any of the refused requests asked for was applied: the item the deletes
    // addressed is still there, carrying the value the update would have changed.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "seeded"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"],
        json!({"pk": {"S": "seeded"}, "n": {"N": "0"}}),
        "case \"after every refusal\": a refused request changes nothing, got {read}"
    );
}
