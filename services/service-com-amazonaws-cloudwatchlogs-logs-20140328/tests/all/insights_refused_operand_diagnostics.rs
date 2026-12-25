// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a `StartQuery` compile refusal names when the fault is an OPERAND
//! the compiler could not read, and for WHICH of two faults a stage holding both is reported for.
//!
//! Four rules, each judged through `StartQuery`'s `MalformedQueryException` message
//! (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
//! client error, httpError 400) and the `QueryCompileError` beside it:
//!
//! * a SYNTAX fault names ONE TOKEN of the text the compiler stopped at — a run of word
//!   characters, and any other character as a token of its own — so a row bound written with a
//!   SIGN is reported at the sign, the operator the compiler stopped on, and not at the whole of
//!   the text behind it;
//! * a NUMBER a call cannot be built over is named as the COMPILER writes the number it read:
//!   the type's suffix after the magnitude, and a sign read as the arithmetic operator it is,
//!   applied to that magnitude and bracketed as an application;
//! * a command DEFINES the ephemeral fields the records it emits carry of its own making, so a
//!   pipeline writing such a command twice defines one field twice — which is the redefinition
//!   refusal, reported before the question of what the second command's stage may read;
//! * a function written over a FIELD is written over a REFERENCE to one, so an operand that is a
//!   literal, or the operand standing for the records themselves, is no operand the compiler can
//!   build the call over, and the query does not compile.
//!
//! Each table spans what its rule generalises over: which sign and how many digits the number
//! carries, whether the count follows the `any` keyword, whether the bad number is a rank or a
//! count, which command carries the offending call, how the literal is written (single-quoted,
//! double-quoted, a number), which field-taking function is called, and how many stages stand
//! between the two commands that define one field.

use serde_json::{json, Value};

use crate::harness::{compiled_offset, error_code, now_ms, without_sdk_envelope, Logs};

/// The operation under test.
const START: &str = "StartQuery";

/// The modelled code a query that does not compile is refused under, and the status it travels
/// with.
const MALFORMED: &str = "MalformedQueryException";
const REFUSAL_STATUS: u16 = 400;

/// The fixed texts these refusals are worded with, written out here rather than read from the
/// crate so a change of wording fails this suite.
const ALREADY_DEFINED: &str = "Ephemeral field is already defined: ";
const INVALID_EXPRESSION: &str = "Expression is invalid: ";
const UNDIAGNOSED_COMPILE_FAILURE: &str = "Query cannot be compiled";
const ANOMALY_AFTER_PATTERN: &str =
    "Compile Error - Anomaly compilation Failed : Anomaly operation has to be used after Pattern";

/// The ephemeral field an `anomaly` command defines, as a compile diagnostic names it: a name
/// the command makes for itself, carrying the character the query language reserves for one.
const ANOMALY_FIELD: &str = "\u{fdef}description";

/// A log group and the window a query of it is started with, in the epoch SECONDS
/// `StartQuery`'s range is specified in ("epoch time, the number of seconds since January 1,
/// 1970", `StartQuery$startTime`).
async fn group_with_window(logs: &Logs, group: &str) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    let now_secs = now_ms() / 1_000;
    (now_secs - 3_600, now_secs)
}

/// The window a query that compares its window with the window's OWN HISTORY is started with:
/// one opening at the first whole second at or after the instant `group` was created, which is
/// the earliest window the group held log data throughout — such a query is refused over a
/// window opening before the group existed, which is a question about the range and not about
/// the query string.
async fn window_within_the_groups_lifetime(logs: &Logs, group: &str) -> (i64, i64) {
    let reported = logs
        .describe_group(group)
        .await
        .unwrap_or_else(|| panic!("the log group {group} is reported once created"));
    let creation_ms = reported["creationTime"]
        .as_i64()
        .unwrap_or_else(|| panic!("a reported log group carries its creationTime, got {reported}"));
    let opens_secs = (creation_ms + 999) / 1_000;
    (opens_secs, opens_secs + 3_600)
}

/// Start `query_string`, assert it is refused as a malformed query, and answer the sentence it
/// states (without the SDK envelope every refusal of this service closes with) beside the
/// modelled compile-error location.
async fn refused(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> (String, (Option<i64>, Option<i64>)) {
    let (status, body) = logs
        .call(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected the query to be refused, got {status} with {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, MALFORMED,
        "case {case:?}: expected {MALFORMED}, got {code} with {body}"
    );
    assert!(
        body["queryId"].is_null(),
        "case {case:?}: a refused start answers no queryId, got {body}"
    );
    let said = body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"))
        .to_string();
    let location = &body["queryCompileError"]["location"];
    (
        without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED),
        (
            location["startCharOffset"].as_i64(),
            location["endCharOffset"].as_i64(),
        ),
    )
}

/// Start `query_string` and assert it COMPILES, which is what makes each refusal beside it a
/// refusal of the operand rather than of the construct.
async fn accepted(logs: &Logs, case: &str, group: &str, window: (i64, i64), query_string: &str) {
    let answer: Value = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    assert!(
        answer["queryId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: the query compiles and is given an id, got {answer}"
    );
}

/// Where `clause` sits in the query the service COMPILED for `query_string`: the character
/// offset of its LAST occurrence, moved along by the clause the request's log-group and range
/// parameters stand for.
fn offset_of(
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
    clause: &str,
) -> usize {
    let at = query_string
        .rfind(clause)
        .unwrap_or_else(|| panic!("case {case:?}: the row's query carries {clause:?}"));
    compiled_offset(&[group], window.0, window.1, query_string)
        + query_string[..at].chars().count()
}

/// RULE: a syntax fault is reported at ONE TOKEN of the text the compiler stopped at, so an
/// operand written with a SIGN is named at the sign itself.
#[tokio::test]
async fn a_syntax_fault_names_one_token_of_the_text_it_stopped_at() {
    let logs = Logs::new();
    const GROUP: &str = "/refused-operands/tokens";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string, the text the operand was written as, the token the refusal names)
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a negative count",
            "fields n | sort n desc | limit -1",
            "-1",
            "-",
        ),
        (
            "a negative count of several digits",
            "fields @message | limit -250",
            "-250",
            "-",
        ),
        (
            "a count written with a positive sign",
            "fields @message | limit +5",
            "+5",
            "+",
        ),
        (
            "a negative count after the keyword that asks for matching records",
            "fields @message | limit any -3",
            "-3",
            "-",
        ),
        (
            // A token of WORD characters is named whole: the operand is one word, so the symbol
            // is that word and not its first letter.
            "a count that is a word",
            "fields n | sort n desc | limit abc",
            "abc",
            "abc",
        ),
        (
            "a count that is a word after the keyword",
            "fields @message | limit any many",
            "many",
            "many",
        ),
        (
            "a count that counts no log event",
            "fields @message | limit 0",
            "0",
            "0",
        ),
        (
            // A fractional number is one word too: the point stands inside the number the
            // compiler read rather than beside it.
            "a count with a fractional part",
            "fields @message | limit 1.5",
            "1.5",
            "1.5",
        ),
    ];

    for (case, query_string, written, symbol) in &cases {
        let (sentence, location) = refused(&logs, case, GROUP, window, query_string).await;
        let at = offset_of(case, GROUP, window, query_string, written);
        assert_eq!(
            sentence,
            format!("unexpected symbol found {symbol} at line 1 and position {at}"),
            "case {case:?}: expected the token at {at}, got {sentence:?}"
        );
        assert_eq!(
            location,
            (
                Some(i64::try_from(at).expect("an offset fits in an i64")),
                Some(
                    i64::try_from(at + symbol.chars().count())
                        .expect("an offset fits in an i64")
                ),
            ),
            "case {case:?}: the modelled location spans the token, got {location:?}"
        );
    }

    // A count the command may ask for is still a count: the rule narrows which text a refusal
    // names, it refuses nothing new.
    accepted(
        &logs,
        "a count of log events",
        GROUP,
        window,
        "fields @message | limit 5",
    )
    .await;
}

/// RULE: a number a call cannot be built over is named as the compiler writes the number it
/// read — the type's suffix after the magnitude, and a sign as the operator applied to it.
#[tokio::test]
async fn an_invalid_number_is_named_as_the_compiler_writes_the_number_it_read() {
    let logs = Logs::new();
    const GROUP: &str = "/refused-operands/numbers";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the rank the percentile names, the literal the diagnostic names it as). A
    // percentile's rank is a PERCENT (`pct(fieldName, value)` of the aggregation-functions list
    // the query syntax publishes), so a number outside the percents names no rank.
    let cases: Vec<(&str, &str, &str)> = vec![
        ("a rank one below the least", "-1", "(- 1L)"),
        ("a rank far below the least", "-100", "(- 100L)"),
        ("a fractional rank below the least", "-0.5", "(- 0.5D)"),
        ("a rank one past the greatest", "101", "101L"),
        ("a rank far past the greatest", "1000", "1000L"),
        ("a fractional rank past the greatest", "100.5", "100.5D"),
        (
            // The sign is read the same way whichever sign it is.
            "a rank past the greatest written with a positive sign",
            "+101",
            "(+ 101L)",
        ),
    ];

    for (case, rank, literal) in &cases {
        let query_string = format!("stats pct(ms, {rank}) as at");
        let (sentence, location) = refused(&logs, case, GROUP, window, &query_string).await;
        let at = offset_of(case, GROUP, window, &query_string, rank);
        let last = at + rank.chars().count() - 1;
        assert_eq!(
            sentence,
            format!("{INVALID_EXPRESSION}{literal} ([{at},{last}])"),
            "case {case:?}: expected the literal and the span of the text it was read from, got \
             {sentence:?}"
        );
        assert_eq!(
            location,
            (
                Some(i64::try_from(at).expect("an offset fits in an i64")),
                Some(i64::try_from(last + 1).expect("an offset fits in an i64")),
            ),
            "case {case:?}: the modelled location states one past the last character, got \
             {location:?}"
        );
    }

    // Each published bound of the rank is a rank the call IS built over, so the refusals above
    // are refusals of the number and not of the call.
    for (case, rank) in [("the least rank", "0"), ("the greatest rank", "100")] {
        accepted(
            &logs,
            case,
            GROUP,
            window,
            &format!("stats pct(ms, {rank}) as at"),
        )
        .await;
    }
}

/// RULE: a command that makes an ephemeral field of its own DEFINES that field, so a pipeline
/// writing the command twice defines one field twice — reported as the redefinition it is,
/// ahead of where the second command stands.
#[tokio::test]
async fn a_command_writing_its_own_field_twice_is_refused_for_the_redefinition() {
    let logs = Logs::new();
    const GROUP: &str = "/refused-operands/anomaly";
    let window = group_with_window(&logs, GROUP).await;
    // A query that compares the window with its own history is asked over a window that opens
    // no sooner than the group exists, so an ACCEPTED row is not refused for its range instead.
    let opens = window_within_the_groups_lifetime(&logs, GROUP).await;

    // (case, the query string) — each writes the command twice, with a different number of
    // stages between the two.
    let redefined: Vec<(&str, &str)> = vec![
        (
            "the command written twice in a row",
            "pattern @message | anomaly | anomaly",
        ),
        (
            "the command written twice with a stage between them",
            "pattern @message | anomaly | sort @sampleCount desc | anomaly",
        ),
        (
            "the command written three times",
            "pattern @message | anomaly | anomaly | anomaly",
        ),
        (
            "the command written twice further along a longer pipeline",
            "fields @message | pattern @message | anomaly | anomaly",
        ),
    ];

    for (case, query_string) in &redefined {
        let (sentence, location) = refused(&logs, case, GROUP, window, query_string).await;
        // The clause at fault is the command that declares the field AGAIN, which is the LAST
        // such command of the pipeline: the compiler reads the whole pipeline and states the
        // last fault it found.
        let at = offset_of(case, GROUP, window, query_string, "anomaly");
        let last = at + "anomaly".chars().count() - 1;
        assert_eq!(
            sentence,
            format!("{ALREADY_DEFINED}{ANOMALY_FIELD} ([{at},{last}])"),
            "case {case:?}: expected the redefined field and the clause's own span, got \
             {sentence:?}"
        );
        assert_eq!(
            location,
            (
                Some(i64::try_from(at).expect("an offset fits in an i64")),
                Some(i64::try_from(last + 1).expect("an offset fits in an i64")),
            ),
            "case {case:?}: the modelled location states one past the last character, got \
             {location:?}"
        );
    }

    // Written ONCE the command defines its field for the first time, so the query compiles.
    accepted(
        &logs,
        "the command written once, after the clustering it reads",
        GROUP,
        opens,
        "pattern @message | anomaly",
    )
    .await;

    // Where there is no redefinition to report, the rule about what the command's stage may
    // read is what the refusal states — so the redefinition above is a different fault and not
    // this one reworded.
    for (case, query_string) in [
        ("the command with no clustering before it", "fields @message | anomaly"),
        (
            "the command with a stage between it and its clustering",
            "pattern @message | sort @sampleCount desc | anomaly",
        ),
    ] {
        let (sentence, _) = refused(&logs, case, GROUP, window, query_string).await;
        assert_eq!(
            sentence, ANOMALY_AFTER_PATTERN,
            "case {case:?}: expected the placement rule, got {sentence:?}"
        );
    }
}

/// RULE: a function written over a FIELD takes a REFERENCE to a field, so an operand that is a
/// literal — or the operand standing for the records themselves — compiles no query.
#[tokio::test]
async fn a_field_taking_function_written_over_a_value_compiles_no_query() {
    let logs = Logs::new();
    const GROUP: &str = "/refused-operands/fields";
    let window = group_with_window(&logs, GROUP).await;

    // (case, the query string, the call the refusal is located at). The functions are the ones
    // the query-syntax operations-and-functions list writes over a field name —
    // `unmask(fieldName)`, `isPresent(fieldName)`, `sortsFirst(fieldName)`,
    // `latest(fieldName)` — beside the one signature that list writes the all-records operand
    // in, `count(*)`.
    let refusals: Vec<(&str, &str, &str)> = vec![
        (
            "an unmask of a single-quoted string",
            "fields unmask('secret') as revealed",
            "unmask('secret')",
        ),
        (
            "an unmask of a double-quoted string",
            "fields unmask(\"secret\") as revealed",
            "unmask(\"secret\")",
        ),
        (
            "an unmask of a number",
            "fields unmask(1) as revealed",
            "unmask(1)",
        ),
        (
            "an unmask of a string in a record selection",
            "filter unmask('secret') like /secret/",
            "unmask('secret')",
        ),
        (
            "a presence test of a string",
            "fields ispresent('tier') as present",
            "ispresent('tier')",
        ),
        (
            "a presence test of a number",
            "fields ispresent(42) as present",
            "ispresent(42)",
        ),
        (
            "a selection by sort order over the records",
            "stats sortsLast(*) as last",
            "sortsLast(*)",
        ),
        (
            "a selection by event time over the records",
            "stats latest(*) as newest",
            "latest(*)",
        ),
        (
            "a total over the records",
            "stats sum(*) as total",
            "sum(*)",
        ),
        (
            "a presence test over the records",
            "fields ispresent(*) as present",
            "ispresent(*)",
        ),
    ];

    for (case, query_string, call) in &refusals {
        let (sentence, location) = refused(&logs, case, GROUP, window, query_string).await;
        assert_eq!(
            sentence, UNDIAGNOSED_COMPILE_FAILURE,
            "case {case:?}: expected the undiagnosed compile failure, got {sentence:?}"
        );
        // The clause located beside the sentence is the whole call.
        let at = offset_of(case, GROUP, window, query_string, call);
        assert_eq!(
            location,
            (
                Some(i64::try_from(at).expect("an offset fits in an i64")),
                Some(
                    i64::try_from(at + call.chars().count()).expect("an offset fits in an i64")
                ),
            ),
            "case {case:?}: the modelled location spans the call, got {location:?}"
        );
    }

    // The same calls written over the operand each function takes are accepted, which is what
    // makes every row above a refusal of the OPERAND.
    for (case, query_string) in [
        ("an unmask of a field", "fields unmask(@message) as revealed"),
        ("a presence test of a field", "fields ispresent(tier) as present"),
        ("a selection by sort order over a field", "stats sortsLast(v) as last"),
        ("a selection by event time over a field", "stats latest(v) as newest"),
        ("a total over a field", "stats sum(v) as total"),
        ("a count of the records", "stats count(*) as n"),
    ] {
        accepted(&logs, case, GROUP, window, query_string).await;
    }
}
