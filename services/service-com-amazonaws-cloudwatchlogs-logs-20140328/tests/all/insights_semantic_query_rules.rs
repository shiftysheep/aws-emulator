// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rules `StartQuery` judges the MEANING of a CloudWatch Logs Insights
//! QL query by, beyond the commands and the counts its text is made of.
//!
//! RULE: a query string is compiled before a query id is minted, so a query whose text parses but
//! whose expressions the language does not define is refused synchronously with HTTP 400
//! `MalformedQueryException` and leaves no query behind. The rules under test, each stated one
//! level above the request that shows it:
//!
//! * a command whose operand is a FIELD takes a field reference there, so a key of an order is a
//!   field name and never a call;
//! * every function is written as a CALL — the name and, right after it, the brackets its
//!   operands stand between;
//! * each operand carries the TYPE its function computes over at that position, so a literal of
//!   another type is no operand of the call;
//! * a period is a number and the unit it counts, counting no more of that unit than the unit
//!   counts;
//! * a `SOURCE` command's log-group selector selects by the properties it names a key for;
//! * an `unnest` command walks the ONE list field it names.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so an answer a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what each rule generalises over rather than the one request an issue cites:
//! which function the fault is written in, which unit a period counts and whether its count is at
//! the unit's cap or past it, which key a selector names, and where in the pipeline the offending
//! stage stands. Each table carries the queries the rule does NOT refuse beside the ones it does,
//! so a change that refuses everything fails as loudly as one that refuses nothing.

use serde_json::{json, Value};

use crate::harness::{compiled_offset, compiled_place, compiled_query, now_ms, Logs};

/// The operation under test.
const START: &str = "StartQuery";

/// The status and the modelled code a query that does not compile is refused under
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
/// errorKind client, httpError 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const MALFORMED: &str = "MalformedQueryException";

/// The log group the rows query.
const GROUP: &str = "/insights-semantic/rules";

/// Create that group and answer the window a query of it is asked over, in the epoch SECONDS
/// `StartQuery`'s range is specified in.
async fn group(logs: &Logs) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let now_secs = now_ms() / 1_000 + 1;
    (now_secs - 60 * 60, now_secs)
}

/// One `StartQuery` naming the group as a PARAMETER, answering its status and body.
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

/// One `StartQuery` whose query selects its OWN log groups, so no parameter names them.
async fn start_own_source(logs: &Logs, window: (i64, i64), query_string: &str) -> (u16, Value) {
    logs.call(
        START,
        &json!({
            "startTime": window.0,
            "endTime": window.1,
            "queryString": query_string,
        }),
    )
    .await
}

/// Assert that `query_string` is refused as a malformed query, mints nothing and says `expected`
/// — the sentence of the refusal, with the SDK envelope this service closes every refusal with
/// stripped off.
async fn refused(
    case: &str,
    (status, body): (u16, Value),
    query_string: &str,
    expected: &str,
) {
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
    let said = body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"))
        .to_string();
    let sentence = crate::harness::without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED);
    assert_eq!(
        sentence, expected,
        "case {case:?}: expected the compiler's diagnostic for {query_string:?}, got {sentence:?}"
    );
    assert!(
        !body["queryCompileError"]["message"]
            .as_str()
            .unwrap_or_default()
            .is_empty(),
        "case {case:?}: the compile error says what is wrong, got {body}"
    );
}

/// Assert that `query_string` is refused as a malformed query, mints nothing and says a sentence
/// OPENING with `opening` — for a fault whose whole sentence closes with text the row does not
/// pin.
async fn refused_opening(
    case: &str,
    (status, body): (u16, Value),
    query_string: &str,
    opening: &str,
) {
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
    let said = body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"))
        .to_string();
    let sentence = crate::harness::without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED);
    assert!(
        sentence.starts_with(opening),
        "case {case:?}: expected a diagnostic opening {opening:?} for {query_string:?}, got \
         {sentence:?}"
    );
}

/// Assert that `query_string` compiles and is answered with a query id.
fn accepted(case: &str, (status, body): (u16, Value), query_string: &str) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected {query_string:?} to compile, got {status} with {body}"
    );
    assert!(
        body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: an accepted start answers a queryId, got {body}"
    );
}

/// The diagnostic the compiler states for the symbol it stopped on: the symbol and its place in
/// the text that was COMPILED, which for a request naming its log groups as parameters opens with
/// the clause they stand for.
fn stopped_on(window: (i64, i64), query_string: &str, symbol: &str, at: usize) -> String {
    let compiled = compiled_query(&[GROUP], window.0, window.1, query_string);
    let offset = compiled_offset(&[GROUP], window.0, window.1, query_string) + at;
    let (line, position) = compiled_place(&compiled, offset);
    format!("unexpected symbol found {symbol} at line {line} and position {position}")
}

/// RULE: a command whose operand is a FIELD takes a reference to one there, so a key a `sort`
/// command orders by is a field name — the grammar reads that name and then the next key or the
/// order to sort it in, and the bracket opening a call's operands is none of those.
#[tokio::test]
async fn a_call_where_a_sort_key_is_required_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query, the function whose call stands where a key was required) — the fault
    // written with several of the language's functions, with and without an order keyword after
    // it, in the first stage of a pipeline and in a later one.
    let refusals: [(&str, &str, &str); 5] = [
        ("an absolute value as the key", "fields n | sort abs(n) desc", "abs"),
        ("the same key with no order", "fields n | sort abs(n)", "abs"),
        ("a rounding as the key", "fields n | sort floor(n) asc", "floor"),
        (
            "a string length as the key",
            "fields @message | sort strlen(@message) desc",
            "strlen",
        ),
        (
            "a call among several keys",
            "fields a, b | sort a asc, lower(b) desc",
            "lower",
        ),
    ];
    for (case, query_string, function) in refusals {
        // The parse stops at the bracket that opens the call's operands.
        let at = query_string
            .find(&format!("{function}("))
            .unwrap_or_else(|| panic!("case {case:?}: the row's query calls {function}"))
            + function.len();
        let expected = stopped_on(window, query_string, "(", at);
        let answer = start(&logs, window, query_string).await;
        refused(case, answer, query_string, &expected).await;
    }

    // (case, the query the rule does NOT refuse): the same orders written over field names,
    // including a field the pipeline itself defined and the system fields.
    let accepted_rows: [(&str, &str); 4] = [
        ("a field as the key", "fields n | sort n desc"),
        ("a system field as the key", "fields @message | sort @timestamp asc"),
        (
            "a field the pipeline defined as the key",
            "stats count(*) as hits by svc | sort hits desc",
        ),
        ("several field keys", "fields a, b | sort a asc, b desc"),
    ];
    for (case, query_string) in accepted_rows {
        accepted(case, start(&logs, window, query_string).await, query_string);
    }
}

/// RULE: every function of the query language is written as a CALL — the name and, right after
/// it, the brackets its operands stand between — so a name the language defines a function for,
/// written with an operand beside it instead, is no expression the grammar writes.
#[tokio::test]
async fn a_function_name_without_its_brackets_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query, the operand the parse stopped on) — the fault written with an
    // aggregation, with the selections a `stats` command computes beside them, and with scalar
    // functions, in a projection as well as in a filter.
    let refusals: [(&str, &str, &str); 5] = [
        ("a selection by event time", "stats latest amt by host", "amt"),
        ("the selection beside it", "stats earliest amt", "amt"),
        ("an aggregation", "stats sum amt by host", "amt"),
        ("an arithmetic function in a projection", "fields abs n as a", "n"),
        ("a string function in a filter", "filter strlen note > 1", "note"),
    ];
    for (case, query_string, operand) in refusals {
        let at = query_string
            .find(operand)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query writes {operand:?}"));
        let expected = stopped_on(window, query_string, operand, at);
        let answer = start(&logs, window, query_string).await;
        refused(case, answer, query_string, &expected).await;
    }

    // (case, the query the rule does NOT refuse): the same functions CALLED, and a field named
    // like a function standing where nothing says it was meant as a call.
    let accepted_rows: [(&str, &str); 5] = [
        ("the selection called", "stats latest(amt) as newest by host"),
        ("the aggregation called", "stats sum(amt) as total by host"),
        ("an arithmetic call", "fields abs(n) as a"),
        ("a field named like a function, read on its own", "fields latest"),
        ("the same field as a sort key", "fields latest | sort latest desc"),
    ];
    for (case, query_string) in accepted_rows {
        accepted(case, start(&logs, window, query_string).await, query_string);
    }
}

/// RULE: each operand of a call carries the TYPE its function computes over at that position — an
/// arithmetic function over numbers, a string function over text — so a literal of another type
/// is no operand of the call.
#[tokio::test]
async fn a_literal_of_another_type_than_the_call_takes_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query, the command the compiler counted the operands in) — a string literal
    // where a number is computed over and a number where a string is, in the first operand and in
    // a later one, for the functions written over a LIST of operands as well as for the fixed
    // signatures, and in a later stage of a pipeline as well as in the first.
    let refusals: [(&str, &str, &str); 7] = [
        (
            "a string beside a numeric field in a row-wise greatest",
            "fields greatest(low, 'a') as top",
            "fields greatest(low, 'a') as top",
        ),
        (
            "the same fault in the least of the row",
            "fields least('a', low) as bottom",
            "fields least('a', low) as bottom",
        ),
        (
            "a string among the operands of a row-wise greatest",
            "fields greatest(2, 'a', 3) as top",
            "fields greatest(2, 'a', 3) as top",
        ),
        (
            "a number where a search value is looked for",
            "fields strcontains(label, 5) as hit",
            "fields strcontains(label, 5) as hit",
        ),
        (
            "a number where a string is measured",
            "fields strlen(2) as n",
            "fields strlen(2) as n",
        ),
        (
            "a number where a replacement is written",
            "fields replace(note, 'a', 2) as r",
            "fields replace(note, 'a', 2) as r",
        ),
        (
            "the same fault in a later stage",
            "fields note | fields upper(7) as u",
            "fields upper(7) as u",
        ),
    ];
    for (case, query_string, command) in refusals {
        let at = query_string
            .find(command)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query writes {command:?}"));
        let start_char_offset =
            compiled_offset(&[GROUP], window.0, window.1, query_string) + at;
        let expected = format!(
            "Type Mismatch ([{start_char_offset},{}])",
            start_char_offset + command.chars().count() - 1
        );
        let answer = start(&logs, window, query_string).await;
        refused(case, answer, query_string, &expected).await;
    }

    // (case, the query the rule does NOT refuse): a literal of the type the function computes
    // over, a FIELD wherever one stands (whatever a record holds there is a question about the
    // log events), a nested call, and the operand `strcontains` takes of no one type.
    let accepted_rows: [(&str, &str); 7] = [
        ("numbers in a row-wise greatest", "fields greatest(low, 2, 3.5) as top"),
        ("a negative number", "fields abs(-2) as a"),
        ("fields alone", "fields greatest(low, high) as top"),
        ("strings where strings are read", "fields strcontains(label, 'a') as hit"),
        (
            "the third operand of that call, which is of no one type",
            "fields strcontains(label, 'a', 1) as hit",
        ),
        ("a nested call", "fields strlen(concat(a, b)) as n"),
        ("a number where an index is counted", "fields substr(note, 0, 2) as s"),
    ];
    for (case, query_string) in accepted_rows {
        accepted(case, start(&logs, window, query_string).await, query_string);
    }
}

/// RULE: a period is a number and the unit that number counts, and each unit counts a span inside
/// the next larger one — so a count past what its unit counts names a span the next unit up
/// expresses, and the call is written over no period at all.
#[tokio::test]
async fn a_period_counting_more_than_its_unit_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (the unit as a period writes it, the greatest count that unit counts, the unit that count
    // stands for one of) — the units a period of this query language is written in, each counting
    // a span inside the next larger one: a thousand milliseconds are a second, sixty seconds a
    // minute, sixty minutes an hour, twenty-four hours a day and seven days a week.
    let caps: [(&str, u32, &str); 5] = [
        ("ms", 1_000, "s"),
        ("s", 60, "m"),
        ("m", 60, "h"),
        ("h", 24, "d"),
        ("d", 7, "w"),
    ];
    for (unit, cap, larger) in caps {
        // AT the cap, which the unit counts.
        let at_the_cap = format!("fields datefloor(@timestamp, {cap}{unit}) as floored");
        accepted(
            &format!("the greatest count {unit} counts"),
            start(&logs, window, &at_the_cap).await,
            &at_the_cap,
        );
        // ONE past it, which it does not: the refusal states the rule, whichever period the span
        // is written as instead.
        let past = format!("fields datefloor(@timestamp, {}{unit}) as floored", cap + 1);
        refused_opening(
            &format!("one past the greatest count {unit} counts"),
            start(&logs, window, &past).await,
            &past,
            &period_rule(&format!("{SIGIL}timestamp, {}{unit}", cap + 1), unit, cap),
        )
        .await;
        // TWICE the cap, which the next unit up counts as two of itself: the refusal names that
        // very period as the one to write instead.
        let twice = cap * 2;
        let doubled = format!("fields datefloor(@timestamp, {twice}{unit}) as floored");
        let expected = period_refusal(
            &format!("{SIGIL}timestamp, {twice}{unit}"),
            unit,
            cap,
            &format!("2{larger}"),
        );
        refused(
            &format!("twice the greatest count {unit} counts"),
            start(&logs, window, &doubled).await,
            &doubled,
            &expected,
        )
        .await;
    }

    // The same rule wherever a period is taken: a rounding up, and a bucketing written with the
    // span alone or with the field it is taken over beside it.
    // (case, the query, the operands the diagnostic echoes, the unit, the greatest count it
    // counts, the period the same span is written as in the unit that counts it)
    let elsewhere: [(&str, String, String, &str, u32, &str); 3] = [
        (
            "a rounding up past its unit",
            "fields dateceil(@timestamp, 120m) as ceiled".to_string(),
            format!("{SIGIL}timestamp, 120m"),
            "m",
            60,
            "2h",
        ),
        (
            "a bucketing past its unit",
            "stats count(*) as n by bin(1500ms)".to_string(),
            "1500ms".to_string(),
            "ms",
            1_000,
            "1.5s",
        ),
        (
            "a bucketing over a field past its unit",
            "stats count(*) as n by bin(@timestamp, 48h)".to_string(),
            format!("{SIGIL}timestamp, 48h"),
            "h",
            24,
            "2d",
        ),
    ];
    for (case, query_string, inside, unit, cap, counted) in elsewhere {
        let expected = period_refusal(&inside, unit, cap, counted);
        let answer = start(&logs, window, &query_string).await;
        refused(case, answer, &query_string, &expected).await;
    }
}

/// What the refusal of a call whose period counts more of its unit than that unit counts OPENS
/// with: the compile failure of the bucketing the period is read by, naming the operands the call
/// wrote, the unit and the greatest count it counts.
fn period_rule(inside: &str, unit: &str, cap: u32) -> String {
    format!("Compile Error - Invalid bin({inside}): value exceeds the maximum for {unit} ({cap}).")
}

/// The whole refusal: that opening and then the period to write instead, which is the SAME span
/// written in the unit that counts it.
fn period_refusal(inside: &str, unit: &str, cap: u32, counted: &str) -> String {
    format!(
        "{} Use bin({counted}) instead.",
        period_rule(inside, unit, cap)
    )
}

/// The character the compiler writes the sigil of a SYSTEM field reference as where a diagnostic
/// echoes the operands a call was given.
const SIGIL: &str = "\u{fdef}";

/// RULE: a `SOURCE` command's log-group selector selects log groups by the properties it names a
/// key for, so a word that is none of those keys is a word the parse of that selection — the
/// syntax a query selects its own log groups through — cannot read.
#[tokio::test]
async fn a_selector_key_the_selector_does_not_define_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query, the key the selector does not define)
    let refusals: [(&str, &str, &str); 4] = [
        (
            "a prefix key spelled short",
            "SOURCE logGroups(prefix: ['/insights-semantic/']) | stats count(*) as hits",
            "prefix",
        ),
        (
            "a name key the selector does not define",
            "SOURCE logGroups(name: ['/insights-semantic/rules']) | fields @message",
            "name",
        ),
        (
            "a key naming a property of something else",
            "SOURCE logGroups(streamName: ['a']) | fields @message",
            "streamName",
        ),
        (
            "an undefined key beside one the selector defines",
            "SOURCE logGroups(namePrefix: ['/insights-semantic/'], region: ['eu-west-2']) | fields \
             @message",
            "region",
        ),
    ];
    for (case, query_string, key) in refusals {
        let at = query_string
            .find(key)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query names {key:?}"));
        let compiled = compiled_query(&[], window.0, window.1, query_string);
        let (line, position) = compiled_place(&compiled, at);
        let expected = format!(
            "Invalid syntax while using query definition snippets: unexpected symbol found {key} \
             at line {line} and position {position}"
        );
        let answer = start_own_source(&logs, window, query_string).await;
        refused(case, answer, query_string, &expected).await;
    }

    // (case, the query the rule does NOT refuse): every key the selector defines, named in the
    // singular and in the plural, and a command naming its log groups with no selector call at
    // all. Each row selects the group the suite created, so the selection resolves.
    let accepted_rows: [(&str, String); 6] = [
        (
            "a selection by name prefix",
            "SOURCE logGroups(namePrefix: ['/insights-semantic/']) | fields @message".to_string(),
        ),
        (
            "the same key in the plural",
            "SOURCE logGroups(namePrefixes: ['/insights-semantic/']) | fields @message".to_string(),
        ),
        (
            "a selection by log group name",
            format!("SOURCE logGroups(logGroupName: ['{GROUP}']) | fields @message"),
        ),
        (
            "a selection by log group identifier",
            format!("SOURCE logGroups(logGroupIdentifiers: ['{GROUP}']) | fields @message"),
        ),
        (
            "a selection narrowed by account and log class",
            "SOURCE logGroups(namePrefix: ['/insights-semantic/'], accountIdentifier: \
             ['000000000000'], logClass: ['STANDARD']) | fields @message"
                .to_string(),
        ),
        (
            "log groups named with no selector call",
            format!("SOURCE '{GROUP}' | fields @message"),
        ),
    ];
    for (case, query_string) in accepted_rows {
        accepted(
            case,
            start_own_source(&logs, window, &query_string).await,
            &query_string,
        );
    }
}

/// RULE: an `unnest` command emits one record per element of the ONE list field it names, so a
/// stage naming several lists — or none — before its `into` clause is a command the parse stops
/// on, at the symbol standing where that clause was owed.
#[tokio::test]
async fn an_unnest_naming_no_one_list_compiles_no_query() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query, the symbol the parse stopped on)
    let refusals: [(&str, &str, &str); 4] = [
        (
            "two lists separated by a comma",
            "fields @message | unnest items, extras into item",
            ",",
        ),
        (
            "two lists written side by side",
            "fields @message | unnest items extras into item",
            "extras",
        ),
        (
            "two lists in one unseparated token",
            "fields @message | unnest items,extras into item",
            ",",
        ),
        (
            "no list at all before the clause",
            "fields @message | unnest into item",
            "into",
        ),
    ];
    for (case, query_string, symbol) in refusals {
        let at = query_string
            .find(symbol)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query writes {symbol:?}"));
        let expected = stopped_on(window, query_string, symbol, at);
        let answer = start(&logs, window, query_string).await;
        refused(case, answer, query_string, &expected).await;
    }

    // (case, the query the rule does NOT refuse): one list field, named plainly, as a member of a
    // structure the pipeline parsed, and quoted.
    let accepted_rows: [(&str, &str); 3] = [
        ("one list field", "fields @message | unnest items into item"),
        (
            "a member of a parsed structure",
            "fields jsonParse(@message) as doc | unnest doc.items into item",
        ),
        ("a quoted list field", "fields @message | unnest `items` into item"),
    ];
    for (case, query_string) in accepted_rows {
        accepted(case, start(&logs, window, query_string).await, query_string);
    }
}
