// SPDX-License-Identifier: CC0-1.0

//! WHICH violation a refusal of this service names, and which error CLASS it takes — the six
//! rules this suite drives, each over a table of requests rather than one:
//!
//! 1. a paged read refuses an `ExclusiveStartKey` that STATES a key element the schema being
//!    paged does not match — one naming an attribute that schema declares no key for, one SHORT
//!    of an element it declares, one stating a declared element in another type — with the key
//!    schema's own mismatch clause BEHIND the invalid-token sentence on the read that details a
//!    mismatch (`Scan`), while a token that states no element at all keeps that sentence alone;
//! 2. a `BatchWriteItem` whose per-table write-request list runs past the 25 its shape declares
//!    is refused by naming the MAP that list is a value of — the lowerCamel member path the
//!    request validator builds, the map quoted, and the value shape's whole declared set;
//! 3. an `UpdateItem` that breaks several of its input's constraints at once states the
//!    returned-values member's clause before the legacy update map's, and an absent member's
//!    last;
//! 4. an `ExportTableToPointInTime` naming a table that does not exist is refused with the
//!    `TableNotFoundException` that operation models, before any rule about its
//!    `FilterSpecification` is applied;
//! 5. the legacy COMBINING member is held to its value set only where the request sent a map
//!    for it to combine: with none, the refusal states the other members' violations alone;
//! 6. the sentence an `UpdateTable` asking for nothing states names the alternatives the
//!    request did NOT state.
//!
//! The rows of each rule span what that rule generalises over — the shape of the token and the
//! schema it is read against, the size and spelling of a batch, which members a request breaks
//! at once, which language a filter is stated in, the value a combining member carried, and the
//! member a no-op update sent — and each rule carries a control that is SERVED rather than
//! refused, so none of them passes by refusing everything.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`, and every table is waited for by POLLING the reader for
//! the status the clock owes it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::coral_value_rendering::attribute_value;
use crate::emulator::{
    call, describe_when_active, emulator, error_code, error_type, message, ok, ACCOUNT, REGION,
};

/// The invalid-token sentence every refusal of an unusable resume token opens with.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// Those two halves, joined — the whole message such a read states.
const START_KEY_DETAILED: &str =
    "The provided starting key is invalid: The provided key element does not match the schema";

/// The envelope that counts ONE clause.
const ONE_CLAUSE: &str = "1 validation error detected: ";

/// The table with a COMPOSITE primary key (`pk` S HASH, `sk` N RANGE) and a global secondary
/// index of its own key space, so a cursor can be read through two schemas.
const PAIR: &str = "ViolationSetPair";

/// That index: `gpk` (S) HASH, `gsk` (N) RANGE.
const INDEX: &str = "ByGpk";

/// The table with ONE key attribute (`pk` S), so a cursor is that attribute or it is no key.
const SOLO: &str = "ViolationSetSolo";

/// An emulator holding both tables, ACTIVE, each with one item — so a token that IS the key of
/// the schema being paged has somewhere to resume from and the refusals below are about the
/// token rather than about the table.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": PAIR,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
                {"AttributeName": "gsk", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [
                    {"AttributeName": "gpk", "KeyType": "HASH"},
                    {"AttributeName": "gsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": SOLO,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the composite table", PAIR).await;
    describe_when_active(&router, "the single-key table", SOLO).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": PAIR,
               "Item": {"pk": {"S": "one"}, "sk": {"N": "1"},
                        "gpk": {"S": "g"}, "gsk": {"N": "2"}}}),
    )
    .await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": SOLO, "Item": {"pk": {"S": "one"}}}),
    )
    .await;
    router
}

/// The message `request` is refused with, asserted a 400 `ValidationException` first so any
/// other answer is reported as itself.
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
        "case {case:?} ({operation}): expected a 400 ValidationException, got {status} with \
         {body}"
    );
    message(&body)
}

/// One cursor row: the token a read carries, the schema it is read against, and whether it
/// STATES a key element that schema does not match.
struct Cursor {
    case: &'static str,
    table: &'static str,
    /// The index the read pages, where it pages one.
    index: Option<&'static str>,
    /// The partition a `Query`'s key condition selects, named for the schema being paged.
    partition: (&'static str, Value),
    token: Value,
    /// Whether the token states such an element, which is what the read that details a
    /// mismatch tells behind the invalid-token sentence.
    states_a_mismatched_element: bool,
}

/// The rows of rule 1: every shape a cursor can take against the schema it is read through.
fn cursors() -> Vec<Cursor> {
    let solo_partition = ("pk", json!({"S": "one"}));
    let pair_partition = ("pk", json!({"S": "one"}));
    let index_partition = ("gpk", json!({"S": "g"}));
    vec![
        Cursor {
            case: "a single-key schema, the key attribute declared S carried as a number",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"pk": {"N": "1"}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a single-key schema, an attribute it declares no key for",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"other": {"S": "one"}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a single-key schema, a spare attribute beside the key",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"pk": {"S": "one"}, "spare": {"S": "x"}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a single-key schema, no attribute at all",
            table: SOLO,
            index: None,
            partition: solo_partition,
            token: json!({}),
            states_a_mismatched_element: false,
        },
        Cursor {
            case: "a composite schema, the sort key declared N carried as a string",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a composite schema, the sort key carried as a number set",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"NS": ["1"]}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a composite schema, the sort key left out",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a composite schema, the partition key left out",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"sk": {"N": "1"}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a composite schema, a third attribute beside both keys",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
            states_a_mismatched_element: true,
        },
        Cursor {
            case: "a composite schema, no attribute at all",
            table: PAIR,
            index: None,
            partition: pair_partition,
            token: json!({}),
            states_a_mismatched_element: false,
        },
        // An INDEX cursor carries both schemas' key attributes, so one short of an element is
        // no cursor of that index at all — the one shape that keeps the sentence alone on
        // either read.
        Cursor {
            case: "an index cursor short of the table's sort key",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition.clone(),
            token: json!({"gpk": {"S": "g"}, "gsk": {"N": "2"}, "pk": {"S": "one"}}),
            states_a_mismatched_element: false,
        },
        Cursor {
            case: "an index cursor carrying an attribute neither schema declares",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition,
            token: json!({"gpk": {"S": "g"}, "gsk": {"N": "2"}, "pk": {"S": "one"},
                          "sk": {"N": "1"}, "spare": {"S": "x"}}),
            states_a_mismatched_element: true,
        },
    ]
}

/// RULE 1: the mismatch clause stands behind the sentence exactly for a token that states an
/// element the schema does not match, on the read that details one.
#[tokio::test]
async fn a_cursor_that_states_a_mismatched_key_element_is_told_which_rule_turned_it_down() {
    let router = seeded().await;

    for row in cursors() {
        for operation in ["Query", "Scan"] {
            let case = format!("{} on {operation}", row.case);
            let mut request = json!({
                "TableName": row.table,
                "ExclusiveStartKey": row.token.clone(),
            });
            if let Some(index) = row.index {
                request["IndexName"] = json!(index);
            }
            if operation == "Query" {
                let (attribute, value) = &row.partition;
                request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
                request["ExpressionAttributeValues"] = json!({":p": value.clone()});
            }
            // The read that DETAILS a mismatch states the clause behind the sentence; the read
            // that states every token it cannot place invalid keeps the sentence alone.
            let expected = match row.states_a_mismatched_element && operation == "Scan" {
                true => START_KEY_DETAILED,
                false => START_KEY_INVALID,
            };
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected exactly {expected:?}, got {stated:?}"
            );
            // Whichever half it states, the message is fixed text: nothing the token named
            // reaches it.
            for named in ["pk", "sk", "gpk", "gsk", "spare", "other", INDEX] {
                assert!(
                    !stated.contains(named),
                    "case {case:?}: the refusal must not name {named:?}, got {stated:?}"
                );
            }
        }
    }

    // The CONTROL: a token that IS the key of the schema being paged resumes the read instead
    // of earning either sentence, so the rows above are about the token's own shape.
    for (case, request) in [
        (
            "the composite table's own key",
            json!({"TableName": PAIR, "Select": "COUNT",
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
        ),
        (
            "the index's key beside the table's",
            json!({"TableName": PAIR, "IndexName": INDEX, "Select": "COUNT",
                   "ExclusiveStartKey": {"gpk": {"S": "g"}, "gsk": {"N": "2"},
                                         "pk": {"S": "one"}, "sk": {"N": "1"}}}),
        ),
    ] {
        let page = ok(&router, "Scan", request).await;
        assert_eq!(
            page["Count"],
            json!(0),
            "case {case:?}: the page resumes strictly after the only item, got {page}"
        );
    }
}

/// The most write requests one table's list may carry, as the model declares it
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")`
/// gives a value of `WriteRequests`, itself `@length{min:1,max:25}`).
const MAX_WRITE_REQUESTS: usize = 25;

/// RULE 2: a per-table list outside that bound is refused by quoting the map at the member the
/// bound belongs to.
#[tokio::test]
async fn a_batch_write_list_past_its_bound_states_the_map_member_and_quotes_the_map() {
    let router = seeded().await;

    // Each row: how many write requests the list carries, whether they are puts or deletes, and
    // the key form the map holds the entry under — the clause quotes the map whichever form the
    // key took and whatever the list holds.
    let rows: [(&str, usize, bool); 4] = [
        ("one request past the bound, deletes", MAX_WRITE_REQUESTS + 1, false),
        ("one request past the bound, puts", MAX_WRITE_REQUESTS + 1, true),
        ("far past the bound, deletes", MAX_WRITE_REQUESTS + 15, false),
        ("far past the bound, puts", MAX_WRITE_REQUESTS * 2, true),
    ];

    for (case, count, puts) in rows {
        let requests: Vec<Value> = (0..count)
            .map(|at| match puts {
                true => json!({"PutRequest": {"Item": {"pk": {"S": format!("k{at}")},
                                                       "sk": {"N": at.to_string()}}}}),
                false => json!({"DeleteRequest": {"Key": {"pk": {"S": format!("k{at}")},
                                                          "sk": {"N": at.to_string()}}}}),
            })
            .collect();
        let stated = refusal(
            &router,
            case,
            "BatchWriteItem",
            json!({"RequestItems": {PAIR: requests}}),
        )
        .await;
        // The map as the clause quotes it: the one entry, its requests in the order the
        // request listed them, each attribute value over the whole frame of the service's own
        // attribute value object ([`crate::coral_value_rendering`]).
        let rendered: Vec<String> = (0..count)
            .map(|at| {
                let key = format!(
                    "{{pk={}, sk={}}}",
                    attribute_value(&json!({"S": format!("k{at}")})),
                    attribute_value(&json!({"N": at.to_string()}))
                );
                match puts {
                    true => format!(
                        "WriteRequest(putRequest=PutRequest(item={key}, \
                         workloadProfileName=null), deleteRequest=null)"
                    ),
                    false => format!(
                        "WriteRequest(putRequest=null, \
                         deleteRequest=DeleteRequest(key={key}, workloadProfileName=null))"
                    ),
                }
            })
            .collect();
        let expected = format!(
            "{ONE_CLAUSE}Value '{{{PAIR}=[{}]}}' at 'requestItems' failed to satisfy \
             constraint: Map value must satisfy constraint: [Member must have length less \
             than or equal to {MAX_WRITE_REQUESTS}, Member must have length greater than or \
             equal to 1]",
            rendered.join(", ")
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // THE CONTROL: a list of exactly the bound is SERVED, so the rows above are about the count
    // and not about the batch.
    let served = ok(
        &router,
        "BatchWriteItem",
        json!({"RequestItems": {PAIR: (0..MAX_WRITE_REQUESTS)
            .map(|at| json!({"PutRequest": {"Item": {"pk": {"S": format!("b{at}")},
                                                     "sk": {"N": at.to_string()}}}}))
            .collect::<Vec<Value>>()}}),
    )
    .await;
    assert_eq!(
        served["UnprocessedItems"],
        json!({}),
        "case a list of exactly the bound: expected every write applied, got {served}"
    );
}

/// RULE 3: the order an aggregated `UpdateItem` refusal lists its violations in.
#[tokio::test]
async fn an_update_item_lists_its_violations_in_the_order_the_service_states_them() {
    let router = seeded().await;

    // The whole message a request breaking three of its input's constraints at once earns: the
    // returned-values member's clause, then the clause about the entry of the legacy update map,
    // then the member the request states no value for. The value sets are each member's own
    // (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ReturnValue")` and
    // `#AttributeAction`), in the order this service publishes them.
    let stated = refusal(
        &router,
        "an update naming no key, with a report option and an action both outside their sets",
        "UpdateItem",
        json!({"TableName": PAIR, "ReturnValues": "NEW",
               "AttributeUpdates": {"a": {"Action": "REMOVE", "Value": {"S": "x"}}}}),
    )
    .await;
    let expected = "3 validation errors detected: Value 'NEW' at 'returnValues' failed to \
                    satisfy constraint: Member must satisfy enum value set: [ALL_NEW, \
                    UPDATED_OLD, ALL_OLD, NONE, UPDATED_NEW]; Value 'REMOVE' at \
                    'attributeUpdates.a.member.action' failed to satisfy constraint: Member \
                    must satisfy enum value set: [ADD, DELETE, PUT]; Value null at 'key' failed \
                    to satisfy constraint: Member must not be null";
    assert_eq!(
        stated, expected,
        "case an update breaking three constraints: expected {expected:?}, got {stated:?}"
    );

    // The ORDER itself, over rows that vary the rejected values and the other members the same
    // request breaks: the returned-values member's clause stands before the legacy update map's
    // wherever both are reported, the capacity member's before both, and the member the request
    // states no value for last.
    let rows: [(&str, &str, &str, bool); 4] = [
        ("another pair of values", "OLD", "SET", false),
        ("a value of another enum", "ALL", "ADDED", false),
        ("a declared value in the wrong case", "all_old", "put", false),
        ("a capacity report outside its set beside them", "OLD", "SET", true),
    ];
    for (case, report, action, capacity) in rows {
        let mut request = json!({
            "TableName": PAIR,
            "ReturnValues": report,
            "AttributeUpdates": {"zz": {"Action": action, "Value": {"S": "x"}}},
        });
        if capacity {
            request["ReturnConsumedCapacity"] = json!("Y");
        }
        let stated = refusal(&router, case, "UpdateItem", request).await;
        let report_at = stated.find("at 'returnValues'");
        let action_at = stated.find("at 'attributeUpdates.zz.member.action'");
        let key_at = stated.find("at 'key'");
        assert!(
            report_at.is_some() && action_at.is_some() && report_at < action_at,
            "case {case:?}: expected the returnValues clause before the attributeUpdates one, \
             got {stated:?}"
        );
        assert!(
            key_at > action_at,
            "case {case:?}: expected the absent member's clause last, got {stated:?}"
        );
        if capacity {
            let capacity_at = stated.find("at 'returnConsumedCapacity'");
            assert!(
                capacity_at.is_some() && capacity_at < report_at,
                "case {case:?}: expected the capacity member's clause first, got {stated:?}"
            );
        }
    }

    // THE CONTROL: the same update with values inside both sets and the key stated is SERVED.
    ok(
        &router,
        "UpdateItem",
        json!({"TableName": PAIR, "ReturnValues": "ALL_NEW",
               "Key": {"pk": {"S": "one"}, "sk": {"N": "1"}},
               "AttributeUpdates": {"zz": {"Action": "PUT", "Value": {"S": "x"}}}}),
    )
    .await;
}

/// RULE 4: the export of a table that does not exist is told THAT, whatever else the request
/// got wrong.
#[tokio::test]
async fn an_export_of_a_table_that_is_not_there_is_refused_before_its_filter_is_read() {
    let router = seeded().await;
    let absent = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/NoSuchExportTable");

    // Each row: a `FilterSpecification` the operation would otherwise refuse — an attribute name
    // of no characters, a substituted value map keyed by no characters, a key past the length a
    // substitution token may carry, and a key condition over an attribute the schema declares no
    // key for — so the rule holds whichever language the criteria were stated in.
    let filters: [(&str, Value); 4] = [
        (
            "a projection naming an attribute of no characters",
            json!({"ExpressionAttributeNames": {"": "pk"}}),
        ),
        (
            "a filter expression whose value map is keyed by no characters",
            json!({"FilterExpression": "pk = :p", "ExpressionAttributeValues": {"": {"S": "x"}}}),
        ),
        (
            // 255 bytes is the most a substitution token may carry, the prefix included, so a
            // token of 256 is one byte past it.
            "a filter expression whose value map key is past the token length",
            json!({"FilterExpression": "pk = :p",
                   "ExpressionAttributeValues": {format!(":{}", "v".repeat(255)): {"S": "x"}}}),
        ),
        (
            "a key condition over an attribute the schema keys nothing on",
            json!({"KeyConditionExpression": "nope = :p",
                   "ExpressionAttributeValues": {":p": {"S": "x"}}}),
        ),
    ];

    for (case, filter) in filters {
        let (status, body) = call(
            &router,
            "ExportTableToPointInTime",
            json!({"TableArn": absent, "S3Bucket": "a-bucket",
                   "ClientToken": format!("token-{}", case.len()),
                   "FilterSpecification": filter}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (
                400,
                "TableNotFoundException",
                format!("Table not found: {absent}").as_str()
            ),
            "case {case:?}: expected the modelled table-not-found refusal, got {status} with \
             {body}"
        );
        assert_eq!(
            error_type(&body),
            "com.amazonaws.dynamodb.v20120810#TableNotFoundException",
            "case {case:?}: expected the modelled error's own type, got {body}"
        );
    }

    // THE CONTROL: the same filter against a table that IS there is refused for the filter, so
    // the rows above are about the check order and not about a filter nothing reads.
    let stated = refusal(
        &router,
        "the same filter against a table that exists",
        "ExportTableToPointInTime",
        json!({"TableArn": format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/{PAIR}"),
               "S3Bucket": "a-bucket",
               "ClientToken": "token-present",
               "FilterSpecification": {"ExpressionAttributeNames": {"": "pk"}}}),
    )
    .await;
    assert!(
        !stated.contains("Table not found"),
        "case the same filter against a table that exists: expected the filter's own refusal, \
         got {stated:?}"
    );
}

/// RULE 5: the combining member is held to its value set only where a map gives it entries to
/// combine.
#[tokio::test]
async fn a_combining_member_with_no_map_to_combine_is_not_held_to_its_value_set() {
    let router = seeded().await;

    // The recorded shape of the rule: a read whose table name breaks the form AND whose
    // combining member is outside its set, with no map for that member, is told about the
    // name alone.
    let name_clause = "failed to satisfy constraint: Member must satisfy regular expression \
                       pattern: [a-zA-Z0-9_.-]+";
    // The rows vary the rejected combining value (a value of no enum, a declared value in the
    // wrong case, a value of another enum) and the read that carried it.
    for value in ["XOR", "and", "ALL_OLD"] {
        for (case, operation, mut request) in [
            (
                "a query",
                "Query",
                json!({"TableName": "q q",
                       "KeyConditionExpression": "pk = :p",
                       "ExpressionAttributeValues": {":p": {"S": "one"}}}),
            ),
            ("a scan", "Scan", json!({"TableName": "q q"})),
        ] {
            let case = format!("{case} carrying the operator {value:?} with no map");
            request["ConditionalOperator"] = json!(value);
            let stated = refusal(&router, &case, operation, request).await;
            let expected =
                format!("{ONE_CLAUSE}Value 'q q' at 'tableName' {name_clause}");
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // THE FIRST CONTRAST: with a map holding entries for it to combine the member IS held to
    // its set, so the rows above are about the pairing and not about a clause never stated.
    let combining = refusal(
        &router,
        "a scan whose filter gives the operator two conditions to combine",
        "Scan",
        json!({"TableName": PAIR, "ConditionalOperator": "XOR",
               "ScanFilter": {
                   "a": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "x"}]},
                   "b": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "y"}]},
               }}),
    )
    .await;
    assert!(
        combining.contains("enum value set"),
        "case a filter with two conditions: expected the member's value-set clause, got \
         {combining:?}"
    );

    // THE SECOND CONTRAST: the member sent with no map at all, and nothing else wrong, is
    // refused by the rule about that pairing — whichever value it carried.
    for value in ["XOR", "AND"] {
        let case = format!("a scan carrying the operator {value:?} and nothing else wrong");
        let stated = refusal(
            &router,
            &case,
            "Scan",
            json!({"TableName": PAIR, "ConditionalOperator": value}),
        )
        .await;
        assert_eq!(
            stated, "ConditionalOperator cannot be used without Filter or Expected",
            "case {case:?}: expected the pairing rule's own sentence, got {stated:?}"
        );
    }
}

/// RULE 6: which alternatives the no-op update sentence lists.
#[tokio::test]
async fn an_update_that_asks_for_nothing_lists_the_alternatives_it_did_not_state() {
    let router = seeded().await;

    // The alternatives the service documents, in the order it states them.
    let every = "ProvisionedThroughput, BillingMode, UpdateStreamEnabled, \
                 GlobalSecondaryIndexUpdates, SSESpecification, ReplicaUpdates, \
                 MultiAccountReplicaReady, ReplicaTransitRoleArn, MultiRegionConsistency, \
                 DeletionProtectionEnabled, OnDemandThroughput, WarmThroughput or TableClass";
    // The same list without the one alternative a request CAN state while still asking for
    // nothing.
    let without = "ProvisionedThroughput, BillingMode, UpdateStreamEnabled, \
                   GlobalSecondaryIndexUpdates, SSESpecification, ReplicaUpdates, \
                   MultiAccountReplicaReady, ReplicaTransitRoleArn, DeletionProtectionEnabled, \
                   OnDemandThroughput, WarmThroughput or TableClass";

    // Each row: what the request states beside the table name, and the alternatives it is told
    // about. The rows vary the member sent (none, the consistency member inside its set and
    // outside it) and the lists that ask for nothing because they carry no entry.
    let rows: [(&str, Value, &str); 5] = [
        ("the table name alone", json!({}), every),
        (
            "an index update list with no entry",
            json!({"GlobalSecondaryIndexUpdates": []}),
            every,
        ),
        (
            "an attribute declaration that changes nothing on its own",
            json!({"AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}]}),
            every,
        ),
        (
            "the consistency member inside its set",
            json!({"MultiRegionConsistency": "EVENTUAL"}),
            without,
        ),
        (
            "the other value of the consistency member's set",
            json!({"MultiRegionConsistency": "STRONG"}),
            without,
        ),
    ];

    for (case, stated_members, alternatives) in rows {
        let mut request = json!({"TableName": PAIR});
        for (member, value) in stated_members.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let stated = refusal(&router, case, "UpdateTable", request).await;
        let expected = format!("At least one of {alternatives} is required");
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // THE CONTROL: an update that DOES ask for something is served, so the rows above are about
    // the request asking for nothing.
    let updated = ok(
        &router,
        "UpdateTable",
        json!({"TableName": PAIR, "DeletionProtectionEnabled": true}),
    )
    .await;
    assert_eq!(
        updated["TableDescription"]["DeletionProtectionEnabled"],
        json!(true),
        "case an update that asks for something: expected the setting applied, got {updated}"
    );
}
