// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the JSONata functions a state's expressions reach that the
//! engine underneath this service does not compute as the language — and as this
//! service's own API — defines them, driven over this service's own wire protocol
//! (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the
//! production `MultiServiceRouter`.
//!
//! The rules under test:
//!
//! 1. a function the language declares a PATTERN parameter on — `$contains`, `$match`,
//!    `$split`, `$replace` — is evaluated over a regular-expression literal, computing
//!    what the language defines that function as;
//! 2. the functions this service's own API documents beside the language's library —
//!    `$hash`, `$parse`, `$partition`, `$range` and the seeded form of `$random` —
//!    compute their values, and a call none of their signatures admits fails the
//!    execution `States.QueryEvaluationError`;
//! 3. `$now` formats the execution's own instant by the picture it is given, `$millis`
//!    takes no argument, and `$toMillis` reads a timestamp by the picture it is given;
//! 4. an instant `$now` or `$fromMillis` writes is the literal text of that picture with
//!    every component marker in it replaced, so a picture carrying no text writes none.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`) is
//! the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this file up, so
//! each is reached through `crate::<suite>`. Every wait below is for the CONDITION an
//! execution has left `RUNNING`, through that one reader, rather than for a span.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, Emulator,
};

/// The ASL error name an expression that could not be evaluated fails under.
const QUERY_EVALUATION_ERROR: &str = "States.QueryEvaluationError";

/// The document every row below reads.
fn input() -> Value {
    json!({
        "word": "abc",
        "text": "{\"sku\": \"A-17\", \"count\": 2}",
        "nums": [1, 2, 3, 4, 5],
        "n": 7,
        "day": "13/04/2020"
    })
}

/// A one-state JSONata definition whose `Output` is `output`.
fn producing(output: Value) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": "Q",
        "States": { "Q": { "Type": "Pass", "Output": output, "End": true } },
    })
    .to_string()
}

/// The output of a settled execution, as the document it carries.
fn output_of(described: &Value) -> Value {
    described
        .get("output")
        .and_then(Value::as_str)
        .map(|text| serde_json::from_str(text).expect("the output is JSON"))
        .unwrap_or(Value::Null)
}

/// Every row's execution, started before any is read: each settles on the clock the
/// service owes it, so the rows settle together rather than one after another.
async fn started(emulator: &Emulator, label: &str, expressions: &[&str]) -> Vec<String> {
    let text = input().to_string();
    let mut started = Vec::with_capacity(expressions.len());
    for (index, expression) in expressions.iter().enumerate() {
        let definition = producing(json!(format!("{{% {expression} %}}")));
        let machine = create_machine(emulator, &format!("{label}-{index}"), &definition).await;
        started.push(start_execution(emulator, &machine, "only", &text).await);
    }
    started
}

/// A function the language declares a pattern parameter on is EVALUATED over a
/// regular-expression literal, and computes what the language defines it as.
///
/// Rows vary along the function, along the shapes a pattern is written in (a literal
/// character, a class, a flag, an anchor, a captured group, a repetition) and along what
/// the subject carries — including a subject that is empty and one written outside the
/// basic plane.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pattern_function_is_evaluated_over_a_regular_expression_literal() {
    // (case, the expression the Output is, the value it must produce)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a subject the pattern is found in",
            "$contains($states.input.word, /b/)",
            json!(true),
        ),
        (
            "a subject the pattern is not found in",
            "$contains($states.input.word, /z/)",
            json!(false),
        ),
        (
            "any character at all",
            "$contains($states.input.word, /./)",
            json!(true),
        ),
        ("an empty subject", "$contains('', /./)", json!(false)),
        (
            "a subject written outside the basic plane",
            "$contains('a😀c', /😀/)",
            json!(true),
        ),
        (
            "a pattern matched without regard to case",
            "$contains('ABC', /b/i)",
            json!(true),
        ),
        (
            "an anchor the subject meets",
            "$contains($states.input.word, /^a/)",
            json!(true),
        ),
        (
            "an anchor the subject does not meet",
            "$contains($states.input.word, /^b/)",
            json!(false),
        ),
        (
            "a repetition over a subject that nearly matches it",
            "$contains('aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!', /^(a+)+b$/)",
            json!(false),
        ),
        (
            "the occurrence a match reports",
            "$match('abcb', /b/)",
            json!([
                { "match": "b", "index": 1, "groups": [] },
                { "match": "b", "index": 3, "groups": [] }
            ]),
        ),
        (
            "the group a match captures",
            "$match($states.input.word, /a(b)c/).groups",
            json!(["b"]),
        ),
        (
            "the substrings a split at a pattern produces",
            "$split('a1b2c', /[0-9]/)",
            json!(["a", "b", "c"]),
        ),
        (
            "a replacement made at a pattern",
            "$replace($states.input.word, /b/, 'x')",
            json!("axc"),
        ),
        (
            "a replacement writing the group it captured",
            "$replace($states.input.word, /a(b)c/, '[$1]')",
            json!("[b]"),
        ),
        (
            "as many replacements as the call allows",
            "$replace('abab', /a/, 'x', 1)",
            json!("xbab"),
        ),
    ];

    let emulator = Emulator::new();
    let expressions: Vec<&str> = rows.iter().map(|(_, expression, _)| *expression).collect();
    let executions = started(&emulator, "pattern", &expressions).await;

    for ((case, expression, expected), execution) in rows.iter().zip(executions) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected {expression} to evaluate, got {described:?}"
        );
        let produced = output_of(&described);
        assert_eq!(
            &produced, expected,
            "case {case:?}: expected {expected}, got {produced}"
        );
    }
}

/// The functions this service's own API documents beside the language's library compute
/// their values inside a state's expressions.
///
/// Rows vary along the function and the shapes each is defined over: the algorithms a
/// digest is taken under, the documents a text spells, the batches an array is cut into,
/// and the sequences a range builds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_provided_function_is_evaluated_inside_a_state() {
    // (case, the expression the Output is, the value it must produce)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            // The published digest of this text under each algorithm.
            "a digest under MD5",
            "$hash($states.input.word, 'MD5')",
            json!("900150983cd24fb0d6963f7d28e17f72"),
        ),
        (
            "a digest under SHA-1",
            "$hash($states.input.word, 'SHA-1')",
            json!("a9993e364706816aba3e25717850c26c9cd0d89d"),
        ),
        (
            "a digest under SHA-256",
            "$hash($states.input.word, 'SHA-256')",
            json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        ),
        (
            "a digest under SHA-512",
            "$hash($states.input.word, 'SHA-512')",
            json!(
                "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836b\
                 a3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
            ),
        ),
        (
            "the document a text in the execution's own input spells",
            "$parse($states.input.text)",
            json!({ "sku": "A-17", "count": 2 }),
        ),
        (
            "a member of that document",
            "$parse($states.input.text).sku",
            json!("A-17"),
        ),
        (
            "the batches an array is cut into",
            "$partition($states.input.nums, 2)",
            json!([[1, 2], [3, 4], [5]]),
        ),
        (
            "a batch larger than the members",
            "$partition($states.input.nums, 99)",
            json!([[1, 2, 3, 4, 5]]),
        ),
        ("an ascending sequence", "$range(0, 3, 1)", json!([0, 1, 2, 3])),
        ("a descending sequence", "$range(3, 1, -1)", json!([3, 2, 1])),
        (
            // A range that comes to one number is a sequence of one, which reads as that
            // number.
            "a sequence of one member",
            "$range(2, 2, 1)",
            json!(2),
        ),
        (
            "a sequence whose step overshoots its bound",
            "$range(0, 5, 2)",
            json!([0, 2, 4]),
        ),
        (
            "bounds written with a fraction, which are the whole numbers below them",
            "$range(0.9, 2.5, 1)",
            json!([0, 1, 2]),
        ),
        (
            // The batches drive the iterations of a Map: what is asserted here is that
            // the batching reaches an expression at all, and `Items` is where a
            // definition writes one.
            "the count of the batches a Map would iterate",
            "$count($partition($states.input.nums, 2))",
            json!(3),
        ),
    ];

    let emulator = Emulator::new();
    let expressions: Vec<&str> = rows.iter().map(|(_, expression, _)| *expression).collect();
    let executions = started(&emulator, "provided", &expressions).await;

    for ((case, expression, expected), execution) in rows.iter().zip(executions) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected {expression} to evaluate, got {described:?}"
        );
        let produced = output_of(&described);
        assert_eq!(
            &produced, expected,
            "case {case:?}: expected {expected}, got {produced}"
        );
    }
}

/// A call none of those signatures admits FAILS the execution under the language's own
/// query-evaluation error, rather than being computed over a value of another type.
///
/// Rows vary along the function and along what the call gets wrong: the type of a source,
/// of a bound, of a batch's members; a text that spells no document; an argument a
/// function takes none of.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_no_provided_signature_admits_fails_the_execution() {
    // (case, the expression the Output is)
    let rows: Vec<(&str, &str)> = vec![
        ("a digest of a number", "$hash($states.input.n, 'MD5')"),
        (
            "a digest under an algorithm that is not one",
            "$hash($states.input.word, 'CRC32')",
        ),
        ("a document read from a number", "$parse($states.input.n)"),
        ("a document read from malformed text", "$parse('{oops')"),
        ("batches cut out of a string", "$partition($states.input.word, 2)"),
        ("batches of none", "$partition($states.input.nums, 0)"),
        ("a sequence between textual bounds", "$range('0', 3, 1)"),
        ("a sequence by a step of none", "$range(0, 3, 0)"),
        ("a draw from a textual seed", "$random($states.input.word)"),
        ("an argument handed to $millis", "$millis($states.input.n)"),
        (
            "a subject of a pattern function that is no string",
            "$contains($states.input.n, /b/)",
        ),
    ];

    let emulator = Emulator::new();
    let expressions: Vec<&str> = rows.iter().map(|(_, expression)| *expression).collect();
    let executions = started(&emulator, "refused", &expressions).await;

    for ((case, expression), execution) in rows.iter().zip(executions) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: expected {expression} to fail the execution, got {described:?}"
        );
        assert_eq!(
            described.get("error").and_then(Value::as_str),
            Some(QUERY_EVALUATION_ERROR),
            "case {case:?}: expected {QUERY_EVALUATION_ERROR}, got {described:?}"
        );
        let cause = described
            .get("cause")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            cause.contains(expression),
            "case {case:?}: expected the cause to quote {expression}, got {cause:?}"
        );
    }
}

/// `$random` given a SEED answers the number that seed names in every execution, and an
/// unseeded draw varies: two executions of one seeded expression read one number, and the
/// numbers an unseeded expression reads are not all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_seeded_draw_repeats_across_executions() {
    let emulator = Emulator::new();
    let text = input().to_string();
    // Two seeds and the unseeded form, each drawn in several executions of ONE state
    // machine, which is what two runs of a definition do.
    let seeded = create_machine(
        &emulator,
        "random-seeded",
        &producing(json!("{% $random(42) %}")),
    )
    .await;
    let zero = create_machine(
        &emulator,
        "random-zero",
        &producing(json!("{% $random(0) %}")),
    )
    .await;
    let unseeded = create_machine(
        &emulator,
        "random-unseeded",
        &producing(json!("{% $random() %}")),
    )
    .await;

    let mut runs = Vec::new();
    for (label, machine) in [("seeded", &seeded), ("zero", &zero), ("unseeded", &unseeded)] {
        for run in 0..4 {
            runs.push((
                label,
                start_execution(&emulator, machine, &format!("{label}-{run}"), &text).await,
            ));
        }
    }

    let mut drawn: Vec<(&str, f64)> = Vec::with_capacity(runs.len());
    for (label, execution) in runs {
        let described = settled_execution(&emulator, label, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {label:?}: expected the draw to evaluate, got {described:?}"
        );
        let produced = output_of(&described);
        let number = produced
            .as_f64()
            .unwrap_or_else(|| panic!("case {label:?}: expected a number, got {produced}"));
        assert!(
            (0.0..1.0).contains(&number),
            "case {label:?}: expected a number in [0, 1), got {number}"
        );
        drawn.push((label, number));
    }

    for label in ["seeded", "zero"] {
        let of_seed: Vec<f64> = drawn
            .iter()
            .filter(|(drawn, _)| *drawn == label)
            .map(|(_, number)| *number)
            .collect();
        assert!(
            of_seed.iter().all(|number| *number == of_seed[0]),
            "case {label:?}: a seeded draw must repeat across executions, got {of_seed:?}"
        );
    }
    let seeded_values: Vec<f64> = drawn
        .iter()
        .filter(|(label, _)| *label == "seeded")
        .map(|(_, number)| *number)
        .collect();
    let zero_values: Vec<f64> = drawn
        .iter()
        .filter(|(label, _)| *label == "zero")
        .map(|(_, number)| *number)
        .collect();
    assert_ne!(
        seeded_values[0], zero_values[0],
        "two seeds must name two numbers, got {seeded_values:?} and {zero_values:?}"
    );
    let unseeded_values: Vec<f64> = drawn
        .iter()
        .filter(|(label, _)| *label == "unseeded")
        .map(|(_, number)| *number)
        .collect();
    assert!(
        unseeded_values
            .iter()
            .any(|number| *number != unseeded_values[0]),
        "an unseeded draw must vary across executions, got {unseeded_values:?}"
    );
}

/// The functions that read an instant are read as the language declares them: `$now`
/// FORMATS the execution's own instant by the picture it is given, and `$toMillis` reads a
/// timestamp by the picture it is given.
///
/// What the instant IS is the execution's own clock, which no test of this suite fixes, so
/// each row asserts the SHAPE the picture describes rather than one instant: a formatted
/// date read back by `$toMillis` is the same instant the unformatted one names, which is
/// what the picture has to have been applied for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_instant_functions_are_read_as_the_language_declares_them() {
    // (case, the expression the Output is, the value it must produce)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            // The picture names the date of the instant, and the instant's own
            // milliseconds name the same date: the two are compared inside the
            // expression, so nothing here depends on which instant the run stands at.
            "a picture naming the date of the instant",
            "$now('[Y0001]-[M01]-[D01]') = $substring($now(), 0, 10)",
            json!(true),
        ),
        (
            "a picture naming the year of the instant",
            "$now('[Y0001]') = $substring($now(), 0, 4)",
            json!(true),
        ),
        (
            "a picture naming a time of day",
            "$now('[H01]:[m01]:[s01]') = $substring($now(), 11, 8)",
            json!(true),
        ),
        (
            // One instant is used for the whole expression, so a picture read twice in
            // it reads one value.
            "the same picture read twice in one expression",
            "$now('[Y0001]-[M01]-[D01]') = $now('[Y0001]-[M01]-[D01]')",
            json!(true),
        ),
        (
            "an instant read back from the milliseconds it was taken at",
            "$millis() = $toMillis($now())",
            json!(true),
        ),
        (
            "a timestamp read by the picture it is written by",
            "$toMillis($states.input.day, '[D01]/[M01]/[Y0001]')",
            json!(1_586_736_000_000_i64),
        ),
        (
            "a timestamp whose picture names a time of day as well",
            "$toMillis('2020-04-13 06:30', '[Y0001]-[M01]-[D01] [H01]:[m01]')",
            json!(1_586_759_400_000_i64),
        ),
        (
            "the date a picture writes that timestamp's instant as",
            "$fromMillis($toMillis($states.input.day, '[D01]/[M01]/[Y0001]'), \
             '[Y0001]-[M01]-[D01]')",
            json!("2020-04-13"),
        ),
    ];

    let emulator = Emulator::new();
    let expressions: Vec<&str> = rows.iter().map(|(_, expression, _)| *expression).collect();
    let executions = started(&emulator, "instant", &expressions).await;

    for ((case, expression, expected), execution) in rows.iter().zip(executions) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected {expression} to evaluate, got {described:?}"
        );
        let produced = output_of(&described);
        assert_eq!(
            &produced, expected,
            "case {case:?}: expected {expected}, got {produced}"
        );
    }
}

/// An instant is WRITTEN as the literal text of the picture the call gives it, with every
/// component marker that text carries replaced by the component it marks — so a picture
/// carrying no marker is that text itself, and a picture carrying no text at all is written
/// as no text; only a call giving NO picture is written in the ISO 8601 form.
///
/// Rows span what a picture carries (no text at all, literal text and no marker, markers
/// between literal text written outside ASCII, a marker for the zone), the two functions
/// that write an instant (`$now`, over the execution's own clock, and `$fromMillis`, over an
/// instant the expression fixes), and the call that gives no picture.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_instant_is_written_as_the_literal_text_of_its_picture() {
    // The instant the fixed rows write: 2020-04-13T00:00:00.000Z, and one carrying a time
    // of day with a millisecond fraction, 2020-04-13T06:30:00.820Z.
    const MIDNIGHT: i64 = 1_586_736_000_000;
    const AFTERNOON: i64 = 1_586_759_400_820;
    // (case, the expression the Output is, the value it must produce)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "the execution's own instant by a picture carrying no text",
            "$now('')".to_string(),
            json!(""),
        ),
        (
            "the same, written in a zone of its own",
            "$now('', '-0500')".to_string(),
            json!(""),
        ),
        (
            "the instant the run was sampled at, by a picture carrying no text",
            "$fromMillis($millis(), '')".to_string(),
            json!(""),
        ),
        (
            "a fixed instant by a picture carrying no text",
            format!("$fromMillis({MIDNIGHT}, '')"),
            json!(""),
        ),
        (
            "a picture carrying literal text and no marker",
            format!("$fromMillis({MIDNIGHT}, '\u{2014}')"),
            json!("\u{2014}"),
        ),
        (
            "a picture whose markers name the date",
            format!("$fromMillis({MIDNIGHT}, '[Y0001]-[M01]-[D01]')"),
            json!("2020-04-13"),
        ),
        (
            "a picture whose literal text is written outside ASCII",
            format!("$fromMillis({MIDNIGHT}, '[Y0001]\u{5E74}[M01]\u{6708}[D01]\u{65E5}')"),
            json!("2020\u{5E74}04\u{6708}13\u{65E5}"),
        ),
        (
            "a picture naming the seconds and not the milliseconds",
            format!("$fromMillis({AFTERNOON}, '[Y0001]-[M01]-[D01]T[H01]:[m01]:[s01]Z')"),
            json!("2020-04-13T06:30:00Z"),
        ),
        (
            "a picture naming the zone the instant is written in",
            format!("$fromMillis({MIDNIGHT}, '[Z01:01]', '-0500')"),
            json!("-05:00"),
        ),
        (
            "a call giving no picture at all, which is the ISO 8601 form",
            format!("$fromMillis({MIDNIGHT})"),
            json!("2020-04-13T00:00:00.000Z"),
        ),
    ];

    let emulator = Emulator::new();
    let expressions: Vec<&str> = rows
        .iter()
        .map(|(_, expression, _)| expression.as_str())
        .collect();
    let executions = started(&emulator, "written", &expressions).await;

    for ((case, expression, expected), execution) in rows.iter().zip(executions) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected {expression} to evaluate, got {described:?}"
        );
        let produced = output_of(&described);
        assert_eq!(
            &produced, expected,
            "case {case:?}: expected {expected}, got {produced}"
        );
    }
}

/// `$distinct` keeps the first occurrence of each value by deep equality, with no type
/// coerced to another, and answers an argument that is no array unchanged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn distinct_keeps_the_first_of_each_deeply_equal_value() {
    // (case, the expression the Output is, the value it must produce)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "repeated numbers",
            "$distinct([1, 1, 2])",
            json!([1, 2]),
        ),
        (
            "a number and the string spelling it",
            "$distinct([1, '1'])",
            json!([1, "1"]),
        ),
        (
            "objects whose pairs are written in two orders",
            "$distinct([{'a': 1, 'b': 2}, {'b': 2, 'a': 1}])",
            json!([{ "a": 1, "b": 2 }]),
        ),
        (
            "the members of the execution's own input, repeated",
            "$distinct($append($states.input.nums, $states.input.nums))",
            json!([1, 2, 3, 4, 5]),
        ),
        ("no members at all", "$distinct([])", json!([])),
        (
            "a string, which is no array",
            "$distinct('banana')",
            json!("banana"),
        ),
    ];

    let emulator = Emulator::new();
    let expressions: Vec<&str> = rows.iter().map(|(_, expression, _)| *expression).collect();
    let executions = started(&emulator, "distinct", &expressions).await;

    for ((case, expression, expected), execution) in rows.iter().zip(executions) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected {expression} to evaluate, got {described:?}"
        );
        let produced = output_of(&described);
        assert_eq!(
            &produced, expected,
            "case {case:?}: expected {expected}, got {produced}"
        );
    }
}
