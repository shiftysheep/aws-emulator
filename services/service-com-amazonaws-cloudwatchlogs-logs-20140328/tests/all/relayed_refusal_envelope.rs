// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH REQUEST the envelope of a CloudWatch Logs refusal names, and for
//! the refusals that carry one.
//!
//! RULE: every refusal of this service — one it decides about the request's parameters, its
//! range or the resources it names, and the query COMPILER's own diagnostic alike — states the
//! sentence for its class followed by the SDK error envelope naming the request THIS RESPONSE
//! answers: ` (Service: AWSLogs; Status Code: <the status answered>; Error Code: <the code
//! answered>; Request ID: <this response's own id>; Proxy: null)`. The response reports that same
//! request in the header this protocol names one in (`x-amzn-RequestId`), so a client correlating
//! the two reads ONE id for one call. The modelled `queryCompileError` detail beside the message
//! carries the compiler's account ALONE: the clause is part of the message and of nothing else.
//!
//! The table spans what the rule generalises over: whether the refusal is the compiler's
//! diagnostic or one the service decides, which fault the compiler reported (a symbol it stopped
//! on — on the first line of the query string and on a later one — the end of the query string,
//! the snippet syntax a query that has to select its own log groups is read as, a function the
//! language defines no name for, a call given too few operands and one given too many, a call
//! whose operand form the grammar admits no reading of, a number no call can be built over, a
//! row bound past the most rows a query returns, a command written before the one whose output
//! it reads, a regular expression that does not compile, a field the pipeline already carries, a
//! statement filtering its groups on an aggregate function expression and a statement that does
//! not parse at all), which query language the refused query is written in, and which class the
//! refusal is answered under — including a `MalformedQueryException` the SERVICE decides over the
//! time range rather than over the query text, so what is asserted is the rule and not one
//! recorded refusal.
//!
//! Which SENTENCE each of those faults states is pinned per class elsewhere in this target; what
//! the rows here add is that the clause closes the message whichever sentence it is, so no class
//! of compiler diagnostic answers a message a client cannot read the call's own request id out
//! of.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.StartQuery` through the router that mounts it — so a message no
//! handler actually wrote cannot pass.

use serde_json::{json, Value};

use crate::harness::{envelope_request_id, now_ms, reported_request_id, without_sdk_envelope, Logs};

/// The operation under test.
const START: &str = "StartQuery";

/// The status every refusal below is answered with.
const REFUSAL_STATUS: u16 = 400;

/// The error classes the rows are refused under, each declared by the operation that answers it
/// (`smithy_query(query="operation",operation="StartQuery")`).
const MALFORMED_QUERY: &str = "MalformedQueryException";
/// See [`MALFORMED_QUERY`].
const INVALID_PARAMETER: &str = "InvalidParameterException";
/// See [`MALFORMED_QUERY`].
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The fields of the envelope clause, so a sentence can be shown to carry none of them and the
/// modelled detail beside the message to carry none either.
const ENVELOPE_FRAMING: [&str; 5] = [
    "(Service:",
    "Status Code:",
    "Error Code:",
    "Request ID:",
    "Proxy:",
];

/// The text the clause opens with, counted in a message to show the message states ONE clause.
const ENVELOPE_OPENING: &str = " (Service: AWSLogs; Status Code: ";

/// What the sentence in front of the envelope has to be: the whole text where a row can state
/// it, or the text it opens with where the rest of it is the compiler's own rendering of a
/// fault (an expression's compile error, a span) that this suite does not pin.
#[derive(Clone, Debug)]
enum Sentence {
    /// The sentence, in full.
    Exact(String),
    /// What the sentence opens with.
    Opening(&'static str),
}

/// Whether the refusal carries the modelled `QueryCompileError` detail beside its message: a
/// refusal the COMPILER decided locates the text at fault, while one the service decides about
/// the request has no position in the query string to point at.
#[derive(Clone, Copy, Debug)]
enum Detail {
    /// The refusal carries the detail.
    Compiled,
    /// It carries none.
    None,
}

/// A window in the unit `StartQuery` documents its range in ("epoch time, the number of seconds
/// since January 1, 1970"), an hour wide and ending now.
fn window() -> (i64, i64) {
    let now_secs = now_ms() / 1_000 + 1;
    (now_secs - 60 * 60, now_secs)
}

/// One refused call: the status, the parsed body, its text and the id the response reports for
/// the request it answers.
async fn refused(logs: &Logs, case: &str, request: &Value) -> (u16, Value, String, String) {
    let (status, headers, payload) = logs.call_raw(START, request).await;
    let text = String::from_utf8(payload.to_vec())
        .unwrap_or_else(|_| panic!("case {case}: the error body is text, got {payload:?}"));
    let body: Value = serde_json::from_str(&text)
        .unwrap_or_else(|_| panic!("case {case}: the error body is JSON, got {text:?}"));
    (status, body, text, reported_request_id(case, &headers))
}

/// The sentence the message states, having asserted the whole rule about it: the envelope closes
/// the message, states the status and the code the response answers with and the id the response
/// REPORTS for the request, and is stated exactly once; the sentence in front of it carries no
/// part of the clause itself.
fn stated_sentence(case: &str, said: &str, code: &str, reported: &str) -> String {
    assert_eq!(
        envelope_request_id(case, said),
        reported,
        "case {case}: expected the clause to state the id the response reports, got {said:?}"
    );
    assert_eq!(
        said.matches(ENVELOPE_OPENING).count(),
        1,
        "case {case}: expected one envelope in the message, got {said:?}"
    );
    let sentence = without_sdk_envelope(case, said, REFUSAL_STATUS, code);
    assert!(
        !sentence.trim().is_empty(),
        "case {case}: expected a sentence in front of the envelope, got {said:?}"
    );
    for framing in ENVELOPE_FRAMING {
        assert!(
            !sentence.contains(framing),
            "case {case}: expected no {framing:?} framing in the sentence, got {sentence:?}"
        );
    }
    sentence
}

/// The message a refusal reports.
fn message(case: &str, body: &Value, text: &str) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: a refusal carries a message, got {text}"))
        .to_string()
}

/// RULE: every refusal — relayed from the compiler or decided by the service — states its
/// sentence and then the envelope naming this response's own request.
#[tokio::test]
async fn every_refusal_states_its_sentence_inside_the_envelope_naming_this_response() {
    let logs = Logs::new();
    const GROUP: &str = "/relayed/one";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let (start, end) = window();
    // What the service COMPILES for a request that names its log groups as parameters: the
    // `SOURCE` command they stand for and then the submitted pipeline — so the place a
    // diagnostic states is a place in THAT text.
    let compiled_at = crate::harness::compiled_prefix(&[GROUP], start, end)
        .chars()
        .count();

    // (case, the request, the class it is refused under, the sentence its message states,
    // whether the refusal carries the modelled compile-error detail)
    let cases: Vec<(&str, Value, &str, Sentence, Detail)> = vec![
        (
            "a query whose second stage is no command of the language",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | abc",
            }),
            MALFORMED_QUERY,
            // "fields @message | " is 18 characters, so the unknown command opens there — 18
            // characters into the submitted text, which the compiled clause stands in front of.
            Sentence::Exact(format!(
                "unexpected symbol found abc at line 1 and position {}",
                compiled_at + 18
            )),
            Detail::Compiled,
        ),
        (
            // The same fault further down a query string written over several lines: the place
            // is the line the symbol is on and its position WITHIN that line, and the compiled
            // clause is all on the first line, so a fault on a later line keeps its own place.
            "the same fault on a later line of a multi-line query string",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message\n| sort @timestamp\n| abc",
            }),
            MALFORMED_QUERY,
            Sentence::Exact("unexpected symbol found abc at line 3 and position 2".to_string()),
            Detail::Compiled,
        ),
        (
            "a query that ends where an operand was owed",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | sort",
            }),
            MALFORMED_QUERY,
            // The compiler ran out of input at the end of a 22-character query string.
            Sentence::Exact(format!(
                "unexpected symbol found <EOF> at line 1 and position {}",
                compiled_at + 22
            )),
            Detail::Compiled,
        ),
        (
            // No member names the log groups, so the query string is read as the snippet that
            // has to select them, and the compiler stops on its opening symbol. Nothing stands
            // in front of it: there is no parameter for a clause to stand for.
            "a query that selects its log groups nowhere",
            json!({
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message",
            }),
            MALFORMED_QUERY,
            Sentence::Exact(
                "Invalid syntax while using query definition snippets: unexpected symbol found \
                 fields at line 1 and position 0"
                    .to_string(),
            ),
            Detail::Compiled,
        ),
        (
            "a call to a function the language defines no name for",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | stats bogusfn(@message)",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Unrecognized function name: bogusfn ("),
            Detail::Compiled,
        ),
        (
            // The compiler states a sentence of its own for each class of fault it reports, and
            // the clause closes the message whichever sentence that is: a call short of the
            // operands its signature takes …
            "a call given fewer operands than its signature takes",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields concat() as joined",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Too Few Arguments (["),
            Detail::Compiled,
        ),
        (
            // … and a call given more of them than it takes.
            "a call given more operands than its signature takes",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields replace(word, 'o', '0', 'x') as swapped",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Too Many Arguments (["),
            Detail::Compiled,
        ),
        (
            // A call the grammar writes in an operand form of its own reads as no expression at
            // all, which the compiler reports as the fixed undiagnosed sentence — a sentence
            // with no span after it, so the clause follows the sentence itself.
            "a call whose operand form the grammar admits no reading of",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields abs() as magnitude",
            }),
            MALFORMED_QUERY,
            Sentence::Exact("Query cannot be compiled".to_string()),
            Detail::Compiled,
        ),
        (
            "a number no call of the language can be built over",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "stats pct(ms, 101) as at",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Expression is invalid: 101L (["),
            Detail::Compiled,
        ),
        (
            // A bound past the most rows a query returns: the count the command asked for and
            // the maximum are both part of the sentence, so a row writing another count states
            // another sentence — and the clause closes it either way.
            "a row bound past the most rows a query returns",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | sort @timestamp asc | limit 100001",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Row limit exceeded. Specified: 100001. Maximum: 100000 (["),
            Detail::Compiled,
        ),
        (
            "a row bound far past it",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | limit 250000",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Row limit exceeded. Specified: 250000. Maximum: 100000 (["),
            Detail::Compiled,
        ),
        (
            // A command placed before the one whose output it reads: the compiler states the
            // placement rule, and the whole of that sentence is the rule, with the clause after
            // it.
            "a command written before the one whose output it reads",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | diff",
            }),
            MALFORMED_QUERY,
            Sentence::Exact(
                "Compile Error - Diff compilation Failed : Diff operation has to be used after \
                 Pattern"
                    .to_string(),
            ),
            Detail::Compiled,
        ),
        (
            "a parse command whose regular expression does not compile",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": r"fields @message | parse @message /lat=(?<lat>\d+/",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Compile Error - Invalid regular expression in query: "),
            Detail::Compiled,
        ),
        (
            "a pipeline that defines a field it already carries",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | parse @message \"lat=*\" as lat | parse \
                                @message \"lon=*\" as lat",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Ephemeral field is already defined: lat "),
            Detail::Compiled,
        ),
        (
            // The OTHER query language whose statements this service compiles, which names its
            // log groups in the statement instead of in a member: a statement filtering its
            // groups on an aggregate function expression does not compile either, and its
            // refusal states the compiler's rule inside the same envelope.
            "a statement filtering its groups on an aggregate function expression",
            json!({
                "queryLanguage": "SQL",
                "startTime": start,
                "endTime": end,
                "queryString": format!(
                    "SELECT svc, AVG(ms) AS mean FROM `{GROUP}` GROUP BY svc HAVING AVG(ms) > 10"
                ),
            }),
            MALFORMED_QUERY,
            Sentence::Opening("No aggregation function expression allowed: filteravg(ms)>10 ("),
            Detail::Compiled,
        ),
        (
            "a statement of that language that does not parse at all",
            json!({
                "queryLanguage": "SQL",
                "startTime": start,
                "endTime": end,
                "queryString": format!("SELECT svc, FROM `{GROUP}` WHERE"),
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Compile Error - "),
            Detail::Compiled,
        ),
        (
            // The same error CLASS, decided by the service over the time range rather than by
            // the compiler over the query text: such a refusal is RELAYED, so its message
            // states the clause.
            "a query window that closes before the log group existed",
            json!({
                "logGroupName": GROUP,
                "startTime": start - 10 * 24 * 60 * 60,
                "endTime": start - 9 * 24 * 60 * 60,
                "queryString": "fields @message",
            }),
            MALFORMED_QUERY,
            Sentence::Opening("Query's end date and time is either before the log groups "),
            // The fault is in the RANGE and not in the query text, so there is no position in
            // the submitted string to point at.
            Detail::None,
        ),
        (
            "a query window that runs backwards",
            json!({
                "logGroupName": GROUP,
                "startTime": end,
                "endTime": start,
                "queryString": "fields @message",
            }),
            INVALID_PARAMETER,
            Sentence::Opening("End time cannot be less than Start time"),
            Detail::None,
        ),
        (
            "a query over a log group this account does not hold",
            json!({
                "logGroupName": "/relayed/absent",
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message",
            }),
            NOT_FOUND,
            Sentence::Opening("Log group '/relayed/absent' does not exist for account ID "),
            Detail::None,
        ),
    ];

    for (case, request, code, sentence, detail) in cases {
        let (status, body, text, reported) = refused(&logs, case, &request).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case}: expected the refusal status, got {status} with {text}"
        );
        assert_eq!(
            crate::harness::error_code(&body),
            code,
            "case {case}: expected {code}, got {text}"
        );
        let said = message(case, &body, &text);
        // The sentence that says what is wrong, and — for a refusal the service relays — one
        // envelope after it stating this response's own request.
        let said_sentence = stated_sentence(case, &said, code, &reported);
        match sentence {
            Sentence::Exact(expected) => assert_eq!(
                said_sentence, expected,
                "case {case}: expected the sentence {expected:?}, got {said_sentence:?}"
            ),
            Sentence::Opening(opening) => assert!(
                said_sentence.starts_with(opening),
                "case {case}: expected a sentence opening {opening:?}, got {said_sentence:?}"
            ),
        }
        // "Details about this error are displayed in a QueryCompileError object": a refusal the
        // compiler decided carries that detail, and the detail is the diagnostic ALONE — the
        // envelope is part of the message the service answers with and of nothing else.
        let reported_detail = body["queryCompileError"]["message"].as_str();
        match detail {
            Detail::Compiled => {
                let detail = reported_detail.unwrap_or_else(|| {
                    panic!("case {case}: expected the modelled compile detail, got {text}")
                });
                for framing in ENVELOPE_FRAMING {
                    assert!(
                        !detail.contains(framing),
                        "case {case}: expected no {framing:?} framing in the detail, got \
                         {detail:?}"
                    );
                }
                assert!(
                    !detail.contains(&reported),
                    "case {case}: the detail names no request, got {detail:?}"
                );
            }
            Detail::None => assert!(
                reported_detail.is_none(),
                "case {case}: expected no compile detail, got {reported_detail:?}"
            ),
        }
    }

    // Every row above was refused, so none of them started a query: the sentences asserted are
    // refusals and not the messages of queries this service went on to run.
    let described = logs
        .ok("DescribeQueries", &json!({"logGroupName": GROUP}))
        .await;
    assert_eq!(
        described["queries"].as_array().map(Vec::len),
        Some(0),
        "expected the refused calls to record no query, got {described}"
    );
    // The same reader DOES report a query this group was queried under, so the emptiness above
    // is a fact about the refused calls rather than about the reader.
    let accepted = logs
        .ok(
            START,
            &json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message",
            }),
        )
        .await;
    let query_id = accepted["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("a compiled query is given an id, got {accepted}"))
        .to_string();
    let described = logs
        .ok("DescribeQueries", &json!({"logGroupName": GROUP}))
        .await;
    assert_eq!(
        described["queries"]
            .as_array()
            .map(|queries| queries
                .iter()
                .filter_map(|query| query["queryId"].as_str())
                .collect::<Vec<&str>>()),
        Some(vec![query_id.as_str()]),
        "expected the started query reported under the id it was given, got {described}"
    );
}

/// RULE (the other dimension): two identical calls refused by the COMPILER state the very same
/// message — the diagnostic carries nothing of the call, so it carries no per-call value at all
/// — while each response still names its OWN request in the header this protocol names one in.
///
/// Both languages whose statements this service compiles are driven, so the per-call rule is not
/// the property of one refusal site.
#[tokio::test]
async fn a_relayed_refusal_states_one_sentence_and_each_responses_own_request() {
    let logs = Logs::new();
    const GROUP: &str = "/relayed/per-call";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let (start, end) = window();
    let families: [(&str, Value); 2] = [
        (
            "a stage that is no command of the pipeline language",
            json!({
                "logGroupName": GROUP,
                "startTime": start,
                "endTime": end,
                "queryString": "fields @message | frobnicate x",
            }),
        ),
        (
            "a statement filtering its groups on an aggregate function expression",
            json!({
                "queryLanguage": "SQL",
                "startTime": start,
                "endTime": end,
                "queryString": format!(
                    "SELECT svc, AVG(ms) AS mean FROM `{GROUP}` GROUP BY svc HAVING AVG(ms) > 10"
                ),
            }),
        ),
    ];

    for (family, request) in families {
        let mut sentences: Vec<String> = Vec::new();
        let mut reported_ids: Vec<String> = Vec::new();
        for attempt in 0..3 {
            let case = format!("{family}, call {attempt}");
            let (status, body, text, reported) = refused(&logs, &case, &request).await;
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {case}: expected the refusal status, got {status} with {text}"
            );
            let said = message(&case, &body, &text);
            sentences.push(stated_sentence(&case, &said, MALFORMED_QUERY, &reported));
            reported_ids.push(reported);
        }
        let first = sentences.first().expect("the loop ran at least once").clone();
        assert!(
            sentences.iter().all(|said| *said == first),
            "case {family}: expected one sentence for the same relayed refusal, got {sentences:?}"
        );
        let mut distinct = reported_ids.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            reported_ids.len(),
            "case {family}: expected one request id per response, got {reported_ids:?}"
        );
    }

    // No refused call left a query behind, so no sentence above came off a stored query.
    let described = logs
        .ok("DescribeQueries", &json!({"logGroupName": GROUP}))
        .await;
    assert_eq!(
        described["queries"].as_array().map(Vec::len),
        Some(0),
        "expected the refused calls to record no query, got {described}"
    );
}
