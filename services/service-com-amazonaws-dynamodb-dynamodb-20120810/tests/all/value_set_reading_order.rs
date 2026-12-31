// SPDX-License-Identifier: CC0-1.0

//! WHICH violated member a refusal names when one request carries values outside SEVERAL of its
//! members' sets, driven end to end.
//!
//! RULE under test: a request can fall outside the set of more than one of its members, and the
//! refusal states the findings about the EARLIEST-read of them alone — the order being the one
//! the served operation reads its members in, which is a fact of the operation and of the member
//! and not of the model. Three readings are driven here, each over a table of rows rather than
//! over one recorded request:
//!
//! * the table CREATE reads its table-CLASS parameter ahead of its own members, so a request
//!   whose class is outside the set is answered that parameter's own sentence and nothing of the
//!   other sets the same request fell outside — while a member whose DECLARED bound the request
//!   broke, and a table NAME outside the form a name takes, are findings of another class
//!   entirely and are stated with no clause about the class at all, the check that reads it
//!   never being reached;
//! * the paged READS read the legacy COMBINING member ahead of their own input, so a request
//!   whose value for it is outside its set is answered that member and nothing of the capacity
//!   report it also got wrong;
//! * the single-item WRITES read the same member BEHIND their own report members and AHEAD of
//!   the entries of the map it combines, so a request whose report member is also outside its
//!   set is answered that member, and one whose entry's comparator is also outside its own is
//!   answered the combining member.
//!
//! The rows differ along what the rule generalises over: the OPERATION (the table create, both
//! paged reads and all three single-item writes), WHICH second member the same request got wrong
//! (a capacity mode, a capacity report, a returned-values option, one condition entry's
//! comparator, a declared bound and a table name), the FORM of the rejected value, and — the
//! control for all of it — the same requests with every value inside its set, which are served.
//!
//! Everything is driven over the wire, so nothing is asserted that a client could not observe.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok, validation_envelope};
use crate::probe::{enum_value_set_clause, refusal};
use crate::table_items::create_active_table;

/// The table the item rows address: one `S` partition key, plus the non-key attributes the
/// legacy condition maps name.
const TABLE: &str = "ValueSetReadingOrder";

/// The classes the table-class parameter accepts, in the order its own sentence lists them
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableClass")` gives
/// `STANDARD STANDARD_INFREQUENT_ACCESS`).
const TABLE_CLASSES: [&str; 2] = ["STANDARD", "STANDARD_INFREQUENT_ACCESS"];

/// The values the legacy combining member's enum declares
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConditionalOperator")` gives
/// `AND OR`), which is the set the clause naming the member path and the rejected value states.
const COMBINING_VALUES: [&str; 2] = ["AND", "OR"];

/// The values the capacity-report member's enum declares
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ReturnConsumedCapacity")` gives
/// `INDEXES TOTAL NONE`).
const CAPACITY_VALUES: [&str; 3] = ["INDEXES", "TOTAL", "NONE"];

/// The sentence the table-class parameter's own check states, naming the classes it accepts and
/// nothing of the value it refused.
fn invalid_table_class() -> String {
    format!(
        "Invalid table-class parameter provided. Please try again with a valid table-class \
         value: [{}].",
        TABLE_CLASSES.join(", ")
    )
}

/// A `CreateTable` body naming `name`, with `extra` merged over it.
fn create_body(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        "BillingMode": "PAY_PER_REQUEST",
    });
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        body[member] = value.clone();
    }
    body
}

/// The clause the table-NAME form states for a name shorter than its minimum, over the name the
/// request sent. The form is 3..255 characters of `[a-zA-Z0-9_.-]` (the `CreateTable$TableName`
/// doc's own length and pattern; the model declares neither on the member, which admits a
/// table's ARN).
fn too_short_name_clause(name: &str) -> String {
    format!(
        "Value '{name}' at 'tableName' failed to satisfy constraint: Member must have length \
         greater than or equal to 3"
    )
}

/// The clause that form states for a name carrying a character outside its set.
fn outside_the_pattern_clause(name: &str) -> String {
    format!(
        "Value '{name}' at 'tableName' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: [a-zA-Z0-9_.-]+"
    )
}

#[tokio::test]
async fn the_table_class_parameter_is_read_ahead_of_the_declarations_own_value_sets() {
    let router = emulator();

    // Each row: the case, the body, and the WHOLE message it earns. Every row carries a class
    // outside the set beside a second defect, and what the refusal states is decided by WHICH
    // class of finding that second defect is.
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a capacity mode outside its set",
            create_body("ClassBesideMode", json!({"TableClass": "FREQUENT_ACCESS",
                                                  "BillingMode": "BAD"})),
            invalid_table_class(),
        ),
        (
            "a capacity mode spelled in the wrong case",
            create_body("ClassBesideCase", json!({"TableClass": "STANDARD_IA",
                                                  "BillingMode": "provisioned"})),
            invalid_table_class(),
        ),
        (
            "the class alone",
            create_body("ClassAlone", json!({"TableClass": "STANDARD_IA"})),
            invalid_table_class(),
        ),
        (
            "a table name shorter than the form's minimum",
            create_body("ab", json!({"TableClass": "FREQUENT_ACCESS"})),
            validation_envelope(&[too_short_name_clause("ab")]),
        ),
        (
            "a table name carrying a character the form's set does not hold",
            create_body("bad name!", json!({"TableClass": "standard"})),
            validation_envelope(&[outside_the_pattern_clause("bad name!")]),
        ),
    ];

    for (case, request, expected) in rows {
        let stated = refusal(&router, case, "CreateTable", request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // A member whose DECLARED bound the request broke is the validating walk's own finding, and
    // the class check is never reached: the refusal names that member and says nothing of the
    // class. The index name is 2 characters, below the 3 the member declares
    // (`smithy_query(query="operation", operation="CreateTable")` gives
    // `GlobalSecondaryIndex$IndexName` `@length` 3..255).
    let stated = refusal(
        &router,
        "an index name below its declared minimum",
        "CreateTable",
        create_body(
            "ClassBesideIndexName",
            json!({"TableClass": "FREQUENT_ACCESS",
                   "GlobalSecondaryIndexes": [{
                       "IndexName": "ab",
                       "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                       "Projection": {"ProjectionType": "ALL"},
                   }]}),
        ),
    )
    .await;
    assert!(
        stated.contains("at 'globalSecondaryIndexes")
            && stated.contains("indexName")
            && !stated.contains("table-class"),
        "case \"an index name below its declared minimum\": expected the index name's own clause \
         and nothing of the class, got {stated:?}"
    );

    // THE CONTROL: the same declaration with a class the set holds is served, so every row above
    // is a value being refused and not a request this surface never accepts.
    for class in TABLE_CLASSES {
        let name = format!("Served{class}");
        let created = ok(
            &router,
            "CreateTable",
            create_body(&name, json!({"TableClass": class})),
        )
        .await;
        assert_eq!(
            created["TableDescription"]["TableClassSummary"]["TableClass"],
            json!(class),
            "case {class:?}: a declared class is accepted and reported, got {created}"
        );
    }
}

/// The two-entry `Expected` map a single-item write states its intent through, with `comparator`
/// naming the comparison each entry states where a row sends one — two entries, so the combining
/// member has something to combine and the clause under test is the one about its value.
fn expected_entries(comparator: Option<&str>) -> Value {
    let entry = match comparator {
        Some(comparator) => json!({"ComparisonOperator": comparator}),
        None => json!({"Exists": false}),
    };
    json!({"a": entry.clone(), "b": entry})
}

/// The same for the filter map a paged read narrows its result with, whose entries state a
/// comparison rather than an expectation.
fn filter_entries() -> Value {
    json!({
        "a": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "x"}]},
        "b": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "y"}]},
    })
}

/// An emulator holding [`TABLE`] with one item, so a request every value of which is inside its
/// set is served on its condition rather than refused for the table.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "k1"}, "a": {"S": "x"}, "b": {"S": "y"}}}),
    )
    .await;
    router
}

#[tokio::test]
async fn the_combining_member_is_read_behind_the_report_members_and_ahead_of_the_map() {
    let router = seeded().await;

    // The clause each member earns, over the value the rows below send for it.
    let combining = |value: &str| {
        enum_value_set_clause(value, "conditionalOperator", &COMBINING_VALUES)
    };
    let capacity = |value: &str| {
        enum_value_set_clause(value, "returnConsumedCapacity", &CAPACITY_VALUES)
    };
    // The table WALK and the single-item PUT state the clause about the combining member as the
    // REQUIREMENT
    // ALONE, over the set that form publishes — the same member read in the same place, worded
    // the way those surfaces word it
    // (`tests/all/legacy_conditional_operator_refusals.rs` reads the forms back side by side).
    let requirement_alone =
        "Failed to satisfy constraint: Member must satisfy enum value set: [ALL, OR]";

    // Each row: the case, the operation, the request, and the WHOLE message it earns. Every row
    // carries a combining member outside its set beside a second member outside its own, and
    // which of the two the refusal names is what the reading order decides.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a single-item put beside one entry's comparator",
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "k2"}},
                   "ConditionalOperator": "Q",
                   "Expected": expected_entries(Some("LIKE"))}),
            validation_envelope(&[requirement_alone.to_string()]),
        ),
        (
            "a single-item put with the combining member alone",
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "k2"}},
                   "ConditionalOperator": "and",
                   "Expected": expected_entries(None)}),
            validation_envelope(&[requirement_alone.to_string()]),
        ),
        (
            "a single-item put beside its capacity report",
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "k2"}},
                   "ConditionalOperator": "Q",
                   "ReturnConsumedCapacity": "Y",
                   "Expected": expected_entries(None)}),
            validation_envelope(&[capacity("Y")]),
        ),
        (
            "a single-item delete beside its capacity report",
            "DeleteItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
                   "ConditionalOperator": "Q",
                   "ReturnConsumedCapacity": "Y",
                   "Expected": expected_entries(None)}),
            validation_envelope(&[capacity("Y")]),
        ),
        (
            "a single-item delete beside one entry's comparator",
            "DeleteItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
                   "ConditionalOperator": "Q",
                   "Expected": expected_entries(Some("LIKE"))}),
            validation_envelope(&[combining("Q")]),
        ),
        (
            "a single-item update beside its capacity report",
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
                   "AttributeUpdates": {"c": {"Action": "PUT", "Value": {"S": "z"}}},
                   "ConditionalOperator": "Q",
                   "ReturnConsumedCapacity": "Y",
                   "Expected": expected_entries(None)}),
            // The single-item update is the one write that states a clause about the capacity
            // member BARE, which is a fact of that member on that operation and not of the order.
            capacity("Y"),
        ),
        (
            "a keyed read beside its capacity report",
            "Query",
            json!({"TableName": TABLE,
                   "KeyConditions": {"pk": {"ComparisonOperator": "EQ",
                                            "AttributeValueList": [{"S": "k1"}]}},
                   "ConditionalOperator": "Q",
                   "ReturnConsumedCapacity": "Y",
                   "QueryFilter": filter_entries()}),
            // The keyed read states a clause about this member BARE, outside the counting
            // envelope, which is the other half of how that operation words it.
            combining("Q"),
        ),
        (
            "a table walk beside its capacity report",
            "Scan",
            json!({"TableName": TABLE,
                   "ConditionalOperator": "Q",
                   "ReturnConsumedCapacity": "Y",
                   "ScanFilter": filter_entries()}),
            // The table walk states the REQUIREMENT ALONE for this member, over the set that
            // form publishes — the same member read first, worded the way that surface words it,
            // and bare, because a read narrows a result rather than stating an intent.
            requirement_alone.to_string(),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let stated = refusal(&router, case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }

    // The members an operation reads TOGETHER are reported together: the two report members of a
    // single-item delete are counted in one envelope, each in the words its own check states, so
    // the rows above are an ORDER and not one clause surviving every refusal.
    let stated = refusal(
        &router,
        "a single-item delete whose two report members are both outside their sets",
        "DeleteItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k1"}},
               "ReturnConsumedCapacity": "Y", "ReturnValues": "X"}),
    )
    .await;
    let both = validation_envelope(&[
        capacity("Y"),
        "Failed to satisfy constraint: Member must satisfy enum value set: [ALL_OLD, \
         UPDATED_OLD, ALL_NEW, UPDATED_NEW, NONE]"
            .to_string(),
    ]);
    assert_eq!(
        stated, both,
        "case \"a single-item delete whose two report members are both outside their sets\": \
         expected {both:?}, got {stated:?}"
    );

    // THE CONTROL: the same requests with every value inside its set reach the store — the put is
    // applied and the keyed read answers — so every row above is a value being refused and not a
    // request shape this service never serves.
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "k2"}},
               "ConditionalOperator": "AND",
               "ReturnConsumedCapacity": "TOTAL",
               "Expected": expected_entries(None)}),
    )
    .await;
    let read = ok(
        &router,
        "Query",
        json!({"TableName": TABLE,
               "KeyConditions": {"pk": {"ComparisonOperator": "EQ",
                                        "AttributeValueList": [{"S": "k1"}]}},
               "ConditionalOperator": "AND",
               "ReturnConsumedCapacity": "TOTAL",
               "QueryFilter": filter_entries()}),
    )
    .await;
    assert_eq!(
        read["Count"], json!(1),
        "case \"the keyed read with every value inside its set\": expected the seeded item, got \
         {read}"
    );

    // And the refused writes stored nothing: the key they addressed holds no item.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "k3"}}, "ConsistentRead": true}),
    )
    .await;
    assert!(
        read.get("Item").is_none(),
        "case \"the key no row wrote\": a refused write must store nothing, got {read}"
    );
}
