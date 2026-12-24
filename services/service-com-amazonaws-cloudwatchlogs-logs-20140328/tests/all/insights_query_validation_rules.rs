// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rules `StartQuery` judges a submitted CloudWatch Logs Insights QL
//! query string by BEYOND its tokens: how many arguments a call may be given, which values an
//! argument may carry, and where a command may stand in the pipeline.
//!
//! RULE: a query string is compiled before a query id is minted, so a query the language does
//! not define is refused synchronously with HTTP 400 `MalformedQueryException` and leaves no
//! query behind — and a query the language DOES define is accepted, whatever the data it would
//! read. The rules under test, each stated one level above the request that shows it:
//!
//! * a function is called with the number of arguments its signature is written over, and an
//!   argument that carries a VALUE out of its documented range (a percentile's rank, a row
//!   bound's count, a bucket's period) is no argument of the call;
//! * a command stands where the commands before it leave it something to read, and how many
//!   times the language admits it;
//! * a command's operand has the shape its grammar writes (every item of a list present, both
//!   operands of a comparison written, a field for every `as` clause, a regular expression that
//!   names the fields it extracts, no more log group prefixes than one selection may name).
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so an answer a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what each rule generalises over rather than the one request an issue cites:
//! which function is called and in which direction its count is wrong, which bound a value
//! stands outside (each published bound, the value at it and one past it), which command is out
//! of place and where in the pipeline it stands, and which shape an operand is short of. Each
//! table carries the queries the rule does NOT refuse beside the ones it does, so a change that
//! refuses everything fails as loudly as one that refuses nothing.

use serde_json::{json, Value};

use crate::harness::{now_ms, Logs};

/// The operations under test, and the read a refused start is proved to have created nothing
/// through.
const START: &str = "StartQuery";
const DESCRIBE: &str = "DescribeQueries";

/// The status and the modelled code a query that does not compile is refused under
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
/// errorKind client, httpError 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const MALFORMED: &str = "MalformedQueryException";

/// The log group every row queries.
const GROUP: &str = "/query-validation/rules";

/// Create the group and answer the window a query of it is asked over, in the epoch SECONDS
/// `StartQuery`'s range is specified in.
async fn group(logs: &Logs) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let now_secs = now_ms() / 1_000 + 1;
    (now_secs - 60 * 60, now_secs)
}

/// One `StartQuery` over that group, answering its status and body.
async fn start(logs: &Logs, window: (i64, i64), query_string: &str) -> (u16, Value) {
    logs.call(
        START,
        &json!({
            "logGroupName": GROUP,
            "startTime": window.0,
            "endTime": window.1,
            "queryString": query_string,
        }),
    )
    .await
}

/// Assert that `query_string` is refused as a malformed query and mints nothing.
async fn refused(logs: &Logs, case: &str, window: (i64, i64), query_string: &str) {
    let (status, body) = start(logs, window, query_string).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} for {query_string:?}, got {status} with \
         {body}"
    );
    let code = crate::harness::error_code(&body);
    assert_eq!(
        code, MALFORMED,
        "case {case:?}: expected {MALFORMED} for {query_string:?}, got {code} with {body}"
    );
    assert!(
        body.get("queryId").is_none(),
        "case {case:?}: a refused query mints no queryId, got {body}"
    );
    assert!(
        !body["queryCompileError"]["message"]
            .as_str()
            .unwrap_or_default()
            .is_empty(),
        "case {case:?}: the compile error says what is wrong, got {body}"
    );
}

/// Assert that `query_string` compiles and is answered with a query id.
async fn accepted(logs: &Logs, case: &str, window: (i64, i64), query_string: &str) {
    let (status, body) = start(logs, window, query_string).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {query_string:?} to compile, got {status} with {body}"
    );
    assert!(
        body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: an accepted start answers a queryId, got {body}"
    );
}

/// RULE: a function is called with the number of arguments its signature is written over, in
/// either direction — for the AGGREGATIONS a `stats` command folds as much as for any other
/// function the language defines.
#[tokio::test]
async fn an_aggregation_called_outside_its_argument_count_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query the language does not accept). The signatures come from the
    // aggregation-functions list of the CloudWatch Logs Insights query syntax `StartQuery`
    // refers to: `count_distinct(fieldName)`, `sum(NumericFieldName)`, `avg`, `min`, `max` and
    // `stddev(NumericFieldName)` are each written over ONE field, and `pct(fieldName, value)`
    // over the field and the rank.
    let refusals: [(&str, &str); 10] = [
        ("a distinct count given none", "stats count_distinct() as n"),
        ("a distinct count given two fields", "stats count_distinct(a, b) as n"),
        ("the same aggregation under another spelling", "stats dc(a, b) as n"),
        ("a sum given two fields", "stats sum(a, b) as total"),
        ("a mean given two fields", "stats avg(a, b) as m"),
        ("a spread given a second argument", "stats stddev(bytes, 2) as spread"),
        ("a least given two fields", "stats min(a, b) as least"),
        ("a greatest given none", "stats max() as most"),
        ("a percentile given no rank", "stats pct(ms) as p"),
        ("a percentile given a third argument", "stats pct(ms, 95, 1) as p"),
    ];
    for (case, query_string) in refusals {
        refused(&logs, case, window, query_string).await;
    }

    // What the rule does NOT refuse: each of those aggregations written over the operands its
    // signature names — including the count, which folds the record itself and may be written
    // over none.
    let accepts: [(&str, &str); 7] = [
        ("a count of the records", "stats count(*) as n"),
        ("a count written over no operand", "stats count() as n"),
        ("a count of a field", "stats count(a) as n"),
        ("a distinct count of one field", "stats count_distinct(a) as n"),
        ("a spread of one field", "stats stddev(bytes) as spread"),
        ("a percentile at a rank", "stats pct(ms, 95) as p"),
        ("the same percentile under its other spelling", "stats percentile(ms, 95) as p"),
    ];
    for (case, query_string) in accepts {
        accepted(&logs, case, window, query_string).await;
    }
}

/// RULE: an argument that carries a VALUE out of the range its documentation gives it is no
/// argument of the call, so the query does not compile — at each published bound the value is
/// admitted and one past it is refused.
#[tokio::test]
async fn an_argument_outside_its_documented_range_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // A percentile's rank is a PERCENT (`pct(fieldName, value)`), so 0 and 100 are the bounds:
    // (case, the rank the call names, whether the query compiles).
    let ranks: [(&str, &str, bool); 8] = [
        ("the least rank", "0", true),
        ("just inside the least rank", "1", true),
        ("the middle", "50", true),
        ("a fractional rank", "99.9", true),
        ("the greatest rank", "100", true),
        ("one past the greatest rank", "101", false),
        ("far past the greatest rank", "1000", false),
        ("a rank below the least", "-1", false),
    ];
    for (case, rank, compiles) in ranks {
        let query_string = format!("stats pct(ms, {rank}) as at");
        if compiles {
            accepted(&logs, case, window, &query_string).await;
        } else {
            refused(&logs, case, window, &query_string).await;
        }
    }

    // A row bound counts log events, at most as many as one query returns ("The maximum number
    // of log events to return from the query. The maximum limit is 100,000",
    // `StartQuery$limit`): (case, the count the command names, whether the query compiles).
    let counts: [(&str, &str, bool); 7] = [
        ("one event", "1", true),
        ("a round count", "500", true),
        ("the greatest count", "100000", true),
        ("one past the greatest count", "100001", false),
        ("far past the greatest count", "1000000", false),
        ("no event at all", "0", false),
        ("a count that is no number", "many", false),
    ];
    for (case, count, compiles) in counts {
        let query_string = format!("fields @message | limit {count}");
        if compiles {
            accepted(&logs, case, window, &query_string).await;
        } else {
            refused(&logs, case, window, &query_string).await;
        }
    }

    // A bucket's PERIOD is a number and, written against it, the unit that number counts:
    // (case, the period the bucket names, whether the query compiles).
    let periods: [(&str, &str, bool); 9] = [
        ("a span in seconds", "10s", true),
        ("the same span spelled out", "10seconds", true),
        ("a span in minutes", "5m", true),
        ("a span in hours", "1h", true),
        ("a span in milliseconds", "500ms", true),
        ("a number with no unit at all", "5", false),
        ("a number separated from its unit", "5 m", false),
        ("a unit that is no span of time", "5x", false),
        ("a unit with no number", "m", false),
    ];
    for (case, period, compiles) in periods {
        let query_string = format!("stats count(*) as n by bin({period})");
        if compiles {
            accepted(&logs, case, window, &query_string).await;
        } else {
            refused(&logs, case, window, &query_string).await;
        }
    }
}

/// RULE: a command stands where the commands before it leave it something to read, and no more
/// often than the language admits it.
#[tokio::test]
async fn a_command_standing_where_the_pipeline_admits_none_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query the pipeline does not admit)
    let refusals: [(&str, String); 9] = [
        (
            "a deduplication followed by a projection",
            "dedup svc | fields svc".to_string(),
        ),
        (
            "a deduplication followed by an aggregation",
            "fields svc | dedup svc | stats count(*) as n".to_string(),
        ),
        (
            "a comparison with no clustering before it",
            "fields @message | diff".to_string(),
        ),
        (
            "a comparison whose clustering is in no stage of the pipeline",
            "fields @message | sort @timestamp desc | diff".to_string(),
        ),
        (
            "an ordering ahead of the last aggregation",
            "stats sum(amount) as total by region | sort total asc | stats max(total) as top by \
             region"
                .to_string(),
        ),
        (
            "a row bound ahead of the last aggregation",
            "fields @message | limit 10 | stats count(*) as n".to_string(),
        ),
        (
            // One aggregation past the bound the query syntax holds a query to.
            "an eleventh aggregation",
            (0..11)
                .map(|index| format!("stats count(*) as n{index}"))
                .collect::<Vec<String>>()
                .join(" | "),
        ),
        (
            "an eleventh aggregation reached through other commands",
            format!(
                "fields @message | {}",
                (0..11)
                    .map(|index| format!("stats count(*) as n{index}"))
                    .collect::<Vec<String>>()
                    .join(" | ")
            ),
        ),
        (
            "an eleventh aggregation with an ordering after it",
            format!(
                "{} | sort n10 asc",
                (0..11)
                    .map(|index| format!("stats count(*) as n{index}"))
                    .collect::<Vec<String>>()
                    .join(" | ")
            ),
        ),
    ];
    for (case, query_string) in &refusals {
        refused(&logs, case, window, query_string).await;
    }

    // What the rule does NOT refuse: the same commands where the pipeline does admit them.
    let accepts: [(&str, String); 7] = [
        (
            "a deduplication followed by a row bound",
            "fields svc | dedup svc | limit 5".to_string(),
        ),
        (
            "a deduplication at the end of the pipeline",
            "fields svc | sort svc asc | dedup svc".to_string(),
        ),
        (
            "a comparison after the clustering it reads",
            "pattern @message | diff".to_string(),
        ),
        (
            "a comparison after that clustering and another stage",
            "pattern @message | diff | sort @pattern asc".to_string(),
        ),
        (
            "an ordering after the last aggregation",
            "stats sum(amount) as total by region | sort total asc".to_string(),
        ),
        (
            "the tenth aggregation",
            (0..10)
                .map(|index| format!("stats count(*) as n{index}"))
                .collect::<Vec<String>>()
                .join(" | "),
        ),
        (
            "an aggregation ordered and bounded after it",
            "stats count(*) as n by svc | sort n desc | limit 5".to_string(),
        ),
    ];
    for (case, query_string) in &accepts {
        accepted(&logs, case, window, query_string).await;
    }

    // Nothing of a refused query is left behind, so the group's report lists none of them.
    let page = logs.ok(DESCRIBE, &json!({"logGroupName": GROUP})).await;
    let reported: Vec<String> = page["queries"]
        .as_array()
        .unwrap_or_else(|| panic!("DescribeQueries reports a queries list, got {page}"))
        .iter()
        .map(|query| query["queryString"].as_str().unwrap_or_default().to_string())
        .collect();
    for (case, query_string) in &refusals {
        assert!(
            !reported.contains(query_string),
            "case {case:?}: a refused query is not reported, got {reported:?}"
        );
    }
}

/// RULE: a command's operand has the shape its grammar writes it in — every item of a list
/// present, both operands of a comparison written, a field for every clause that names one, a
/// regular expression that names the fields it extracts, and no more log group prefixes than
/// one selection may name.
#[tokio::test]
async fn an_operand_that_is_not_the_shape_the_grammar_writes_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query whose operand is short of its shape)
    let refusals: [(&str, &str); 12] = [
        ("a projection ending in a separator", "fields a,"),
        ("a projection ending in a separator and blanks", "fields a, "),
        ("a projection opening with a separator", "fields , a"),
        ("two separators running", "fields a,, b"),
        ("an ordering ending in a separator", "fields a, b | sort a,"),
        ("a deduplication ending in a separator", "fields a, b | dedup a,"),
        ("a comparison with no right operand", "filter a ="),
        ("a comparison written against its field", "filter a="),
        ("an ordering comparison with no right operand", "filter a >="),
        ("a match with no pattern", "filter @message like"),
        ("a clause that names no field", "fields a as"),
        (
            "a parse whose expression names no field",
            r"parse @message /(\d+)/",
        ),
    ];
    for (case, query_string) in refusals {
        refused(&logs, case, window, query_string).await;
    }

    // What the rule does NOT refuse: the same operands written out.
    let accepts: [(&str, &str); 8] = [
        ("a projection of one field", "fields a"),
        ("a projection of two fields", "fields a, b"),
        ("a call whose arguments carry a separator", "fields coalesce(a, b) as c"),
        ("a comparison over two operands", "filter a = 1"),
        ("a match against a pattern", "filter @message like /ERROR/"),
        ("a clause that names its field", "fields a as b"),
        (
            "a parse whose expression names the field it extracts",
            r"parse @message /(?<code>\d+)/",
        ),
        (
            "a parse whose glob names the fields it extracts",
            r#"parse @message "* *" as left, right"#,
        ),
    ];
    for (case, query_string) in accepts {
        accepted(&logs, case, window, query_string).await;
    }
}

/// RULE: a `SOURCE` command selects log groups by at most as many name prefixes as one
/// selection may name, so a selection naming one past that bound compiles no query.
#[tokio::test]
async fn a_source_selection_past_the_prefix_bound_compiles_no_query() {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let now_secs = now_ms() / 1_000 + 1;
    let window = (now_secs - 60 * 60, now_secs);

    // A query selecting its own log groups carries no log-group parameter, so each row is the
    // whole query: (case, how many prefixes the selection names, whether it compiles).
    let cases: [(&str, usize, bool); 6] = [
        ("one prefix", 1, true),
        ("two prefixes", 2, true),
        ("the greatest number of prefixes", 5, true),
        ("one prefix past the bound", 6, false),
        ("far past the bound", 10, false),
        ("twice the bound", 11, false),
    ];
    for (case, prefixes, compiles) in cases {
        let listed: Vec<String> = (0..prefixes)
            .map(|index| format!("\"/query-validation/p{index}\""))
            .collect();
        let query_string = format!(
            "SOURCE logGroups(namePrefix: [{}]) | stats count(*) as hits",
            listed.join(", ")
        );
        let (status, body) = logs
            .call(
                START,
                &json!({
                    "startTime": window.0,
                    "endTime": window.1,
                    "queryString": query_string,
                }),
            )
            .await;
        if compiles {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {query_string:?} to compile, got {status} with {body}"
            );
            assert!(
                body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
                "case {case:?}: an accepted start answers a queryId, got {body}"
            );
        } else {
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {case:?}: expected HTTP {REFUSAL_STATUS} for {query_string:?}, got {status} \
                 with {body}"
            );
            let code = crate::harness::error_code(&body);
            assert_eq!(
                code, MALFORMED,
                "case {case:?}: expected {MALFORMED}, got {code} with {body}"
            );
            assert!(
                body.get("queryId").is_none(),
                "case {case:?}: a refused query mints no queryId, got {body}"
            );
            // The sentence is the COMPILE FAILURE of that selection: that the compilation
            // failed, and the bound it broke stated over the selector key the prefixes are
            // named under — fixed text naming the limit, and nothing of the submitted
            // prefixes.
            let said = body["message"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"));
            let sentence =
                crate::harness::without_sdk_envelope(case, said, REFUSAL_STATUS, MALFORMED);
            assert_eq!(
                sentence, PREFIX_CAP_REFUSAL,
                "case {case:?}: expected the selection's compile failure, got {sentence:?}"
            );
        }
    }
}

/// The sentence a `SOURCE` command naming more log-group name prefixes than one selection may is
/// refused with: the prefix every compile failure of this service opens with, then that the
/// compilation failed and the bound it broke. Spelled out here rather than read from the crate, so
/// the wording itself is what the rows pin.
const PREFIX_CAP_REFUSAL: &str =
    "Compile Error - Compilation Failed: Only up to 5 namePrefixes are allowed";
