// SPDX-License-Identifier: CC0-1.0

//! The TEMPLATES this service states a refused request in, driven end to end over the wire.
//!
//! Four rules, each read over a table of requests that spans what it generalises over:
//!
//! * a table-naming member OUTSIDE the bound its shape declares (`@length` 1..1024 on the
//!   shape every such member targets, `smithy_query(query="shape",
//!   shape="com.amazonaws.dynamodb#TableArn")`) is refused by THAT bound, named as the model
//!   spells the member on the wire and echoing NOTHING — on the single members the operations
//!   that answer it carry, and on the per-table KEY of a batched call, where the clause names
//!   the entry the key held \u2014 the batched read and the batched write alike;
//! * a key element the request states as the union's NULL datatype carries no value at all, so
//!   the batched READ states that fact ahead of the key schema, while a key-shaped member of
//!   every other surface is answered by the schema;
//! * a batched read that lists NO key for one of its tables asks that table for nothing, and
//!   the clause about that list is the whole refusal — nothing of any other member the same
//!   request got wrong is counted beside it;
//! * a table declaration states its clauses in ONE order — the capacity MODE, the key schema,
//!   then the provisioned capacity, whose own two members are stated write before read — and a
//!   keyed DELETE states the returned-values member before the rest of its report members;
//! * the statement surface words each refusal of its own text in AWS's own sentence for that
//!   class, positioned at the token the refused construct opens with where the sentence carries
//!   a position.
//!
//! Every row drives the same `MultiServiceRouter` the emulator's front doors use, and the
//! controls show each refusal is about the rule and not about the request's shape.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, ok};
use crate::table_items::create_active_table;

/// The table every row addresses, keyed on a partition key alone.
const TABLE: &str = "RecordedRefusalTemplates";

/// The longest value a table-naming member may carry: the maximum the shape every such member
/// targets declares (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableArn")`
/// gives `@length` 1..1024, because the member admits a table's ARN as well as its name).
const MAX_TABLE_ARN: usize = 1024;

/// The envelope one counted clause is stated inside.
const ENVELOPE: &str = "1 validation error detected: ";

/// The emulator with [`TABLE`] holding one item, so every control has something to read.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "k1"}, "tags": {"SS": ["red"]}}}),
    )
    .await;
    router
}

/// The whole message a clause about the member at `path` outside its declared `@length` earns:
/// the no-value form of the template, which echoes nothing of the value it refused.
fn outside_the_declared_length(path: &str, requirement: &str) -> String {
    format!("{ENVELOPE}Value at '{path}' failed to satisfy constraint: Member must have length {requirement}")
}

#[tokio::test]
async fn a_table_naming_member_outside_its_declared_bound_echoes_nothing() {
    let router = seeded().await;
    let past = "q".repeat(MAX_TABLE_ARN + 1);

    // Each row: the case, the operation, the request, and the whole message. The rows span the
    // END of the bound the value leaves (the one value below the minimum is the name of no
    // characters, a value past the maximum is longer than the longest thing the member can
    // carry), the member that carries the name (the request-level selector of a single-item
    // call, and the per-table KEY of a batched read, reported at the entry it held), and the
    // operation.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a single-item write past the maximum",
            "PutItem",
            json!({"TableName": past, "Item": {"pk": {"S": "k1"}}}),
            outside_the_declared_length("TableName", &format!("less than or equal to {MAX_TABLE_ARN}")),
        ),
        (
            "a keyed read past the maximum",
            "GetItem",
            json!({"TableName": past, "Key": {"pk": {"S": "k1"}}}),
            outside_the_declared_length("TableName", &format!("less than or equal to {MAX_TABLE_ARN}")),
        ),
        (
            "a single-item write below the minimum",
            "PutItem",
            json!({"TableName": "", "Item": {"pk": {"S": "k1"}}}),
            outside_the_declared_length("TableName", "greater than or equal to 1"),
        ),
        (
            "a batched read whose per-table key is past the maximum",
            "BatchGetItem",
            json!({"RequestItems": {past.clone(): {"Keys": [{"pk": {"S": "k1"}}]}}}),
            outside_the_declared_length(
                &format!("RequestItems.{past}"),
                &format!("less than or equal to {MAX_TABLE_ARN}"),
            ),
        ),
        (
            "a batched read whose per-table key is below the minimum",
            "BatchGetItem",
            json!({"RequestItems": {"": {"Keys": [{"pk": {"S": "k1"}}]}}}),
            outside_the_declared_length("RequestItems.", "greater than or equal to 1"),
        ),
        (
            "a batched write whose per-table key is past the maximum",
            "BatchWriteItem",
            json!({"RequestItems": {past.clone(): [
                {"PutRequest": {"Item": {"pk": {"S": "k2"}}}}
            ]}}),
            outside_the_declared_length(
                &format!("RequestItems.{past}"),
                &format!("less than or equal to {MAX_TABLE_ARN}"),
            ),
        ),
        (
            "a batched write whose per-table key is below the minimum",
            "BatchWriteItem",
            json!({"RequestItems": {"": [{"PutRequest": {"Item": {"pk": {"S": "k2"}}}}]}}),
            outside_the_declared_length("RequestItems.", "greater than or equal to 1"),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let stated = crate::probe::refusal(&router, case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }

    // The CONTROL: a value the member ADMITS addresses the table and the request is served, so
    // the rows above are about the bound being left and not about the member at all.
    ok(
        &router,
        "BatchGetItem",
        json!({"RequestItems": {TABLE: {"Keys": [{"pk": {"S": "k1"}}]}}}),
    )
    .await;
}

/// AWS's fixed sentence for a position an `AttributeValue` stands in that carries no value.
const NULL_VALUE: &str = "The supplied Item contains a null AttributeValue";

/// AWS's one sentence for a key that is no key of the schema it was read against.
const SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

#[tokio::test]
async fn a_batched_reads_null_typed_key_element_states_the_null_value() {
    let router = seeded().await;
    let typed_null = json!({"NULL": true});

    // The rows span WHERE in the key list the value stands (the only key, a key beside a
    // well-formed one, the second entry of a two-table request) and the two ways a position
    // carries no value (the union's own NULL datatype, and a bare `null`) — the fact is about
    // the value and not about its position.
    let rows: Vec<(&str, Value)> = vec![
        (
            "the only key of the only table",
            json!({"RequestItems": {TABLE: {"Keys": [{"pk": typed_null.clone()}]}}}),
        ),
        (
            "a key beside a well-formed one",
            json!({"RequestItems": {TABLE: {"Keys": [{"pk": {"S": "k1"}},
                                                     {"pk": typed_null.clone()}]}}}),
        ),
        (
            "a key of a table named beside another",
            json!({"RequestItems": {
                TABLE: {"Keys": [{"pk": {"S": "k1"}}]},
                "AnotherTable": {"Keys": [{"pk": typed_null.clone()}]},
            }}),
        ),
        (
            "a position the request filled with a bare null",
            json!({"RequestItems": {TABLE: {"Keys": [{"pk": null}]}}}),
        ),
    ];

    for (case, request) in rows {
        let stated = crate::probe::refusal(&router, case, "BatchGetItem", request).await;
        assert_eq!(
            stated, NULL_VALUE,
            "case {case:?}: expected the message {NULL_VALUE:?}, got {stated:?}"
        );
    }

    // The BOUNDARY: the same datatype standing in a key-shaped member of another surface IS
    // compared against the key schema, which declares that datatype for no key element.
    for (case, operation, request) in [
        (
            "the key a read addresses",
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"NULL": true}}}),
        ),
        (
            "the key a delete addresses",
            "DeleteItem",
            json!({"TableName": TABLE, "Key": {"pk": {"NULL": true}}}),
        ),
    ] {
        let stated = crate::probe::refusal(&router, case, operation, request).await;
        assert_eq!(
            stated, SCHEMA_MISMATCH,
            "case {case:?} ({operation}): expected the message {SCHEMA_MISMATCH:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_batched_read_that_lists_no_key_is_refused_by_that_list_alone() {
    let router = seeded().await;

    // The rows span what else the same request gets wrong — nothing, a member outside its value
    // set, a per-table key that names no table — because the clause about the empty list is the
    // whole refusal whichever of them stands beside it.
    let rows: Vec<(&str, Value)> = vec![
        (
            "an empty key list alone",
            json!({"RequestItems": {TABLE: {"Keys": []}}}),
        ),
        (
            "an empty key list beside a report member outside its set",
            json!({"RequestItems": {TABLE: {"Keys": []}},
                   "ReturnConsumedCapacity": "BOGUS_RCC"}),
        ),
        (
            "an empty key list beside a table that holds keys",
            json!({"RequestItems": {
                TABLE: {"Keys": [{"pk": {"S": "k1"}}]},
                "AnotherTable": {"Keys": []},
            }}),
        ),
    ];

    for (case, request) in rows {
        let stated = crate::probe::refusal(&router, case, "BatchGetItem", request).await;
        let table = if case.contains("beside a table") {
            "AnotherTable"
        } else {
            TABLE
        };
        let expected = outside_the_declared_length(
            &format!("RequestItems.{table}.member.Keys"),
            "greater than or equal to 1",
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }
}

/// One clause of a counted refusal, over the member path the request validator reports.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The whole message a refusal of several members states, counted as it states them.
fn counted(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

#[tokio::test]
async fn a_table_declaration_states_its_members_in_one_order() {
    let router = emulator();

    let mode = clause(
        "A",
        "billingMode",
        "Member must satisfy enum value set: [PROVISIONED, PAY_PER_REQUEST]",
    );
    let schema = clause(
        "[]",
        "keySchema",
        "Member must have length greater than or equal to 1",
    );
    let write = clause(
        "-1",
        "provisionedThroughput.writeCapacityUnits",
        "Member must have value greater than or equal to 1",
    );
    let read = clause(
        "-1",
        "provisionedThroughput.readCapacityUnits",
        "Member must have value greater than or equal to 1",
    );

    // The rows span WHICH of the members the declaration breaks, because the order is a fact of
    // the input and not of one request: all four, the mode beside the schema, and the schema
    // beside the capacity pair.
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "the mode, the key schema and both capacity dimensions",
            json!({"TableName": "OrderedAll", "BillingMode": "A", "KeySchema": [],
                   "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                   "ProvisionedThroughput": {"ReadCapacityUnits": -1, "WriteCapacityUnits": -1}}),
            vec![mode.clone(), schema.clone(), write.clone(), read.clone()],
        ),
        (
            "the mode and the key schema",
            json!({"TableName": "OrderedMode", "BillingMode": "A", "KeySchema": [],
                   "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}]}),
            vec![mode.clone(), schema.clone()],
        ),
        (
            "the key schema and both capacity dimensions",
            json!({"TableName": "OrderedSchema", "KeySchema": [],
                   "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                   "ProvisionedThroughput": {"ReadCapacityUnits": -1, "WriteCapacityUnits": -1}}),
            vec![schema.clone(), write.clone(), read.clone()],
        ),
    ];

    for (case, request, clauses) in rows {
        let expected = counted(&clauses);
        let stated = crate::probe::refusal(&router, case, "CreateTable", request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_keyed_delete_states_its_capacity_member_first() {
    let router = seeded().await;

    // The returned-values member of a keyed delete is one this service checks itself, so its
    // clause carries that check's own words and its own value set rather than the validator's
    // path-and-value form; what this suite reads is WHERE the clause stands.
    let returned = "Failed to satisfy constraint: Member must satisfy enum value set: \
                   [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]"
        .to_string();
    let capacity = clause(
        "BOGUS_RCC",
        "returnConsumedCapacity",
        "Member must satisfy enum value set: [INDEXES, TOTAL, NONE]",
    );
    let metrics = clause(
        "BOGUS_RICM",
        "returnItemCollectionMetrics",
        "Member must satisfy enum value set: [SIZE, NONE]",
    );

    // The rows span WHICH report members the delete breaks, and in which order the REQUEST
    // spells them: the order the clauses are stated in is the operation's own and not the
    // request's. All three, and each pair of them.
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "all three report members",
            json!({"ReturnValues": "BOGUS_RV", "ReturnConsumedCapacity": "BOGUS_RCC",
                   "ReturnItemCollectionMetrics": "BOGUS_RICM"}),
            vec![capacity.clone(), returned.clone(), metrics.clone()],
        ),
        (
            "the returned-values and capacity members",
            json!({"ReturnConsumedCapacity": "BOGUS_RCC", "ReturnValues": "BOGUS_RV"}),
            vec![capacity.clone(), returned.clone()],
        ),
        (
            "the same two spelled the other way round",
            json!({"ReturnValues": "BOGUS_RV", "ReturnConsumedCapacity": "BOGUS_RCC"}),
            vec![capacity.clone(), returned.clone()],
        ),
        (
            "the capacity and item-collection members",
            json!({"ReturnItemCollectionMetrics": "BOGUS_RICM",
                   "ReturnConsumedCapacity": "BOGUS_RCC"}),
            vec![capacity.clone(), metrics.clone()],
        ),
    ];

    for (case, extra, clauses) in rows {
        let mut request = json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}}});
        for (member, value) in extra.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let expected = counted(&clauses);
        let stated = crate::probe::refusal(&router, case, "DeleteItem", request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );
    }
}

/// The position a refusal reports for the `token` standing after `marker` in a one-line
/// statement: the line, the column counted in characters from one, and the token's own width.
fn at_after(statement: &str, marker: &str, token: &str) -> String {
    let from = statement.find(marker).expect("the marker") + marker.len();
    let at = statement[from..].find(token).expect("the token") + from;
    format!(
        "1:{}:{}",
        statement[..at].chars().count() + 1,
        token.chars().count()
    )
}

/// The fixed sentence every parse defect of the statement surface is refused with, over the
/// parser's phrase for the position the parse stopped at.
fn parse_failure(phrase: &str) -> String {
    format!("Statement wasn't well formed, can't be processed: {phrase}")
}

#[tokio::test]
async fn the_statement_surface_words_each_refusal_class_in_its_own_sentence() {
    let router = seeded().await;

    // Each row: the case, the statement, and the whole message it earns. The rows span the
    // classes this surface words — a name position, a step into a document path, the form an
    // item is expressed in, the two arguments of a set action, a bag with no member, a call to
    // a function the dialect defines nowhere, and a literal whose magnitude it cannot state.
    let bag_insert = format!("INSERT INTO \"{TABLE}\" VALUE <<{{'pk': 'z'}}>>");
    let list_insert = format!("INSERT INTO \"{TABLE}\" VALUE [{{'pk': 'z'}}]");
    let other_attribute = format!("UPDATE \"{TABLE}\" SET tags = set_add(other, <<'x'>>) WHERE pk = 'k1'");
    let no_path = format!("UPDATE \"{TABLE}\" SET tags = set_add('tags', <<'x'>>) WHERE pk = 'k1'");
    let deleting = format!("UPDATE \"{TABLE}\" SET tags = set_delete(other, <<'x'>>) WHERE pk = 'k1'");
    let not_a_set = format!("UPDATE \"{TABLE}\" SET tags = set_add(tags, 'x') WHERE pk = 'k1'");
    let empty_bag = format!("UPDATE \"{TABLE}\" SET tags = set_add(tags, <<>>) WHERE pk = 'k1'");
    let called_elsewhere =
        format!("SELECT * FROM \"{TABLE}\" WHERE attribute_exists(set_add(tags, <<'x'>>))");
    let dotted_keyword = format!("SELECT * FROM \"{TABLE}\" WHERE m.select = 1");
    let reserved_source = "DELETE FROM select WHERE pk = 'k1'".to_string();
    let duplicate_bag = format!("UPDATE \"{TABLE}\" SET tags = set_add(tags, <<'x', 'x'>>) WHERE pk = 'k1'");
    let tiny_literal = format!("SELECT * FROM \"{TABLE}\" WHERE pk = 1e-200");

    let rows: Vec<(&str, &String, String)> = vec![
        (
            "an item expressed as a bag of tuples",
            &bag_insert,
            format!(
                "Unsupported format in item expression. Please use struct format {{...}} to \
                 express item values for insert statement. at {}",
                at_after(&bag_insert, "VALUE ", "<<")
            ),
        ),
        (
            "an item expressed as a list of tuples",
            &list_insert,
            format!(
                "Unsupported format in item expression. Please use struct format {{...}} to \
                 express item values for insert statement. at {}",
                at_after(&list_insert, "VALUE ", "[")
            ),
        ),
        (
            "a set action naming another attribute than the clause assigns",
            &other_attribute,
            format!(
                "The first argument to SET_ADD must equal the assignment value at {}",
                at_after(&other_attribute, "SET ", "set_add")
            ),
        ),
        (
            "a set action given a first argument that is no path",
            &no_path,
            format!(
                "The first argument to SET_ADD must equal the assignment value at {}",
                at_after(&no_path, "SET ", "set_add")
            ),
        ),
        (
            "the removing action naming another attribute",
            &deleting,
            format!(
                "The first argument to SET_DELETE must equal the assignment value at {}",
                at_after(&deleting, "SET ", "set_delete")
            ),
        ),
        (
            "a set action given members that are no set",
            &not_a_set,
            format!(
                "The second argument to SET_ADD must be a value with type SET at {}",
                at_after(&not_a_set, "set_add(", "tags")
            ),
        ),
        (
            "a set action given a bag with no member",
            &empty_bag,
            "Empty bags are not supported".to_string(),
        ),
        (
            "a set action called where a name belongs",
            &called_elsewhere,
            format!(
                "Unrecognized function: set_add at {}",
                at_after(&called_elsewhere, "attribute_exists(", "set_add")
            ),
        ),
        (
            "a document path stepping into a reserved word",
            &dotted_keyword,
            parse_failure("Invalid path dot component"),
        ),
        (
            "a source naming a reserved word",
            &reserved_source,
            parse_failure("Expected identifier for simple path"),
        ),
        (
            "a bag listing one member twice",
            &duplicate_bag,
            "One or more parameter values were invalid: Input collection [x, x] contains \
             duplicates."
                .to_string(),
        ),
        (
            // A magnitude outside the stored number range is refused as the VALUE rule it
            // breaks, with the document path of the literal behind it — not as a parse
            // defect: the statement reads perfectly well, it merely spells a number this
            // service cannot store.
            "a literal below the smallest magnitude the surface states",
            &tiny_literal,
            "Number underflow. Attempting to store a number with magnitude smaller than \
             supported range under root"
                .to_string(),
        ),
    ];

    for (case, statement, expected) in rows {
        let stated = crate::probe::refusal(
            &router,
            case,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({statement:?}): expected the message {expected:?}, got {stated:?}"
        );
    }

    // The CONTROLS: the same actions spelled as the dialect reads them are served, so every row
    // above is about the class it names and not about the clause carrying it.
    for (case, statement) in [
        (
            "the set action over the attribute it assigns",
            format!("UPDATE \"{TABLE}\" SET tags = set_add(tags, <<'blue'>>) WHERE pk = 'k1'"),
        ),
        (
            "the item expressed as a tuple",
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'z'}}"),
        ),
    ] {
        let (status, answered) =
            call(&router, "ExecuteStatement", json!({"Statement": &statement})).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({statement:?}): expected the statement to be served, got {status} \
             with {answered}"
        );
    }

    // And the set the served action added is readable back, so the control really ran.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["tags"],
        json!({"SS": ["red", "blue"]}),
        "case the added member: expected the set to carry it, got {read}"
    );
}
