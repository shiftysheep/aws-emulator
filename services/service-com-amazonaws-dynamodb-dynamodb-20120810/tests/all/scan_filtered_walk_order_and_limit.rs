// SPDX-License-Identifier: CC0-1.0

//! What a `FilterExpression` does to the ORDER a `Scan` answers in, and what a `Limit`
//! bounds when one is carried.
//!
//! "A filter expression is applied after a Scan finishes but before the results are
//! returned" (`Scan$FilterExpression`), and "a single Scan operation first reads up to the
//! maximum number of items set (if using the Limit parameter) ... If you need to further
//! refine the Scan results, you can optionally provide a filter expression" (the `Scan`
//! doc). The two sentences together state the rule this suite reads, over the walk the
//! suites beside it pin (`scan_unfiltered_walk_order`):
//!
//! 1. a filter REMOVES rows and reorders none, so a filtered scan answers the walk's own
//!    order restricted to the rows the filter keeps — `Items[0]` of a filtered scan is the
//!    first row of the walk the filter kept, whatever the filter said;
//! 2. a `Limit` bounds what the page EVALUATES and not what it answers: a page evaluates at
//!    most that many rows ("ScannedCount [is] the number of items evaluated"), answers at
//!    most the ones of them the filter kept, and still reports where it stopped — "if
//!    LastEvaluatedKey is not empty, it does not necessarily mean that there is more data in
//!    the result set" (`Scan$LastEvaluatedKey`) — so a page that evaluated its whole `Limit`
//!    and answered none of it hands the client a token to page on with rather than looking
//!    like the end of the scan;
//! 3. paging a filtered scan with any `Limit` therefore carries along that same restricted
//!    order, row by row, losing and repeating nothing, and the pages together evaluate every
//!    row the table holds exactly once.
//!
//! WHERE a given key lands in the walk is the service's own internal placement, which the
//! model does not state and no caller can derive, so nothing here asserts a key's position:
//! every assertion is against the walk the table itself answers unfiltered. The rows span
//! what the rule generalises over — the form the filter takes ([`FILTERS`]: a presence test,
//! an absence test, `IN`, `BETWEEN`, `size`, `contains`, `attribute_type`, `NOT` and a
//! conjunction), how much of the table it keeps, and the page size the walk is read with
//! ([`LIMITS`]) — and every filter's expected answer is computed from the seeded rows by a
//! predicate written here rather than from a response.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok};

/// The seeded table the walk is read over: one row per partition key, so the walk's order is
/// the order of its partitions and a page bound falls between two of them.
const TABLE: &str = "ScanFilteredWalk";

/// One seeded row: its partition key and the attributes the filters are stated over. `label`
/// and `tags` are absent on some rows, which is what a presence test and a type test select.
struct Row {
    pk: &'static str,
    score: i64,
    state: &'static str,
    label: Option<&'static str>,
    tags: Option<&'static [&'static str]>,
}

/// The rows the table holds — enough partitions that a page bound cuts the walk in several
/// places, with values spread so that each row of [`FILTERS`] keeps a different share of
/// them.
const ROWS: [Row; 10] = [
    Row {
        pk: "r0",
        score: 1,
        state: "open",
        label: Some("L0"),
        tags: Some(&["alpha", "beta"]),
    },
    Row {
        pk: "r1",
        score: 2,
        state: "closed",
        label: Some("L1"),
        tags: Some(&["beta"]),
    },
    Row {
        pk: "r2",
        score: 3,
        state: "open",
        label: Some("LONGLABEL2"),
        tags: Some(&["gamma", "delta"]),
    },
    Row {
        pk: "r3",
        score: 1,
        state: "open",
        label: Some("L3"),
        tags: None,
    },
    Row {
        pk: "r4",
        score: 5,
        state: "paused",
        label: None,
        tags: Some(&["alpha"]),
    },
    Row {
        pk: "r5",
        score: 8,
        state: "closed",
        label: Some("L5"),
        tags: Some(&["epsilon"]),
    },
    Row {
        pk: "r6",
        score: 13,
        state: "open",
        label: Some("L6"),
        tags: None,
    },
    Row {
        pk: "r7",
        score: 21,
        state: "paused",
        label: Some("LONGLABEL7"),
        tags: Some(&["beta", "delta"]),
    },
    Row {
        pk: "r8",
        score: 34,
        state: "closed",
        label: None,
        tags: Some(&["gamma"]),
    },
    Row {
        pk: "r9",
        score: 2,
        state: "open",
        label: Some("L9"),
        tags: Some(&["alpha", "gamma"]),
    },
];

/// One filter the walk is read through: the expression, the substitution tokens it uses, and
/// the rows it keeps — stated as a predicate over [`ROWS`], so what the suite expects is
/// derived from the seeded data and not from what the emulator answered.
struct Filter {
    case: &'static str,
    expression: &'static str,
    /// The `ExpressionAttributeNames` and `ExpressionAttributeValues` this expression uses,
    /// in that order. Every attribute name is aliased, so no filter here depends on whether
    /// a name is a reserved word.
    substitutions: fn() -> (Value, Value),
    keeps: fn(&Row) -> bool,
}

/// The filter forms the rule is read over: one per comparison class the expression language
/// states a filter in ("FilterExpression ... the syntax ... is identical to that of a
/// condition expression", `Scan$FilterExpression`), each keeping a different, strictly
/// smaller share of the table than it holds.
const FILTERS: [Filter; 9] = [
    Filter {
        case: "attribute_exists keeps the rows that carry the attribute",
        expression: "attribute_exists(#l)",
        substitutions: || (json!({"#l": "label"}), json!({})),
        keeps: |row| row.label.is_some(),
    },
    Filter {
        case: "attribute_not_exists keeps the rows that do not",
        expression: "attribute_not_exists(#t)",
        substitutions: || (json!({"#t": "tags"}), json!({})),
        keeps: |row| row.tags.is_none(),
    },
    Filter {
        case: "IN keeps the rows whose value is one of the operands",
        expression: "#s IN (:closed, :paused)",
        substitutions: || {
            (
                json!({"#s": "state"}),
                json!({":closed": {"S": "closed"}, ":paused": {"S": "paused"}}),
            )
        },
        keeps: |row| matches!(row.state, "closed" | "paused"),
    },
    Filter {
        case: "BETWEEN keeps the rows inside the range",
        expression: "#sc BETWEEN :lo AND :hi",
        substitutions: || {
            (
                json!({"#sc": "score"}),
                json!({":lo": {"N": "2"}, ":hi": {"N": "8"}}),
            )
        },
        keeps: |row| (2..=8).contains(&row.score),
    },
    Filter {
        case: "size keeps the rows whose value is longer than the operand",
        expression: "size(#l) > :len",
        substitutions: || (json!({"#l": "label"}), json!({":len": {"N": "3"}})),
        keeps: |row| row.label.is_some_and(|label| label.len() > 3),
    },
    Filter {
        case: "contains keeps the rows whose set holds the operand",
        expression: "contains(#t, :tag)",
        substitutions: || (json!({"#t": "tags"}), json!({":tag": {"S": "beta"}})),
        keeps: |row| row.tags.is_some_and(|tags| tags.contains(&"beta")),
    },
    Filter {
        case: "attribute_type keeps the rows whose attribute is of that type",
        expression: "attribute_type(#t, :type)",
        substitutions: || (json!({"#t": "tags"}), json!({":type": {"S": "SS"}})),
        keeps: |row| row.tags.is_some(),
    },
    Filter {
        case: "NOT keeps the rows the operand does not",
        expression: "NOT #s = :closed",
        substitutions: || (json!({"#s": "state"}), json!({":closed": {"S": "closed"}})),
        keeps: |row| row.state != "closed",
    },
    Filter {
        case: "a conjunction keeps the rows both halves keep",
        expression: "#s = :open AND #sc < :cap",
        substitutions: || {
            (
                json!({"#s": "state", "#sc": "score"}),
                json!({":open": {"S": "open"}, ":cap": {"N": "3"}}),
            )
        },
        keeps: |row| row.state == "open" && row.score < 3,
    },
];

/// The page sizes a filtered walk is paged with: one row evaluated at a time, sizes that
/// fall inside the table, and one that evaluates most of it in a single page.
const LIMITS: [usize; 4] = [1, 2, 3, 7];

/// Create [`TABLE`] and seed [`ROWS`], written in an order that is neither the walk's nor
/// the rows' own, so nothing below can be reading back the order of the writes.
async fn seed(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, "ten rows under a string partition key", TABLE).await;
    for index in [7usize, 0, 4, 9, 2, 6, 1, 8, 3, 5] {
        let row = &ROWS[index];
        let mut item = json!({
            "pk": {"S": row.pk},
            "score": {"N": row.score.to_string()},
            "state": {"S": row.state},
        });
        if let Some(label) = row.label {
            item["label"] = json!({"S": label});
        }
        if let Some(tags) = row.tags {
            item["tags"] = json!({"SS": tags});
        }
        ok(router, "PutItem", json!({"TableName": TABLE, "Item": item})).await;
    }
}

/// Put `filter` on a `Scan` request: the expression and only the substitution tokens it
/// uses, since a token the request defines and no expression references makes the whole
/// request invalid.
fn with_filter(request: &mut Value, filter: &Filter) {
    let (names, values) = (filter.substitutions)();
    request["FilterExpression"] = json!(filter.expression);
    if names.as_object().is_some_and(|members| !members.is_empty()) {
        request["ExpressionAttributeNames"] = names;
    }
    if values.as_object().is_some_and(|members| !members.is_empty()) {
        request["ExpressionAttributeValues"] = values;
    }
}

/// The partition keys one page reports, in the order it reported them.
fn keys_of(page: &Value) -> Vec<String> {
    page.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| item["pk"]["S"].as_str().unwrap_or("<no pk>").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the row held under `pk` is one `filter` keeps.
fn keeps(filter: &Filter, pk: &str) -> bool {
    ROWS.iter()
        .find(|row| row.pk == pk)
        .is_some_and(|row| (filter.keeps)(row))
}

/// The walk `order` restricted to the rows `filter` keeps — what rule 1 says a filtered scan
/// answers.
fn restricted(order: &[String], filter: &Filter) -> Vec<String> {
    order
        .iter()
        .filter(|pk| keeps(filter, pk))
        .cloned()
        .collect()
}

/// The order one unfiltered `Scan` of [`TABLE`] answers its rows in: the walk every
/// assertion here is stated against.
async fn walk(router: &MultiServiceRouter) -> Vec<String> {
    let page = ok(router, "Scan", json!({"TableName": TABLE})).await;
    let order = keys_of(&page);
    assert_eq!(
        order.len(),
        ROWS.len(),
        "case \"the unfiltered walk\": one page of it carries every seeded row, got {order:?}"
    );
    order
}

#[tokio::test]
async fn a_filter_answers_the_walks_own_order_restricted_to_what_it_keeps() {
    let router = emulator();
    seed(&router).await;
    let order = walk(&router).await;

    for filter in &FILTERS {
        let expected = restricted(&order, filter);
        assert!(
            !expected.is_empty() && expected.len() < ROWS.len(),
            "case {:?}: the row keeps some of the table and not all of it, got {expected:?}",
            filter.case
        );
        let mut request = json!({"TableName": TABLE});
        with_filter(&mut request, filter);
        let page = ok(&router, "Scan", request).await;
        let answered = keys_of(&page);
        assert_eq!(
            answered, expected,
            "case {:?}: a filter removes rows and reorders none, got {answered:?} against the \
             walk {order:?} restricted to {expected:?}",
            filter.case
        );
        assert_eq!(
            page["Count"].as_u64(),
            Some(expected.len() as u64),
            "case {:?}: Count is what the filter kept, got {page}",
            filter.case
        );
        assert_eq!(
            page["ScannedCount"].as_u64(),
            Some(ROWS.len() as u64),
            "case {:?}: ScannedCount is what the page evaluated, which a filter does not \
             narrow, got {page}",
            filter.case
        );
    }
}

#[tokio::test]
async fn a_limit_bounds_what_a_filtered_scan_evaluates_and_not_what_it_answers() {
    let router = emulator();
    seed(&router).await;
    let order = walk(&router).await;

    for filter in &FILTERS {
        let expected = restricted(&order, filter);
        for limit in LIMITS {
            let case = format!("{:?}, {limit} row(s) evaluated a page", filter.case);
            let mut paged: Vec<String> = Vec::new();
            let mut evaluated: u64 = 0;
            let mut start: Option<Value> = None;
            // Whether some page evaluated rows, answered fewer of them than the `Limit` it
            // was allowed to evaluate, and still reported where it stopped — the page a
            // client must page on from rather than read as the end of the scan.
            let mut answered_less_than_it_read_and_reported_a_token = false;
            for _ in 0..=ROWS.len() {
                let mut request = json!({"TableName": TABLE, "Limit": limit});
                with_filter(&mut request, filter);
                if let Some(key) = start.clone() {
                    request["ExclusiveStartKey"] = key;
                }
                let page = ok(&router, "Scan", request).await;
                let keys = keys_of(&page);
                let read = page["ScannedCount"].as_u64().unwrap_or_default();
                assert!(
                    read <= limit as u64,
                    "case {case}: a Limit bounds the rows one page evaluates, got {page}"
                );
                assert!(
                    keys.len() as u64 <= read,
                    "case {case}: a page answers at most the rows it evaluated, got {page}"
                );
                assert_eq!(
                    page["Count"].as_u64(),
                    Some(keys.len() as u64),
                    "case {case}: Count is what the page answered, got {page}"
                );
                let token = page
                    .get("LastEvaluatedKey")
                    .filter(|key| !key.is_null())
                    .cloned();
                if keys.len() < limit && token.is_some() {
                    answered_less_than_it_read_and_reported_a_token = true;
                }
                evaluated += read;
                paged.extend(keys);
                match token {
                    Some(key) => start = Some(key),
                    None => break,
                }
            }
            assert_eq!(
                paged, expected,
                "case {case}: the pages carry along the filtered walk's own order, got \
                 {paged:?} against {expected:?}"
            );
            assert_eq!(
                evaluated,
                ROWS.len() as u64,
                "case {case}: the pages together evaluate every row of the table exactly \
                 once, got {evaluated}"
            );
            // Read where it is certain: a page allowed to evaluate ONE row that spends it on
            // a row the filter drops answers nothing, and every filter here drops a row.
            if limit == 1 {
                assert!(
                    answered_less_than_it_read_and_reported_a_token,
                    "case {case}: a page that evaluated its Limit and answered none of it \
                     still reports where it stopped, so the client pages on; no page did"
                );
            }
        }
    }
}
