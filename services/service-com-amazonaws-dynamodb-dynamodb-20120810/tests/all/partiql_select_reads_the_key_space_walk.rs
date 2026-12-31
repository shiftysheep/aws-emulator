// SPDX-License-Identifier: CC0-1.0

//! A PartiQL `SELECT` that pins no partition key reads the SAME key space, in the same
//! order, as the `Scan` of that source.
//!
//! "If you don't specify the partition key, the SELECT statement performs a full table scan"
//! — a statement whose `WHERE` clause pins no partition key of its source is served by the
//! very read a `Scan` of that source is, so the two cannot answer one table in two different
//! orders. What that order IS is the layout of the KEY SPACE: "DynamoDB uses the partition
//! key's value as input to an internal hash function. The output value from the hash function
//! determines the partition" (the Developer Guide's "Partitions and data distribution"), so
//! each partition sits where its key value PLACES it and the rows of one partition follow in
//! the order the source holds them — the table's sort-key order, or an index's own key order.
//!
//! Three rules, each read over the class it generalises over rather than over one statement:
//!
//! 1. a statement that walks a whole source answers that source's own walk — the sequence
//!    the `Scan` of the same source answers, position for position — which is a PLACEMENT of
//!    the key values and therefore neither their ascending nor their descending order;
//! 2. a `WHERE` clause on a non-key attribute REMOVES rows from that walk and reorders none,
//!    so a filtered statement answers the walk restricted to the rows it keeps;
//! 3. paging the statement (`Limit` with the `NextToken` it reports) carries along that same
//!    walk, losing and repeating nothing.
//!
//! A statement that DOES pin a partition key reads that one partition, whose rows sit in the
//! source's own key order; that is read here too, as the guard that placing the walk changed
//! nothing about a keyed read.
//!
//! WHERE a given key lands in the walk is the service's own internal placement, which the
//! model does not state (`ExecuteStatementOutput$Items` and `ScanOutput$Items` are plain
//! `ItemList`s) and which no caller can derive, so no assertion here names a key's position:
//! every one is against the walk the `Scan` of the same source answers. The rows span what
//! the rule generalises over — the attribute type the partition key is declared with, whether
//! the source is the table or a secondary index, the clause the statement carries, and the
//! page size it is read with.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, ok, ok_case};

/// The table whose only key is a STRING partition key: one row per partition, so its walk is
/// the order of its partitions and nothing else.
const STRINGS: &str = "PartiqlWalkStringKeys";

/// The same table keyed on a NUMBER, so the rule is read for more than one key type.
const NUMBERS: &str = "PartiqlWalkNumberKeys";

/// The table of several partitions of several rows, with a secondary index whose own key
/// orders its entries differently from the table's.
const ROWS: &str = "PartiqlWalkRows";

/// That table's global secondary index: a key space of its own, over fewer partitions than
/// the table has.
const BY_GROUP: &str = "by-group";

/// The `pk` values [`STRINGS`] holds, written in this order — neither the ascending order of
/// the values nor (as rule 1 reads) the order the walk answers them in.
const STRING_KEYS: [&str; 8] = [
    "mercury", "earth", "pluto", "mars", "saturn", "jupiter", "venus", "neptune",
];

/// The `pk` values [`NUMBERS`] holds, written in an order that is neither their numeric order
/// nor their text order.
const NUMBER_KEYS: [&str; 7] = ["150", "2", "99", "8", "255", "3", "1024"];

/// The `phase` value a row carries, by its position in the seeded order: what rule 2's
/// non-key clause selects, spread so the filter keeps a little over half of each table.
fn phase(position: usize) -> &'static str {
    if position.is_multiple_of(3) {
        "closed"
    } else {
        "open"
    }
}

/// Create the three tables and seed them. The creates are issued together and awaited
/// afterwards, so the suite waits out ONE clock-owed `CREATING` -> `ACTIVE` span rather than
/// one per table.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    for (table, wire) in [(STRINGS, "S"), (NUMBERS, "N")] {
        ok(
            &router,
            "CreateTable",
            json!({
                "TableName": table,
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": wire}],
            }),
        )
        .await;
    }
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": ROWS,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gk", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": BY_GROUP,
                "KeySchema": [{"AttributeName": "gk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    for table in [STRINGS, NUMBERS, ROWS] {
        describe_when_active(&router, "the walked tables", table).await;
    }
    for (position, key) in STRING_KEYS.iter().enumerate() {
        ok(
            &router,
            "PutItem",
            json!({"TableName": STRINGS, "Item": {
                "pk": {"S": key},
                "phase": {"S": phase(position)},
            }}),
        )
        .await;
    }
    for (position, key) in NUMBER_KEYS.iter().enumerate() {
        ok(
            &router,
            "PutItem",
            json!({"TableName": NUMBERS, "Item": {
                "pk": {"N": key},
                "phase": {"S": phase(position)},
            }}),
        )
        .await;
    }
    // Written partition by partition in no particular order, and each partition's rows
    // written sort key DESCENDING, so the store's order is the order of neither write.
    for (position, partition) in ["w1", "w0", "w2"].into_iter().enumerate() {
        for row in [2, 1, 0] {
            ok(
                &router,
                "PutItem",
                json!({"TableName": ROWS, "Item": {
                    "pk": {"S": partition},
                    "sk": {"N": row.to_string()},
                    "gk": {"S": format!("g{}", row % 2)},
                    "phase": {"S": phase(position + usize::try_from(row).unwrap_or(0))},
                }}),
            )
            .await;
        }
    }
    router
}

/// What identifies one reported row of `table`: the partition key alone where that is the
/// whole key, and the `pk`/`sk` pair where the table declares both.
fn row_id(item: &Value) -> String {
    let pk = item["pk"]["S"]
        .as_str()
        .or_else(|| item["pk"]["N"].as_str())
        .unwrap_or("<no pk>");
    match item["sk"]["N"].as_str() {
        Some(sk) => format!("{pk}/{sk}"),
        None => pk.to_string(),
    }
}

/// The rows a page reports, in the order it reported them.
fn rows_of(page: &Value) -> Vec<String> {
    page.get("Items")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(row_id).collect())
        .unwrap_or_default()
}

/// The walk the `Scan` of one source answers, which is what every statement below is read
/// against.
async fn scanned(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    index: Option<&str>,
) -> Vec<String> {
    let mut request = json!({"TableName": table});
    if let Some(index) = index {
        request["IndexName"] = json!(index);
    }
    rows_of(&ok_case(router, case, "Scan", request).await)
}

/// The rows one statement answers, in the order it answered them.
async fn selected(router: &MultiServiceRouter, case: &str, statement: &str) -> Vec<String> {
    rows_of(&ok_case(router, case, "ExecuteStatement", json!({"Statement": statement})).await)
}

/// One source the walk is read over: the statement's `FROM` target, the `Scan` the same
/// source is read with, and the key values whose own order rule 1 is read against.
struct Source {
    case: &'static str,
    table: &'static str,
    index: Option<&'static str>,
    from: String,
    /// Whether this source's reported rows have an order of their OWN — the key values
    /// sorted — that the walk can be shown not to be.
    value_ordered: bool,
}

/// Every source read below: the two single-key tables (one key type each), the table of
/// several rows per partition, and the secondary index whose entries are a key space of
/// their own.
fn sources() -> Vec<Source> {
    vec![
        Source {
            case: "a table keyed on a string",
            table: STRINGS,
            index: None,
            from: format!("\"{STRINGS}\""),
            value_ordered: true,
        },
        Source {
            case: "a table keyed on a number",
            table: NUMBERS,
            index: None,
            from: format!("\"{NUMBERS}\""),
            value_ordered: true,
        },
        Source {
            case: "a table of several rows per partition",
            table: ROWS,
            index: None,
            from: format!("\"{ROWS}\""),
            value_ordered: false,
        },
        Source {
            case: "a secondary index of that table",
            table: ROWS,
            index: Some(BY_GROUP),
            from: format!("\"{ROWS}\".\"{BY_GROUP}\""),
            value_ordered: false,
        },
    ]
}

#[tokio::test]
async fn a_statement_that_walks_a_whole_source_answers_that_sources_own_walk() {
    let router = seeded().await;

    for source in sources() {
        let walked = scanned(&router, source.case, source.table, source.index).await;
        let stated = selected(
            &router,
            source.case,
            &format!("SELECT * FROM {}", source.from),
        )
        .await;
        assert_eq!(
            stated, walked,
            "case {:?}: the statement answers the walk the Scan of the same source answers, \
             got {stated:?} against {walked:?}",
            source.case
        );
        // The walk loses and repeats nothing, whichever surface reads it.
        let mut once = stated.clone();
        once.sort();
        once.dedup();
        assert_eq!(
            once.len(),
            stated.len(),
            "case {:?}: the walk carries each row exactly once, got {stated:?}",
            source.case
        );
        // Asked for again, the same sequence: the walk is a function of the keys the source
        // holds and of nothing else.
        let again = selected(
            &router,
            source.case,
            &format!("SELECT * FROM {}", source.from),
        )
        .await;
        assert_eq!(
            again, stated,
            "case {:?}: the statement answers the same order every time, got {again:?} against \
             {stated:?}",
            source.case
        );
        if source.value_ordered {
            // Rule 1: the walk is a PLACEMENT of the key values, so it is neither their
            // ascending nor their descending order.
            let mut ascending = stated.clone();
            ascending.sort_by(|left, right| match (left.parse::<f64>(), right.parse::<f64>()) {
                (Ok(left), Ok(right)) => left.total_cmp(&right),
                _ => left.cmp(right),
            });
            let descending: Vec<String> = ascending.iter().rev().cloned().collect();
            assert_ne!(
                stated, ascending,
                "case {:?}: the walk is the key space's layout and not the ascending order of \
                 the key values, got {stated:?}",
                source.case
            );
            assert_ne!(
                stated, descending,
                "case {:?}: the walk is the key space's layout and not the descending order of \
                 the key values, got {stated:?}",
                source.case
            );
        }
    }
}

/// The rows of one source whose `phase` is `"open"` — computed from the seeds above by the
/// predicate this suite wrote them with, not from any response.
fn open_rows(source: &Source) -> Vec<String> {
    if source.table == STRINGS {
        return STRING_KEYS
            .iter()
            .enumerate()
            .filter(|(position, _)| phase(*position) == "open")
            .map(|(_, key)| (*key).to_string())
            .collect();
    }
    if source.table == NUMBERS {
        return NUMBER_KEYS
            .iter()
            .enumerate()
            .filter(|(position, _)| phase(*position) == "open")
            .map(|(_, key)| (*key).to_string())
            .collect();
    }
    let mut open: Vec<String> = Vec::new();
    for (position, partition) in ["w1", "w0", "w2"].into_iter().enumerate() {
        for row in 0..3usize {
            if phase(position + row) == "open" {
                open.push(format!("{partition}/{row}"));
            }
        }
    }
    open
}

#[tokio::test]
async fn a_clause_on_a_non_key_attribute_removes_rows_from_the_walk_and_reorders_none() {
    let router = seeded().await;

    // Rows: each source, read through a clause that keeps some of its rows and through one
    // that keeps none, since a filter that matches nothing still states the same rule.
    for source in sources() {
        let open = open_rows(&source);
        for (clause, kept) in [("'open'", true), ("'nowhere'", false)] {
            let case = format!("{} filtered on phase = {clause}", source.case);
            let walked = scanned(&router, &case, source.table, source.index).await;
            let statement = format!("SELECT * FROM {} WHERE phase = {clause}", source.from);
            let stated = selected(&router, &case, &statement).await;
            let expected: Vec<String> = match kept {
                true => walked
                    .iter()
                    .filter(|row| open.iter().any(|kept| kept.as_str() == row.as_str()))
                    .cloned()
                    .collect(),
                false => Vec::new(),
            };
            assert!(
                !kept || !expected.is_empty(),
                "case {case:?}: the seeds must leave the clause something to keep, got the walk \
                 {walked:?} against {open:?}"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: the clause removes rows from the walk and reorders none, got \
                 {stated:?} against {expected:?} of the walk {walked:?}"
            );
        }
    }
}

#[tokio::test]
async fn paging_a_statement_carries_along_the_walk() {
    let router = seeded().await;

    for source in sources() {
        let walked = scanned(&router, source.case, source.table, source.index).await;
        // Rows: the page size the caller asks for, from one row at a time up to more than
        // the source holds.
        for limit in [1usize, 2, 4, walked.len() + 1] {
            let case = format!("{}, {limit} row(s) a page", source.case);
            let statement = format!("SELECT * FROM {}", source.from);
            let mut paged: Vec<String> = Vec::new();
            let mut token: Option<Value> = None;
            for _ in 0..=walked.len() {
                let mut request = json!({"Statement": statement, "Limit": limit});
                if let Some(next) = token.clone() {
                    request["NextToken"] = next;
                }
                let page = ok_case(&router, &case, "ExecuteStatement", request).await;
                let rows = rows_of(&page);
                assert!(
                    rows.len() <= limit,
                    "case {case}: a page holds at most the Limit the statement asked for, got \
                     {page}"
                );
                paged.extend(rows);
                match page.get("NextToken").filter(|next| !next.is_null()) {
                    Some(next) => token = Some(next.clone()),
                    None => break,
                }
            }
            assert_eq!(
                paged, walked,
                "case {case}: the pages carry along the source's own walk, got {paged:?} \
                 against {walked:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_statement_that_pins_a_partition_key_still_reads_that_partitions_own_order() {
    let router = seeded().await;

    // A keyed statement reads ONE partition of the source, whose rows sit in that source's
    // own key order — the sort key's — which placing the walk leaves untouched.
    for partition in ["w0", "w1", "w2"] {
        let case = format!("the rows of partition {partition:?}");
        let stated = selected(
            &router,
            &case,
            &format!("SELECT * FROM \"{ROWS}\" WHERE pk = '{partition}'"),
        )
        .await;
        let expected: Vec<String> = (0..3).map(|row| format!("{partition}/{row}")).collect();
        assert_eq!(
            stated, expected,
            "case {case}: a keyed statement reads that partition in sort key order, got \
             {stated:?} against {expected:?}"
        );
        // And the same rows, in the same order, through the `Query` of that partition.
        let (status, queried) = call(
            &router,
            "Query",
            json!({
                "TableName": ROWS,
                "KeyConditionExpression": "pk = :pk",
                "ExpressionAttributeValues": {":pk": {"S": partition}},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected Query to answer HTTP 200, got {status} with {queried}"
        );
        assert_eq!(
            rows_of(&queried),
            expected,
            "case {case}: the statement and the Query of one partition agree, got {queried}"
        );
    }
}
