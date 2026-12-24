// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a `StartQuery` refusal says about a command written after a
//! deduplication.
//!
//! RULE: a deduplication decides which records are kept, so the CloudWatch Logs Insights query
//! language writes nothing after `dedup` but the row bound (`limit`) and the aggregation
//! (`stats`) its own rule forbids there — so an aggregation after a deduplication is refused with
//! the COMPILE FAILURE of that rule, naming the command written after the deduplication, while
//! every other command there is a word the parse cannot read where it stands and is refused with
//! the symbol the parse stopped on and the place that symbol sits at in the query the service
//! COMPILED (the clause a request's log-group and range parameters stand for, then the submitted
//! text).
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so an answer a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what the rule generalises over rather than the one query an issue cites: which
//! command follows the deduplication, how far along the pipeline it stands, which line of the
//! submitted text it is written on, and how long the log group's name is — so the clause the
//! request's parameters stand for, and every place measured against it, moves.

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

/// The two log groups the rows read, whose names differ in length: every place a refusal states is
/// a place in the query the request's parameters state, which opens with a clause naming the
/// group, so the same fault over these two groups is reported at two different positions.
const GROUP: &str = "/dedup-tail/g";
const LONGER_GROUP: &str = "/dedup-tail/a-considerably-longer-log-group-name";

/// Create those groups and answer the window a query of them is asked over, in the epoch SECONDS
/// `StartQuery`'s range is specified in.
async fn groups(logs: &Logs) -> (i64, i64) {
    for name in [GROUP, LONGER_GROUP] {
        logs.ok("CreateLogGroup", &json!({"logGroupName": name}))
            .await;
    }
    let now_secs = now_ms() / 1_000 + 1;
    (now_secs - 60 * 60, now_secs)
}

/// One `StartQuery` naming `group` as a PARAMETER, answering its status and body.
async fn start(logs: &Logs, group: &str, window: (i64, i64), query_string: &str) -> (u16, Value) {
    logs.call(
        START,
        &json!({
            "logGroupName": group,
            "startTime": window.0,
            "endTime": window.1,
            "queryString": query_string,
        }),
    )
    .await
}

/// The sentence a refused start states — with the SDK envelope this service closes every refusal
/// with stripped off — and the modelled compile-error location beside it, asserting first that the
/// start was refused as a malformed query and minted nothing.
async fn refused(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> (String, (Option<i64>, Option<i64>)) {
    let (status, body) = start(logs, group, window, query_string).await;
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
    let location = &body["queryCompileError"]["location"];
    (
        crate::harness::without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED),
        (
            location["startCharOffset"].as_i64(),
            location["endCharOffset"].as_i64(),
        ),
    )
}

/// Where the character at byte `byte` of the submitted string sits in the query the request's
/// parameters state: its character offset, the line it is on and its position within that line.
fn placed(
    group: &str,
    window: (i64, i64),
    query_string: &str,
    byte: usize,
) -> (usize, usize, usize) {
    let compiled = compiled_query(&[group], window.0, window.1, query_string);
    let offset = compiled_offset(&[group], window.0, window.1, query_string)
        + query_string[..byte].chars().count();
    let (line, position) = compiled_place(&compiled, offset);
    (offset, line, position)
}

/// RULE: a command the grammar does not read after a deduplication is a word the parse stopped on,
/// so the refusal names that word and where it sits in the compiled query.
#[tokio::test]
async fn a_command_the_grammar_does_not_read_after_a_deduplication_names_the_symbol_and_its_place()
{
    let logs = Logs::new();
    let window = groups(&logs).await;

    // (case, the log group, the submitted query, the command word the parse stopped on)
    let cases: [(&str, &str, &str, &str); 8] = [
        (
            "an ordering after a deduplication",
            GROUP,
            "fields zone, seq | dedup zone | sort zone asc",
            "sort",
        ),
        (
            // The same fault over a log group whose name is longer: the reported place moves by
            // exactly the extra length of the clause the parameters stand for.
            "the same ordering over a much longer log group name",
            LONGER_GROUP,
            "fields zone, seq | dedup zone | sort zone asc",
            "sort",
        ),
        (
            "an ordering further along the pipeline",
            GROUP,
            "fields zone, seq | sort seq desc | dedup zone | sort zone asc",
            "sort",
        ),
        (
            "a projection after a deduplication",
            GROUP,
            "fields zone, seq | dedup zone | fields zone",
            "fields",
        ),
        (
            "a selection after a deduplication",
            GROUP,
            "fields zone, seq | dedup zone | filter zone = 'red'",
            "filter",
        ),
        (
            "a clustering after a deduplication",
            GROUP,
            "fields @message | dedup @message | pattern @message",
            "pattern",
        ),
        (
            "a second deduplication",
            GROUP,
            "fields zone, seq | dedup zone | dedup seq",
            "dedup",
        ),
        (
            // The clause the parameters stand for is all on the first line, so a fault on a later
            // line of the submitted text keeps its own line and its own position in it.
            "an ordering written on the third line",
            LONGER_GROUP,
            "fields zone, seq\n| dedup zone\n| sort zone asc",
            "sort",
        ),
    ];

    for (case, group, query_string, command) in cases {
        let byte = query_string
            .rfind(command)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query writes {command:?}"));
        let (offset, line, position) = placed(group, window, query_string, byte);
        let (said, location) = refused(&logs, case, group, window, query_string).await;
        assert_eq!(
            said,
            format!("unexpected symbol found {command} at line {line} and position {position}"),
            "case {case:?}: expected the symbol and its place in the compiled query, got {said:?}"
        );
        let first = i64::try_from(offset).expect("an offset fits in an i64");
        let last = i64::try_from(offset + command.chars().count()).expect("an offset fits in i64");
        assert_eq!(
            location,
            (Some(first), Some(last)),
            "case {case:?}: the modelled location spans the command word, got {location:?}"
        );
    }
}

/// RULE: the place is measured in the query text the service compiled, so two queries whose
/// offending command sits a known distance apart report positions exactly that far apart.
#[tokio::test]
async fn two_queries_report_positions_as_far_apart_as_their_offending_commands_are() {
    let logs = Logs::new();
    let window = groups(&logs).await;

    // The same fault written over a longer projection, which moves the offending command along by
    // exactly the characters the longer projection added.
    let near = "fields zone | dedup zone | sort zone asc";
    let far = "fields zone, seq, tenant | dedup zone | sort zone asc";
    let apart = far
        .rfind("sort")
        .and_then(|at| near.rfind("sort").map(|from| at - from))
        .expect("both queries write the offending command");

    let mut reported: Vec<usize> = Vec::new();
    for (case, query_string) in [("the nearer fault", near), ("the further fault", far)] {
        let (said, _) = refused(&logs, case, GROUP, window, query_string).await;
        let stated = said
            .rsplit(' ')
            .next()
            .and_then(|tail| tail.parse::<usize>().ok())
            .unwrap_or_else(|| panic!("case {case:?}: the refusal states a position, got {said:?}"));
        reported.push(stated);
    }
    let difference = reported[1] - reported[0];
    assert_eq!(
        difference, apart,
        "expected the two positions {reported:?} to differ by {apart}, they differ by {difference}"
    );
}

/// RULE: the one command the grammar does read after a deduplication and the rule forbids there is
/// the aggregation, which is refused with the compile failure of that rule — naming the command
/// written after the deduplication.
#[tokio::test]
async fn an_aggregation_after_a_deduplication_is_refused_with_the_rule_it_broke() {
    let logs = Logs::new();
    let window = groups(&logs).await;

    // (case, the submitted query) — the aggregation straight after the deduplication, and reached
    // through the row bound the grammar does admit there.
    let cases: [(&str, &str); 3] = [
        (
            "an aggregation after a deduplication",
            "fields zone, seq | dedup zone | stats count(*) as n by zone",
        ),
        (
            "an aggregation reached through a row bound",
            "fields zone, seq | dedup zone | limit 5 | stats count(*) as n",
        ),
        (
            "an aggregation after a deduplication on the second line",
            "fields zone, seq | dedup zone\n| stats count(*) as n",
        ),
    ];
    for (case, query_string) in cases {
        let (said, _) = refused(&logs, case, GROUP, window, query_string).await;
        assert_eq!(
            said, DEDUP_BEFORE_STATS_REFUSAL,
            "case {case:?}: expected the rule the query broke, got {said:?}"
        );
    }
}

/// The sentence that refusal states: the prefix every compile failure of this service opens with,
/// then the rule it broke, naming the command written after the deduplication. Spelled out here
/// rather than read from the crate, so the wording itself is what the rows pin.
const DEDUP_BEFORE_STATS_REFUSAL: &str = "Compile Error - Dedup cannot be used before stats";

/// RULE: what the rule does NOT refuse — the row bound the grammar reads after a deduplication,
/// and a deduplication that closes the pipeline.
#[tokio::test]
async fn the_pipeline_a_deduplication_may_close_still_compiles() {
    let logs = Logs::new();
    let window = groups(&logs).await;

    let accepted: [(&str, &str); 3] = [
        (
            "a deduplication followed by a row bound",
            "fields zone, seq | dedup zone | limit 10",
        ),
        (
            "a deduplication closing the pipeline",
            "fields zone, seq | sort seq desc | dedup zone",
        ),
        (
            "a deduplication of a system field followed by a row bound",
            "fields @message | dedup @logStream | limit 1",
        ),
    ];
    for (case, query_string) in accepted {
        let (status, body) = start(&logs, GROUP, window, query_string).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {query_string:?} to compile, got {status} with {body}"
        );
        assert!(
            body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: an accepted start answers a queryId, got {body}"
        );
    }
}
