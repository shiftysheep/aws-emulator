// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RESUME TOKEN the paged reads take: `ExclusiveStartKey` on
//! `Query` and on `Scan`.
//!
//! The rules pinned here:
//!
//! 1. a `LastEvaluatedKey` a page reported is a token the next request resumes from, and
//!    the pages it drives partition the matching items with none lost and none repeated;
//! 2. a starting key that is NO key of the schema being paged — an attribute the
//!    schema does not declare, an extra attribute beside the key, a declared key attribute
//!    left out, a declared key attribute stated in another TYPE than the schema declares —
//!    is refused as the
//!    invalid TOKEN it is: 400 `ValidationException` stating that the starting key is
//!    invalid, with the schema's own mismatch behind that sentence on the read that
//!    DETAILS a mismatch against the key schema (`Scan`, for every token that STATES a key
//!    element the schema does not match) and nothing of the way it missed otherwise — rather
//!    than the schema's
//!    mismatch ALONE, which is what AWS
//!    words for a `Key` member that addresses ONE
//!    item and is what `GetItem` and `DeleteItem` carry;
//! 3. the refusal is the same for both paged reads and for both key schemas a table can
//!    declare, and a refused request pages nothing.
//!
//! Every test drives the operations over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same
//! `MultiServiceRouter` the emulator's front doors use, and rule 2 is asserted over a
//! TABLE of malformed tokens crossed with the two operations that take one.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The refusal AWS states for a starting key that is not a key of the schema being
/// paged, as this crate records it: the invalid-token sentence, which is the whole message
/// where the read states nothing more.
fn start_key_invalid() -> String {
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::START_KEY_INVALID_MESSAGE.to_string()
}

/// The clause AWS states for a `Key` MEMBER that is not the table's primary key, which a paged
/// read states only BEHIND its own sentence and never instead of it: each member is refused in
/// the terms it is stated in.
const KEY_SCHEMA_MISMATCH: &str =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::KEY_SCHEMA_MISMATCH_MESSAGE;

/// Wait for the CONDITION whatever the clock owes a table leaves behind: poll
/// `DescribeTable` until it reports the table `ACTIVE`, the waiter loop every suite of this
/// crate shares, so no row depends on how fast the host runs.
async fn settle(router: &MultiServiceRouter, name: &str) {
    describe_when_active(router, "seed the paging table", name).await;
}

/// A table with ONE key attribute, holding `count` items in one partition.
async fn simple_table(router: &MultiServiceRouter, name: &str, count: usize) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    settle(router, name).await;
    for position in 0..count {
        ok(
            router,
            "PutItem",
            json!({"TableName": name, "Item": {"Part": {"S": format!("p{position}")}}}),
        )
        .await;
    }
}

/// A table with a COMPOSITE key, holding `count` items in the partition `"one"`.
async fn composite_table(router: &MultiServiceRouter, name: &str, count: usize) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [
                {"AttributeName": "Part", "KeyType": "HASH"},
                {"AttributeName": "Sort", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "Part", "AttributeType": "S"},
                {"AttributeName": "Sort", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    settle(router, name).await;
    for position in 0..count {
        ok(
            router,
            "PutItem",
            json!({"TableName": name,
                   "Item": {"Part": {"S": "one"}, "Sort": {"N": position.to_string()}}}),
        )
        .await;
    }
}

/// One `Query` of the whole `"one"` partition, resumed from `start` when there is one.
async fn query_page(router: &MultiServiceRouter, table: &str, limit: i64, start: &Value) -> Value {
    let mut request = json!({
        "TableName": table,
        "KeyConditionExpression": "Part = :p",
        "ExpressionAttributeValues": {":p": {"S": "one"}},
        "Limit": limit,
    });
    if !start.is_null() {
        request["ExclusiveStartKey"] = start.clone();
    }
    ok(router, "Query", request).await
}

#[tokio::test]
async fn a_last_evaluated_key_resumes_the_page_it_was_reported_on() {
    let router = emulator();
    composite_table(&router, "PagedByToken", 7).await;

    // Rows differ in the page size, so the same seven items are partitioned differently:
    // every page is driven by the token the previous one reported, and what the walk
    // collects is each item exactly once, in key order.
    for (case, limit) in [
        ("one item per page", 1_i64),
        ("two items per page", 2),
        ("three items per page", 3),
        ("every item in one page", 7),
    ] {
        let mut collected: Vec<String> = Vec::new();
        let mut start = Value::Null;
        for _ in 0..16 {
            let page = query_page(&router, "PagedByToken", limit, &start).await;
            let items = page["Items"].as_array().cloned().unwrap_or_default();
            assert!(
                items.len() <= usize::try_from(limit).unwrap_or(0),
                "case {case}: a page holds at most the Limit, got {page}"
            );
            for item in &items {
                collected.push(item["Sort"]["N"].as_str().unwrap_or_default().to_string());
            }
            start = page["LastEvaluatedKey"].clone();
            // A page that reached the Limit reports where it stopped whether or not an
            // item is left to evaluate, so a walk whose last item filled a page asks for
            // one page more: that page is the only empty one, and it is the one that
            // reports no token.
            assert!(
                !items.is_empty() || start.is_null(),
                "case {case}: only the page past the last item is empty, got {page}"
            );
            if start.is_null() {
                break;
            }
        }
        assert_eq!(
            collected,
            (0..7).map(|n| n.to_string()).collect::<Vec<String>>(),
            "case {case}: the pages the tokens drove hold every item once, in key order"
        );
    }
}

#[tokio::test]
async fn a_starting_key_that_is_not_a_key_of_the_schema_is_an_invalid_token() {
    let router = emulator();
    simple_table(&router, "TokensSimple", 3).await;
    composite_table(&router, "TokensComposite", 3).await;

    // Rows differ in HOW the token fails to name a key of the schema: an attribute the
    // schema does not declare, an extra attribute beside the key, a declared key attribute
    // left out, a key attribute carrying another TYPE than the schema declares, and a map
    // carrying no attribute at all each leave the token no key of that schema, so each earns
    // the invalid-token refusal — with the key schema's own mismatch behind it on the read
    // that details one, for the rows that ARE a mismatch against that schema (the token
    // carries every declared element and types one against it). Each is
    // refused the same way whichever key schema the table declares.
    let invalid = start_key_invalid();
    let start_key_invalid = invalid.as_str();
    // A token that STATES a key element the schema does not match — an attribute it declares no
    // key for, a spare attribute beside the key, a declared element left out, or a declared
    // element in another TYPE — is the mismatch the table walk states behind that sentence; a
    // token carrying no attribute at all states no element for the schema to match, so it keeps
    // the sentence alone.
    let detailed = format!("{start_key_invalid}: {KEY_SCHEMA_MISMATCH}");
    let start_key_mismatch = detailed.as_str();
    let simple_tokens: Vec<(&str, Value, &str)> = vec![
        (
            "an attribute the schema does not declare",
            json!({"Nope": {"S": "x"}}),
            start_key_mismatch,
        ),
        (
            "an extra attribute beside the key",
            json!({"Part": {"S": "p0"}, "Spare": {"S": "x"}}),
            start_key_mismatch,
        ),
        (
            "the key attribute as a number",
            json!({"Part": {"N": "1"}}),
            start_key_mismatch,
        ),
        (
            "the key attribute as a set",
            json!({"Part": {"SS": ["p0"]}}),
            start_key_mismatch,
        ),
        ("no attribute at all", json!({}), start_key_invalid),
    ];
    let composite_tokens: Vec<(&str, Value, &str)> = vec![
        (
            "the sort key as a string",
            json!({"Part": {"S": "one"}, "Sort": {"S": "1"}}),
            start_key_mismatch,
        ),
        (
            "a third attribute beside both keys",
            json!({"Part": {"S": "one"}, "Sort": {"N": "1"}, "Spare": {"S": "x"}}),
            start_key_mismatch,
        ),
        (
            "only the partition key of a composite schema",
            json!({"Part": {"S": "one"}}),
            start_key_mismatch,
        ),
        (
            "only the sort key of a composite schema",
            json!({"Sort": {"N": "1"}}),
            start_key_mismatch,
        ),
    ];

    for (table, tokens) in [
        ("TokensSimple", simple_tokens),
        ("TokensComposite", composite_tokens),
    ] {
        for (case, token, by_scan) in tokens {
            for operation in ["Query", "Scan"] {
                // The read that states the token invalid for every token it cannot place
                // keeps that sentence whatever the token was.
                let stated = match operation {
                    "Query" => start_key_invalid,
                    _ => by_scan,
                };
                let mut request = json!({"TableName": table, "ExclusiveStartKey": token.clone()});
                if operation == "Query" {
                    request["KeyConditionExpression"] = json!("Part = :p");
                    request["ExpressionAttributeValues"] = json!({":p": {"S": "one"}});
                }
                let (status, body) = call(&router, operation, request.clone()).await;
                assert_eq!(
                    (status, error_code(&body).as_str(), message(&body).as_str()),
                    (400, "ValidationException", stated),
                    "case {case:?} on {operation} over {table}: expected the refusal \
                     {stated:?}, got {status} with {body}"
                );
            }
        }
    }

    // A `Key` MEMBER that misses the schema keeps its own wording: the two members are
    // refused in the terms each is stated in.
    let (status, body) = call(
        &router,
        "GetItem",
        json!({"TableName": "TokensSimple", "Key": {"Nope": {"S": "x"}}}),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body).as_str()),
        (400, "ValidationException", KEY_SCHEMA_MISMATCH),
        "case a Key member that misses the schema: it keeps the Key wording, got {status} with \
         {body}"
    );

    // The refusals paged nothing: a valid token still drives the walk afterwards.
    let page = query_page(&router, "TokensComposite", 2, &Value::Null).await;
    let resumed = query_page(&router, "TokensComposite", 2, &page["LastEvaluatedKey"]).await;
    assert_eq!(
        (page["Count"].clone(), resumed["Count"].clone()),
        (json!(2), json!(1)),
        "case after the refusals: the table still pages, got {page} then {resumed}"
    );
}
