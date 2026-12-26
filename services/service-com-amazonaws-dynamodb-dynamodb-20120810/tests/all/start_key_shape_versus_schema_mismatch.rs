// SPDX-License-Identifier: CC0-1.0

//! WHERE the line runs between a resume token that is no key of the schema being paged and a
//! token that is a MISMATCH against it — the one cursor defect a read may tell further.
//!
//! RULE: a refusal of an `ExclusiveStartKey` states a key-element mismatch behind the
//! invalid-token sentence where the token STATES a key element the schema being paged does not
//! match — one naming an attribute that schema declares no key for (a spare attribute beside
//! the key included), one SHORT of an element it declares, and one naming only its key
//! attributes while stating one of them in a type other than the table's
//! `AttributeDefinitions` declare for it; a token that states no element at all carries nothing
//! for that schema to match, so every read states the
//! fixed invalid-token sentence
//!
//! > "The provided starting key is invalid"
//!
//! and nothing after it — as does either read for an INDEX cursor SHORT of an element either
//! schema declares, an index cursor being a key of both schemas at once. Which read tells the
//! mismatch further is the read's own: the table
//! walk a `Scan` performs states the key schema's own mismatch behind that sentence, while a
//! `Query` states the one invalid-token sentence for every token it cannot place.
//!
//! The rows span what the rule generalises over: whether the schema declares ONE key attribute
//! or two, WHICH element the token is short of or types against the schema, the declared and
//! supplied type pair (`S` against `N`, `N` against `S`, and a scalar against a set), the
//! shapes that state no element of the schema at all, the read carrying the token (`Query` and
//! `Scan`) and the `Select` it asks for (the projection each read defaults to, and the `COUNT`
//! that projects nothing). Each row asserts the WHOLE message, and the pairing both ways round:
//! the mismatch clause stands behind the sentence exactly for the rows that state a key element
//! the schema does not match, and never for the rows that state none.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and each table is waited for by POLLING the reader for the status the clock owes
//! it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// AWS's whole refusal of a token that is no key of the schema being paged, written out here
/// as a literal rather than read off the crate under test so the WORDING is what these rows are
/// held to.
const START_KEY_INVALID: &str = "The provided starting key is invalid";

/// The clause the key schema states for a key that is not the table's primary key, which the
/// read that DETAILS a mismatch carries BEHIND the sentence above — and never instead of it.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The table of ONE key attribute (`pk`, declared `S`).
const SOLO: &str = "CursorShapeSolo";

/// The table of TWO (`pk` `S` HASH, `sk` `N` RANGE).
const PAIR: &str = "CursorShapePair";

/// That table's global secondary index (`gpk` `S` HASH), whose cursor carries the index's key
/// attribute beside the table's own two.
const INDEX: &str = "ByGpk";

/// The `Select` values every row is driven under: the projection each read defaults to, and the
/// `COUNT` that projects nothing at all — a token is read through the schema either way.
const SELECTS: [Option<&str>; 2] = [None, Some("COUNT")];

/// Create both tables and seed one item in each, so a token that IS a key of the schema has
/// somewhere to resume from and the refusals below are about the token and not about the table.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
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
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the single-key table", SOLO).await;
    describe_when_active(&router, "the composite table", PAIR).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": SOLO, "Item": {"pk": {"S": "one"}}}),
    )
    .await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": PAIR,
            "Item": {"pk": {"S": "one"}, "sk": {"N": "1"}, "gpk": {"S": "g"}},
        }),
    )
    .await;
    router
}

/// One row: the token a read carries, and whether it STATES a key element the schema being
/// paged does not match — which is what decides whether the read that details one tells it
/// further.
struct Row {
    case: &'static str,
    table: &'static str,
    /// The index the read pages, where it pages one.
    index: Option<&'static str>,
    /// The partition a `Query`'s key condition selects, named for the schema being paged.
    partition: (&'static str, Value),
    token: Value,
    /// Whether the token states a key element that schema does not match.
    mismatches_the_schema: bool,
}

impl Row {
    /// The whole message `operation` states for this token: the invalid-token sentence, with
    /// the key schema's own mismatch behind it only where the token STATES an element that
    /// schema does not match and the read DETAILS one.
    fn stated_by(&self, operation: &str) -> String {
        match self.mismatches_the_schema && operation == "Scan" {
            true => format!("{START_KEY_INVALID}: {KEY_SCHEMA_MISMATCH}"),
            false => START_KEY_INVALID.to_string(),
        }
    }
}

fn rows() -> Vec<Row> {
    let solo_partition = ("pk", json!({"S": "one"}));
    let pair_partition = ("pk", json!({"S": "one"}));
    let index_partition = ("gpk", json!({"S": "g"}));
    vec![
        // A schema of ONE key attribute: the token is that attribute or it is no key at all.
        Row {
            case: "a single-key schema, the key attribute declared S carried as a number",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"pk": {"N": "1"}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a single-key schema, the key attribute carried as a string set",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"pk": {"SS": ["one"]}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a single-key schema, no attribute at all",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({}),
            mismatches_the_schema: false,
        },
        Row {
            case: "a single-key schema, an attribute it declares no key for",
            table: SOLO,
            index: None,
            partition: solo_partition.clone(),
            token: json!({"other": {"S": "one"}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a single-key schema, a spare attribute beside the key",
            table: SOLO,
            index: None,
            partition: solo_partition,
            token: json!({"pk": {"S": "one"}, "spare": {"S": "x"}}),
            mismatches_the_schema: true,
        },
        // A COMPOSITE schema: a token short of one of its two elements is no key of it, and a
        // token carrying both with one typed against the schema is the mismatch.
        Row {
            case: "a composite schema, the sort key declared N carried as a string",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"S": "1"}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a composite schema, the partition key declared S carried as a number",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"N": "1"}, "sk": {"N": "1"}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a composite schema, the sort key carried as a number set",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"NS": ["1"]}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a composite schema, the sort key left out",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a composite schema, the partition key left out",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"sk": {"N": "1"}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a composite schema, a third attribute beside both keys",
            table: PAIR,
            index: None,
            partition: pair_partition.clone(),
            token: json!({"pk": {"S": "one"}, "sk": {"N": "1"}, "spare": {"S": "x"}}),
            mismatches_the_schema: true,
        },
        Row {
            case: "a composite schema, no attribute at all",
            table: PAIR,
            index: None,
            partition: pair_partition,
            token: json!({}),
            mismatches_the_schema: false,
        },
        // An INDEX cursor carries both schemas' key attributes, so one short of an element is
        // no cursor of that index at all.
        Row {
            case: "an index cursor short of the table's sort key",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition.clone(),
            token: json!({"gpk": {"S": "g"}, "pk": {"S": "one"}}),
            mismatches_the_schema: false,
        },
        Row {
            case: "an index cursor carrying only the index's own key",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition.clone(),
            token: json!({"gpk": {"S": "g"}}),
            mismatches_the_schema: false,
        },
        Row {
            case: "an index cursor carrying an attribute neither schema declares",
            table: PAIR,
            index: Some(INDEX),
            partition: index_partition,
            token: json!({"gpk": {"S": "g"}, "pk": {"S": "one"}, "sk": {"N": "1"},
                          "spare": {"S": "x"}}),
            mismatches_the_schema: true,
        },
    ]
}

#[tokio::test]
async fn only_a_token_that_states_a_mismatched_key_element_states_the_schema_mismatch() {
    let router = seeded().await;

    for row in rows() {
        for operation in ["Query", "Scan"] {
            for select in SELECTS {
                let case = format!(
                    "{} on {operation} with Select {}",
                    row.case,
                    select.unwrap_or("absent")
                );
                let mut request = json!({
                    "TableName": row.table,
                    "ExclusiveStartKey": row.token.clone(),
                });
                if let Some(index) = row.index {
                    request["IndexName"] = json!(index);
                }
                if let Some(select) = select {
                    request["Select"] = json!(select);
                }
                if operation == "Query" {
                    let (attribute, value) = &row.partition;
                    request["KeyConditionExpression"] = json!(format!("{attribute} = :p"));
                    request["ExpressionAttributeValues"] = json!({":p": value.clone()});
                }
                let (status, body) = call(&router, operation, request).await;
                let answered = message(&body);
                let expected = row.stated_by(operation);
                assert_eq!(
                    (status, error_code(&body).as_str(), answered.as_str()),
                    (400, "ValidationException", expected.as_str()),
                    "case {case:?}: expected the refusal {expected:?}, got {status} with {body}"
                );
                // The pairing, both ways round: the key schema's mismatch stands behind the
                // sentence exactly for a token that carries every declared element and types
                // one against the schema, on the read that details one — and never for a token
                // that is no key of that schema to begin with.
                assert_eq!(
                    answered.contains(KEY_SCHEMA_MISMATCH),
                    row.mismatches_the_schema && operation == "Scan",
                    "case {case:?}: the clause {KEY_SCHEMA_MISMATCH:?} belongs behind the \
                     sentence only for a token that states an element the schema does not \
                     match, got {answered:?}"
                );
                // Whichever half it states, the message is fixed text: nothing the token named
                // reaches it.
                for named in ["pk", "sk", "gpk", "spare", "other", INDEX] {
                    assert!(
                        !answered.contains(named),
                        "case {case:?}: the refusal must not name {named:?}, got {answered:?}"
                    );
                }
            }
        }
    }

    // The control: a token that carries every key attribute of the schema being paged in the
    // type that schema declares pages the read instead of earning either sentence, so the rows
    // above are about the token's shape and type and not about the call.
    for (case, request) in [
        (
            "the single-key table's own key",
            json!({"TableName": SOLO, "Select": "COUNT",
                   "ExclusiveStartKey": {"pk": {"S": "one"}}}),
        ),
        (
            "the composite table's own key",
            json!({"TableName": PAIR, "Select": "COUNT",
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
        ),
        (
            "the index's key beside the table's",
            json!({"TableName": PAIR, "IndexName": INDEX, "Select": "COUNT",
                   "ExclusiveStartKey": {"gpk": {"S": "g"}, "pk": {"S": "one"},
                                         "sk": {"N": "1"}}}),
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
