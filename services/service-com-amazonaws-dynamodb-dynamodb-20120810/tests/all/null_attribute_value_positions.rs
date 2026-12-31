// SPDX-License-Identifier: CC0-1.0

//! What this service answers for a position an `AttributeValue` stands in that the request filled
//! with a bare JSON `null`, driven end to end over the wire.
//!
//! RULE under test: an `AttributeValue` is a union of ten datatypes exactly one of which is set
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeValue")`), so a POSITION
//! inside a container the request filled with `null` — the value of a map entry, an element of a
//! list — carries no value at all and the request is refused 400 `ValidationException` with AWS's
//! fixed sentence for that class — `The supplied Item contains a null AttributeValue` — WHEREVER
//! such a position stands: the item a write stores, the key a read
//! or a write addresses, the keys of a batched read, the values nested inside a map or a list, and
//! the elements of a batched or transactional request alike. It is a DIFFERENT fact from a value
//! that names none of the ten (`Supplied AttributeValue is empty, …`), so the two sentences are
//! read side by side here, and the member that states a defect of its value behind a sentence of
//! ([`crate::legacy_expected_shape_envelope`] owns which write counts such a clause and which
//! states it bare). A `null` standing where a STRUCTURE MEMBER
//! stands is a different fact again: a member a body carries as `null` is a member that body does
//! not state, so what the request lacks is the member, answered by the rule that member belongs
//! to. A key element of the union's own NULL DATATYPE is a third: the batched READ states the
//! null value it carries, ahead of the key schema, while every other key-bearing member is
//! answered by that schema.
//!
//! The rows span what the rule generalises over: WHICH member the position stands under, the
//! operation carrying it, the depth the `null` sits at (the position itself, inside a map, inside
//! a list), and the members that envelope the fact in a sentence of their own (a resume token, a
//! substitution table). The CONTROLS are the same requests with a well-formed value in that
//! position — served — and a value naming no datatype, which earns the other sentence; the store
//! is read afterwards, because a refused write stores nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, ok};
use crate::table_items::create_active_table;

/// The table every row addresses, keyed on a partition key alone.
const TABLE: &str = "NullValuePositions";

/// AWS's fixed sentence for a position an `AttributeValue` stands in that carries a `null`.
const NULL_VALUE: &str = "The supplied Item contains a null AttributeValue";

/// AWS's fixed sentence for a value that names NONE of the ten datatypes, which is the other
/// fact — read beside the one above so a fix that collapses them fails here.
const EMPTY_VALUE: &str =
    "Supplied AttributeValue is empty, must contain exactly one of the supported datatypes";

/// The envelope this service states a request-validation clause inside.
const ENVELOPE: &str = "1 validation error detected: ";

/// The clause every refusal of a parameter value opens with.
const INVALID: &str = "One or more parameter values were invalid";

/// The rows of [`positions`] whose position is a structure MEMBER rather than a position
/// inside a container: a `null` there is the member the request does not state, so those rows
/// are asserted by [`member_positions`] instead.
const MEMBER_POSITION_CASES: [&str; 1] = ["the value a legacy attribute update writes"];

/// AWS's one sentence for a `Key`-shaped member that is no key of the schema it was read
/// against — an element of a datatype that schema declares for no key element included.
const SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The rows of [`key_positions`] whose member is the KEY LIST of a BATCHED READ, where a key
/// element of the NULL datatype is reported as the null value it carries rather than against
/// the key schema: that datatype states no value, so the batched read has nothing to compare
/// against the schema at all.
const BATCHED_READ_KEY_CASES: [&str; 2] = [
    "one of the keys a batched read lists",
    "a key beside a well-formed one in a batched read",
];

/// The row of [`key_positions`] whose member names a key on a TRANSACTIONAL surface, where a
/// defect the table's own schema decided is reported as the element's cancellation rather than
/// as a refusal of the call.
const TRANSACTIONAL_KEY_CASE: &str = "the key a transactional get addresses";

/// The one stored item, so every row runs against a table that holds something.
fn stored_item() -> Value {
    json!({"pk": {"S": "k1"}, "note": {"S": "hello"}})
}

/// The emulator with [`TABLE`] holding that item.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": stored_item()}),
    )
    .await;
    router
}

/// Every request that stands `value` in one `AttributeValue` POSITION INSIDE A CONTAINER — the
/// value of a map entry or an element of a list — by the operation that carries it and the
/// member the position stands under.
fn positions(value: &Value) -> Vec<(String, &'static str, Value)> {
    vec![
        (
            "the item a put stores".to_string(),
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "k2"}, "attr": value}}),
        ),
        (
            "an attribute nested in a map of the item a put stores".to_string(),
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": "k2"}, "attr": {"M": {"inner": value}}}}),
        ),
        (
            "an element of a list of the item a put stores".to_string(),
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": "k2"}, "attr": {"L": [{"S": "ok"}, value]}}}),
        ),
        (
            "the key a read addresses".to_string(),
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": value}}),
        ),
        (
            "the key a delete addresses".to_string(),
            "DeleteItem",
            json!({"TableName": TABLE, "Key": {"pk": value}}),
        ),
        (
            "the key an update addresses".to_string(),
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": value},
                   "UpdateExpression": "SET note = :v",
                   "ExpressionAttributeValues": {":v": {"S": "x"}}}),
        ),
        (
            "one of the keys a batched read lists".to_string(),
            "BatchGetItem",
            json!({"RequestItems": {TABLE: {"Keys": [{"pk": value}]}}}),
        ),
        (
            "a key beside a well-formed one in a batched read".to_string(),
            "BatchGetItem",
            json!({"RequestItems": {TABLE: {"Keys": [{"pk": {"S": "k1"}}, {"pk": value}]}}}),
        ),
        (
            "the item a batched write puts".to_string(),
            "BatchWriteItem",
            json!({"RequestItems": {TABLE: [
                {"PutRequest": {"Item": {"pk": {"S": "k2"}, "attr": value}}}
            ]}}),
        ),
        (
            "the key a batched write deletes".to_string(),
            "BatchWriteItem",
            json!({"RequestItems": {TABLE: [{"DeleteRequest": {"Key": {"pk": value}}}]}}),
        ),
        (
            "the key a transactional get addresses".to_string(),
            "TransactGetItems",
            json!({"TransactItems": [{"Get": {"TableName": TABLE, "Key": {"pk": value}}}]}),
        ),
        (
            "the item a transactional put stores".to_string(),
            "TransactWriteItems",
            json!({"TransactItems": [{"Put": {"TableName": TABLE,
                                              "Item": {"pk": {"S": "k2"}, "attr": value}}}]}),
        ),
        (
            "the value a legacy attribute update writes".to_string(),
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
                   "AttributeUpdates": {"note": {"Action": "PUT", "Value": value}}}),
        ),
        (
            "the operand of a legacy filter".to_string(),
            "Scan",
            json!({"TableName": TABLE,
                   "ScanFilter": {"note": {"ComparisonOperator": "EQ",
                                           "AttributeValueList": [value]}}}),
        ),
    ]
}

/// Every request that stands `value` at a structure MEMBER whose target is an
/// `AttributeValue`, with the whole message the request earns when that member is the one
/// the request does not state.
///
/// Those members are the two legacy structures that carry one
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeValueUpdate,\
/// com.amazonaws.dynamodb#ExpectedAttributeValue")` declare `Value`, neither of them
/// required), so what each request lacks is answered by the rule that member belongs to.
fn member_positions(value: &Value) -> Vec<(String, &'static str, Value, String)> {
    vec![
        (
            "the value a legacy attribute update writes".to_string(),
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
                   "AttributeUpdates": {"note": {"Action": "PUT", "Value": value}}}),
            format!(
                "{ENVELOPE}{INVALID}: Only DELETE action is allowed when no attribute value is \
                 specified"
            ),
        ),
        (
            "the value a legacy attribute update adds".to_string(),
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
                   "AttributeUpdates": {"note": {"Action": "ADD", "Value": value}}}),
            format!(
                "{ENVELOPE}{INVALID}: Only DELETE action is allowed when no attribute value is \
                 specified"
            ),
        ),
        (
            "the value a legacy expectation states nothing beside".to_string(),
            "DeleteItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
                   "Expected": {"guard": {"Value": value}}}),
            // An entry that states NO expectation at all \u2014 a `Value` whose datatype carries no
            // value is no value stated \u2014 is COUNTED in that write's validation envelope
            // ([`crate::legacy_expected_shape_envelope`] owns that rule).
            format!(
                "{ENVELOPE}{INVALID}: Value must be provided when Exists is null for Attribute: \
                 guard"
            ),
        ),
        (
            "the value a legacy expectation of existence needs".to_string(),
            "PutItem",
            json!({"TableName": TABLE, "Item": stored_item(),
                   "Expected": {"guard": {"Exists": true, "Value": value}}}),
            format!(
                "{ENVELOPE}{INVALID}: Value must be provided when Exists is true for Attribute: \
                 guard"
            ),
        ),
    ]
}

/// The rows of [`positions`] whose position is a KEY ELEMENT — a member that addresses an item —
/// rather than an attribute of an item or an operand of a condition.
///
/// A key element is held to one rule more than an attribute is: nothing can be addressed by a
/// value that is not one, so the NULL datatype is held to the key schema there and admitted
/// everywhere else.
fn key_positions(value: &Value) -> Vec<(String, &'static str, Value)> {
    let rows: Vec<(String, &'static str, Value)> = positions(value)
        .into_iter()
        .filter(|(case, _, _)| case.contains("key"))
        .collect();
    let named: Vec<&String> = rows.iter().map(|(case, _, _)| case).collect();
    assert_eq!(
        rows.len(),
        7,
        "case the key-bearing rows: every member that addresses an item must be among them, got \
         {named:?}"
    );
    rows
}

/// One row of [`enveloping_positions`]: the case, the operation, the request, and the whole
/// message the member states a defect of its value behind.
type Enveloped = (String, &'static str, Value, fn(&str) -> String);

/// The members that state a defect of a value they carry BEHIND a sentence of their own, each with
/// the whole message `defect` earns there.
fn enveloping_positions(value: &Value) -> Vec<Enveloped> {
    vec![
        (
            "a resume token, on a scan".to_string(),
            "Scan",
            json!({"TableName": TABLE, "ExclusiveStartKey": {"pk": value}}),
            (|defect| format!("The provided starting key is invalid: {defect}"))
                as fn(&str) -> String,
        ),
        (
            "a resume token, on a query".to_string(),
            "Query",
            json!({"TableName": TABLE, "ExclusiveStartKey": {"pk": value},
                   "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": value}}),
            |defect| format!("The provided starting key is invalid: {defect}"),
        ),
        (
            "a substitution table, on a scan".to_string(),
            "Scan",
            json!({"TableName": TABLE, "FilterExpression": "note = :v",
                   "ExpressionAttributeValues": {":v": value}}),
            |defect| format!("ExpressionAttributeValues contains invalid value: {defect} for key :v"),
        ),
    ]
}

#[tokio::test]
async fn a_null_standing_where_a_value_stands_is_refused_wherever_it_stands() {
    let router = seeded().await;

    for (case, operation, request) in positions(&Value::Null) {
        if MEMBER_POSITION_CASES.contains(&case.as_str()) {
            continue;
        }
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated, NULL_VALUE,
            "case {case:?} ({operation}): expected the message {NULL_VALUE:?}, got {stated:?}"
        );
    }

    // The refused writes stored nothing, and the refused reads minted nothing: the one seeded
    // item stands as it was and the key the rows wrote to holds no item.
    let seeded_item = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        seeded_item["Item"],
        stored_item(),
        "case the seeded item: a refused request must change nothing, got {seeded_item}"
    );
    let written = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k2"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        written.get("Item"),
        None,
        "case the refused writes: none of them may store an item, got {written}"
    );
}

#[tokio::test]
async fn a_member_that_envelopes_a_value_defect_envelopes_the_null_too() {
    let router = seeded().await;

    for (case, operation, request, envelope) in enveloping_positions(&Value::Null) {
        let expected = envelope(NULL_VALUE);
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_null_at_a_structure_member_is_the_member_the_request_does_not_state() {
    let router = seeded().await;

    // The BOUNDARY of the rule above: a `null` is the whole value only where a POSITION of a
    // container stands. A `null` standing at a structure MEMBER is a member the body does not
    // state, so the request is answered by that member's own rule — which names the member and
    // the attribute the entry was keyed by, not the null the caller wrote.
    for (case, operation, request, expected) in member_positions(&Value::Null) {
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }

    // And a request that states the member as `null` is answered exactly as one that leaves it
    // out: the two bodies are the same request.
    for ((case, operation, request, expected), (_, _, left_out, _)) in
        member_positions(&Value::Null)
            .into_iter()
            .zip(member_positions_without_the_member())
    {
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        let omitted = crate::probe::refusal(&router, &case, operation, left_out).await;
        assert_eq!(
            (stated.as_str(), omitted.as_str()),
            (expected.as_str(), expected.as_str()),
            "case {case:?} ({operation}): a member stated null must answer as one left out, got \
             {stated:?} and {omitted:?}"
        );
    }

    // Nothing was written: the seeded item stands as it was.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"],
        stored_item(),
        "case the seeded item: a refused request must change nothing, got {read}"
    );
}

/// The same requests as [`member_positions`] with the `Value` member left out of the body
/// altogether, so a row can show that stating it as `null` is the same request.
fn member_positions_without_the_member() -> Vec<(String, &'static str, Value, String)> {
    member_positions(&Value::Null)
        .into_iter()
        .map(|(case, operation, mut request, expected)| {
            strip_value_members(&mut request);
            (case, operation, request, expected)
        })
        .collect()
}

/// Remove every `Value` member a body states, wherever it nests.
fn strip_value_members(node: &mut Value) {
    match node {
        Value::Object(members) => {
            members.remove("Value");
            for held in members.values_mut() {
                strip_value_members(held);
            }
        }
        Value::Array(elements) => elements.iter_mut().for_each(strip_value_members),
        _ => {}
    }
}

#[tokio::test]
async fn a_value_naming_no_datatype_keeps_its_own_sentence() {
    let router = seeded().await;

    // The OTHER fact about the same position: a value that is an object naming none of the ten
    // datatypes is empty rather than absent, and AWS words the two differently.
    let empty = json!({});
    for (case, operation, request) in positions(&empty) {
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated, EMPTY_VALUE,
            "case {case:?} ({operation}): expected the message {EMPTY_VALUE:?}, got {stated:?}"
        );
    }
    for (case, operation, request, envelope) in enveloping_positions(&empty) {
        let expected = envelope(EMPTY_VALUE);
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_datatype_stated_null_is_a_datatype_the_value_does_not_state() {
    let router = seeded().await;

    // The BOUNDARY of the rule: a `null` standing for one of the union's own DATATYPE members is
    // that member's absence, not a null value — so a value whose only datatype is stated `null`
    // states none at all and earns the empty sentence, and one that states a datatype beside a
    // `null` one states exactly one, which is served.
    let only_datatype_null = json!({"S": null});
    for (case, operation, request) in positions(&only_datatype_null) {
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated, EMPTY_VALUE,
            "case {case:?} ({operation}): expected the message {EMPTY_VALUE:?}, got {stated:?}"
        );
    }

    let beside_a_stated_one = json!({"S": "other", "N": null});
    for (case, operation, request) in positions(&beside_a_stated_one) {
        let (status, answered) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({operation}): expected the request to be served, got {status} with \
             {answered}"
        );
    }
}

#[tokio::test]
async fn a_key_element_of_the_null_datatype_is_held_to_the_key_schema() {
    let router = seeded().await;

    // The OTHER way a position that must address an item carries no value: the union's own NULL
    // datatype ("An attribute of type Null", `AttributeValue$NULL`) standing as a KEY element.
    // It IS one of the ten datatypes, so the value is read and then held to the datatype the
    // key schema declares for that element — which declares NULL for none — exactly as a key
    // element of any other wrong type is, and the SCHEMA is what turns it down.
    let typed_null = json!({"NULL": true});
    for (case, operation, request) in key_positions(&typed_null) {
        if BATCHED_READ_KEY_CASES.contains(&case.as_str()) {
            // The batched READ answers the null value the datatype states, ahead of the key
            // schema: a value that carries none cannot be compared against it.
            let stated = crate::probe::refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, NULL_VALUE,
                "case {case:?} ({operation}): expected the message {NULL_VALUE:?}, got {stated:?}"
            );
            continue;
        }
        if case == TRANSACTIONAL_KEY_CASE {
            // A defect the TABLE's schema decided cancels the element that carried it on a
            // transactional surface, which is where that surface reports the sentence.
            let (status, answered) = call(&router, operation, request).await;
            let reported = answered["CancellationReasons"][0]["Message"].as_str();
            assert_eq!(
                (status, reported),
                (400, Some(SCHEMA_MISMATCH)),
                "case {case:?} ({operation}): expected the element cancelled with \
                 {SCHEMA_MISMATCH:?}, got {status} with {answered}"
            );
            continue;
        }
        let stated = crate::probe::refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated, SCHEMA_MISMATCH,
            "case {case:?} ({operation}): expected the message {SCHEMA_MISMATCH:?}, got \
             {stated:?}"
        );
    }

    // And where the same NULL datatype is NOT a key element it is an attribute value like any
    // other: an item may hold one, so the write is served and the value reads back.
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "k3"}, "attr": typed_null}}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k3"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["attr"], typed_null,
        "case a NULL-typed attribute of an item: expected it stored, got {read}"
    );
}

#[tokio::test]
async fn the_same_positions_are_served_with_a_value_that_names_one_datatype() {
    let router = seeded().await;

    // The CONTROL: every row above is a request this service otherwise serves, so what the rows
    // assert is the refusal of the `null` and not of the shape they stand it in. The value is one
    // the key schema admits, so the rows that stand it in a KEY address a key of this table.
    let well_formed = json!({"S": "other"});
    for (case, operation, request) in positions(&well_formed) {
        let (status, answered) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({operation}): expected the request to be served, got {status} with \
             {answered}"
        );
    }
    for (case, operation, request, _) in enveloping_positions(&well_formed) {
        let (status, answered) = call(&router, operation, request).await;
        // One row is not a request this service serves whatever value it carries, and the
        // reason is the key schema rather than the value: this table is keyed on its
        // PARTITION KEY ALONE, so a `Query` stating the equality on it pins the table's
        // whole primary key and can return at most one row — there is no page for a token
        // to resume, however well formed that token is (`src/ops/query.rs`'s one-row
        // refusal). The row's own rule is asserted above, where the `null` in that same
        // position earns the member's sentence; what is read here is that the refusal below
        // is the SCHEMA's and names nothing of the value.
        if case == "a resume token, on a query" {
            assert_eq!(
                (status, crate::emulator::message(&answered).as_str()),
                (
                    400,
                    "The query can return at most one row and cannot be restarted"
                ),
                "case {case:?} ({operation}): expected the one-row refusal, got {status} with \
                 {answered}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?} ({operation}): expected the request to be served, got {status} with \
             {answered}"
        );
    }
}
