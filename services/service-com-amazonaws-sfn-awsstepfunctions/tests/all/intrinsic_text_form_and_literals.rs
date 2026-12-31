// SPDX-License-Identifier: CC0-1.0

//! What an intrinsic function makes of the VALUES and the TEXT it is handed, driven end
//! to end over this service's own wire protocol.
//!
//! The rules under test, one table each:
//!
//! * `States.Format` and `States.Hash` read a value through the service's own TEXT form
//!   of it — a string is the characters it holds, an object is its members written
//!   `name=value` between braces, and every other value is its JSON text — and a template
//!   that is not a string is rendered as JSON text before the placeholder count is
//!   judged;
//! * an intrinsic argument LITERAL carries the escape sequences `\'`, `\{`, `\}` and `\\`
//!   as written, and only `States.Format` consumes them — in its template and in the
//!   literals it interpolates;
//! * `States.Base64Decode` skips every character outside the Base64 alphabet;
//! * `States.ArrayContains` compares documents as they are WRITTEN, so an object whose
//!   members are in another order is not the value looked for;
//! * `States.MathRandom` truncates its bounds toward zero and takes a NUMBER as its
//!   optional seed;
//! * a payload template evaluates every path-bearing member it carries, however many
//!   there are;
//! * `States.StringToJson` keeps the digits a number of its document was written with,
//!   and the LAST of two members of the same name.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`) is
//! `state_machine_lifecycle`'s; `tests/all/main.rs` picks this file up, so it is reached
//! through `crate::state_machine_lifecycle`.

use serde_json::{json, Map, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, Emulator,
};

/// The state every definition here evaluates its invocation in.
const STATE: &str = "Evaluate";

/// A one-state definition whose `Pass` state builds `parameters`.
fn pass_definition(parameters: Value) -> String {
    json!({
        "StartAt": STATE,
        "States": { STATE: { "Type": "Pass", "Parameters": parameters, "End": true } },
    })
    .to_string()
}

/// A definition whose single built member is `invocation`, under the key `out`.
fn one_member_definition(invocation: &str) -> String {
    pass_definition(json!({ "out.$": invocation }))
}

/// Start one execution per row and answer each row's settled `DescribeExecution`.
///
/// Every row is started before any is waited for, so the outcomes the clock owes them
/// become due together; each wait is for the CONDITION the execution leaving `RUNNING`
/// is, under the harness's own generous deadline, so nothing here depends on how fast the
/// host runs.
async fn settled_rows(emulator: &Emulator, prefix: &str, rows: &[(String, String)]) -> Vec<Value> {
    let mut started = Vec::with_capacity(rows.len());
    for (index, (definition, input)) in rows.iter().enumerate() {
        let machine = create_machine(emulator, &format!("{prefix}-{index}"), definition).await;
        started.push(start_execution(emulator, &machine, "only", input).await);
    }
    let mut settled = Vec::with_capacity(started.len());
    for (index, execution) in started.iter().enumerate() {
        settled.push(settled_execution(emulator, &format!("{prefix}-{index}"), execution).await);
    }
    settled
}

/// The `output` TEXT of an execution that must have SUCCEEDED, exactly as the service
/// reports it.
fn succeeded_output_text(case: &str, described: &Value) -> String {
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected SUCCEEDED, got {described:?}"
    );
    described
        .get("output")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an output in {described:?}"))
        .to_string()
}

/// The `output` document of an execution that must have SUCCEEDED.
fn succeeded_output(case: &str, described: &Value) -> Value {
    serde_json::from_str(&succeeded_output_text(case, described)).expect("the output is JSON")
}

/// The single built member of an execution that must have SUCCEEDED.
fn succeeded_member(case: &str, described: &Value) -> Value {
    let output = succeeded_output(case, described);
    output
        .get("out")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an 'out' member in {output}"))
}

/// Assert that an execution FAILED with the ASL runtime error, carrying a cause that
/// names `names`.
fn failed_naming(case: &str, described: &Value, names: &str) {
    assert_eq!(
        (
            described.get("status").and_then(Value::as_str),
            described.get("error").and_then(Value::as_str),
        ),
        (Some("FAILED"), Some("States.Runtime")),
        "case {case:?}: expected FAILED with States.Runtime, got {described:?}"
    );
    let cause = described.get("cause").and_then(Value::as_str).unwrap_or("");
    assert!(
        cause.contains(names),
        "case {case:?}: expected a cause naming {names:?}, got {cause:?}"
    );
}

// ---------------------------------------------------------------------------
// The text form a value is interpolated and digested through
// ---------------------------------------------------------------------------

/// `States.Format` inserts an argument as the service's own TEXT form of the value it
/// carries: a string by the characters it holds, an object by its members written
/// `name=value` between braces and separated by `, `, and every other value by its JSON
/// text — which is what an array nested inside such an object is written as too.
///
/// The rows differ along the argument's TYPE (string, number, flag, null, array, object),
/// along what an object's members hold (a string, a null, a number, a nested array, a
/// nested object), along the member COUNT (none, one, several) and along the nesting
/// (flat, one level, two).
#[tokio::test]
async fn states_format_inserts_a_value_as_the_services_text_form_of_it() {
    // (case, the value the document carries, the text it is interpolated as)
    let cases: Vec<(&str, Value, &str)> = vec![
        ("a string is inserted bare", json!("it's"), "it's"),
        ("a whole number", json!(7), "7"),
        ("a fractional number", json!(1.5), "1.5"),
        ("a flag", json!(true), "true"),
        ("a null", Value::Null, "null"),
        ("an array is its JSON text", json!([1, "t-1"]), "[1,\"t-1\"]"),
        ("the empty array", json!([]), "[]"),
        ("the empty object", json!({}), "{}"),
        (
            "an object is its members written name=value",
            json!({ "k": "w09", "n": Value::Null }),
            "{k=w09, n=null}",
        ),
        (
            "an object whose member is an array keeps that array's JSON quoting",
            json!({ "k": [1, "t-07"] }),
            "{k=[1,\"t-07\"]}",
        ),
        (
            "an object whose member is an object is written the same way",
            json!({ "o": { "x": 1 } }),
            "{o={x=1}}",
        ),
        (
            "an object of several members keeps the order the document carries",
            json!({ "b": 2, "a": 1, "c": "z" }),
            "{b=2, a=1, c=z}",
        ),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, value, _)| {
            (
                one_member_definition("States.Format('<{}>', $.value)"),
                json!({ "value": value }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "format-text", &rows).await;
    for ((case, _, text), described) in cases.iter().zip(settled) {
        let built = succeeded_member(case, &described);
        let expected = Value::String(format!("<{text}>"));
        assert_eq!(
            built, expected,
            "case {case:?}: expected {expected}, got {built}"
        );
    }
}

/// `States.Hash` digests that same text form, so a structured argument is digested as the
/// text its members spell rather than as a JSON encoding.
///
/// Each expected digest is computed in the test FROM that text, so the assertion is about
/// which text was hashed rather than about one recorded digest. The rows differ along the
/// value's type and nesting and along the algorithm.
#[tokio::test]
async fn states_hash_digests_the_text_form_of_a_structured_value() {
    // (case, the algorithm, the data, the text whose digest is expected)
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "an object of one string member",
            "MD5",
            json!({ "ledger": "Q3" }),
            "{ledger=Q3}",
        ),
        (
            "the same object under SHA-256",
            "SHA-256",
            json!({ "ledger": "Q3" }),
            "{ledger=Q3}",
        ),
        (
            "an object of several members",
            "SHA-256",
            json!({ "a": 1, "b": Value::Null }),
            "{a=1, b=null}",
        ),
        (
            "an object carrying an array",
            "SHA-512",
            json!({ "ids": [1, 2] }),
            "{ids=[1,2]}",
        ),
        (
            "an array is digested as its JSON text",
            "SHA-256",
            json!([1, "t"]),
            "[1,\"t\"]",
        ),
        (
            "a string is digested as its characters",
            "SHA-1",
            json!("Q3"),
            "Q3",
        ),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, algorithm, data, _)| {
            (
                one_member_definition(&format!("States.Hash($.data, '{algorithm}')")),
                json!({ "data": data }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "hash-text", &rows).await;
    for ((case, algorithm, _, hashed), described) in cases.iter().zip(settled) {
        let digest = digest_of(algorithm, hashed);
        let built = succeeded_member(case, &described);
        assert_eq!(
            built,
            Value::String(digest.clone()),
            "case {case:?}: expected the digest of {hashed:?} ({digest}), got {built}"
        );
    }
}

/// The lowercase hex digest of `text` under one of the algorithms `States.Hash` names,
/// computed here by the same maintained implementations the service reads.
fn digest_of(algorithm: &str, text: &str) -> String {
    use sha2::Digest as _;
    let data = text.as_bytes();
    match algorithm {
        "MD5" => hex::encode(md5::Md5::digest(data)),
        "SHA-1" => hex::encode(sha1::Sha1::digest(data)),
        "SHA-256" => hex::encode(sha2::Sha256::digest(data)),
        "SHA-384" => hex::encode(sha2::Sha384::digest(data)),
        "SHA-512" => hex::encode(sha2::Sha512::digest(data)),
        other => panic!("{other} is not an algorithm States.Hash names"),
    }
}

/// A `States.Format` TEMPLATE that is not a string is rendered as the JSON text of the
/// value it carries, and the template is then PARSED in that text: a call whose arguments
/// are not one per bare `{}` in it is refused for the count, and one whose text leaves a
/// `{` unclosed is refused for the template.
///
/// The rows differ along the template value's type (number, flag, array, object, a string
/// carrying a placeholder) and along whether the argument count matches the placeholders
/// the rendered text carries.
#[tokio::test]
async fn a_format_template_that_is_not_a_string_renders_as_json_text() {
    /// What a call whose arguments are not one per placeholder is refused with.
    const BY_COUNT: &str = "Invalid arguments in States.Format";
    /// What a call whose template leaves a brace unclosed is refused with — an object's
    /// JSON text opens one, so a template read from an object is such a template.
    const BY_TEMPLATE: &str = "Invalid template in States.Format: matching '}' not found for '{'.";

    // (case, the template the document carries, the invocation, the rendered text, or the
    // clause the row must fail naming)
    let cases: Vec<(&str, Value, &str, Result<&str, &str>)> = vec![
        (
            "a number template renders as its digits",
            json!(7),
            "States.Format($.template)",
            Ok("7"),
        ),
        (
            "a flag template",
            json!(true),
            "States.Format($.template)",
            Ok("true"),
        ),
        (
            "an array template renders as JSON text",
            json!([1, "t"]),
            "States.Format($.template)",
            Ok("[1,\"t\"]"),
        ),
        (
            "an object template opens a brace its text never closes",
            json!({ "line": 1 }),
            "States.Format($.template)",
            Err(BY_TEMPLATE),
        ),
        (
            "a number template given an argument it has no placeholder for",
            json!(7),
            "States.Format($.template, $.template)",
            Err(BY_COUNT),
        ),
        (
            "an object template given an argument it has no placeholder for",
            json!({ "line": 1 }),
            "States.Format($.template, $.template)",
            Err(BY_TEMPLATE),
        ),
        (
            "a string template still renders its bare placeholders",
            json!("count: {}"),
            "States.Format($.template, $.template)",
            Ok("count: count: {}"),
        ),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, template, invocation, _)| {
            (
                one_member_definition(invocation),
                json!({ "template": template }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "format-template", &rows).await;
    for ((case, _, _, rendered), described) in cases.iter().zip(settled) {
        match rendered {
            Ok(text) => {
                let built = succeeded_member(case, &described);
                assert_eq!(
                    built,
                    Value::String((*text).to_string()),
                    "case {case:?}: expected {text:?}, got {built}"
                );
            }
            Err(clause) => failed_naming(case, &described, clause),
        }
    }
}

// ---------------------------------------------------------------------------
// The escapes an argument literal carries
// ---------------------------------------------------------------------------

/// An intrinsic argument LITERAL denotes the text the invocation wrote between the
/// quotes, its backslashes included — so a function handed one as DATA is handed the
/// characters as written — while `States.Format` consumes those escapes, both in its
/// template and in a literal it interpolates.
///
/// The rows differ along which function reads the literal (`States.Base64Encode`,
/// `States.Hash`, `States.StringSplit`, `States.Format` as a template and as an
/// argument), along which characters are escaped (`'`, `{`, `}`, `\`) and along how many
/// of them one literal carries.
#[tokio::test]
async fn an_argument_literal_keeps_its_escapes_except_where_format_consumes_them() {
    /// The literal every row below writes, as the definition writes it.
    const WRITTEN: &str = r"it\'s \{x\} and \\ back";
    /// The characters those escapes denote, which is what `States.Format` interpolates.
    const DENOTED: &str = r"it's {x} and \ back";

    // (case, the invocation, the value it must build)
    let cases: Vec<(&str, String, Value)> = vec![
        (
            "Base64Encode encodes the literal as written",
            format!("States.Base64Encode('{WRITTEN}')"),
            Value::String(::aws_smithy_types::base64::encode(WRITTEN)),
        ),
        (
            "Hash digests the literal as written",
            format!("States.Hash('{WRITTEN}', 'SHA-256')"),
            Value::String(digest_of("SHA-256", WRITTEN)),
        ),
        (
            "a literal with one escape is kept as written",
            r"States.Base64Encode('a\\b')".to_string(),
            Value::String(::aws_smithy_types::base64::encode(r"a\\b")),
        ),
        (
            "StringSplit splits the literal as written",
            r"States.StringSplit('a\{b', '{')".to_string(),
            json!(["a\\", "b"]),
        ),
        (
            "Format consumes the escapes of its template",
            format!("States.Format('{WRITTEN}')"),
            Value::String(DENOTED.to_string()),
        ),
        (
            "Format consumes the escapes of a literal it interpolates",
            format!("States.Format('<{{}}>', '{WRITTEN}')"),
            Value::String(format!("<{DENOTED}>")),
        ),
        (
            "and a nested invocation is handed the literal as written",
            format!("States.Format('{{}}', States.Base64Encode('{WRITTEN}'))"),
            Value::String(::aws_smithy_types::base64::encode(WRITTEN)),
        ),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, invocation, _)| (one_member_definition(invocation), "{}".to_string()))
        .collect();
    let settled = settled_rows(&emulator, "literal", &rows).await;
    for ((case, _, expected), described) in cases.iter().zip(settled) {
        let built = succeeded_member(case, &described);
        assert_eq!(
            &built, expected,
            "case {case:?}: expected {expected}, got {built}"
        );
    }
}

// ---------------------------------------------------------------------------
// States.Base64Decode over text the alphabet does not spell
// ---------------------------------------------------------------------------

/// `States.Base64Decode` SKIPS every character outside the Base64 alphabet, so wrapped
/// text — broken across lines, spaced, or carrying a stray character — decodes to what the
/// alphabet's own characters of it spell.
///
/// The rows differ along the class of the characters outside the alphabet (none, a
/// punctuation mark, a line break, a space, a tab, several of them) and along where in the
/// text they sit.
#[tokio::test]
async fn states_base64_decode_skips_characters_outside_the_alphabet() {
    /// What every row below decodes to: `U3RlcA==` is the encoding of this text.
    const DECODED: &str = "Step";

    // (case, the text the document carries)
    let cases: Vec<(&str, &str)> = vec![
        ("the encoding itself", "U3RlcA=="),
        ("a stray punctuation mark inside it", "U3R*lcA=="),
        ("a line break inside it", "U3Rl\r\ncA=="),
        ("a space inside it", "U3Rl cA=="),
        ("a tab inside it", "U3Rl\tcA=="),
        ("whitespace around it", "  U3RlcA==\n"),
        ("several strays at once", "U3-R*l c\nA=="),
        ("the text wrapped every two characters", "U3\nRl\ncA\n=="),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, text)| {
            (
                one_member_definition("States.Base64Decode($.text)"),
                json!({ "text": text }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "decode", &rows).await;
    for ((case, text), described) in cases.iter().zip(settled) {
        let built = succeeded_member(case, &described);
        assert_eq!(
            built,
            Value::String(DECODED.to_string()),
            "case {case:?}: expected {text:?} to decode to {DECODED:?}, got {built}"
        );
    }
}

// ---------------------------------------------------------------------------
// States.ArrayContains compares documents as they are written
// ---------------------------------------------------------------------------

/// `States.ArrayContains` answers whether the array carries the value as a DOCUMENT: the
/// same scalars, the same array elements in the same order, and the same object members in
/// the same ORDER — so an object whose members are written in another order is not the
/// value looked for.
///
/// The rows differ along the looked-for value's type (null, string, array, object), along
/// where the ordering differs (the top level, a nested object, a nested array), along the
/// element count (none, one, several) and along the case of the strings.
#[tokio::test]
async fn states_array_contains_compares_documents_as_they_are_written() {
    // (case, the array, the value looked for, whether the array carries it)
    let cases: Vec<(&str, Value, Value, bool)> = vec![
        ("a null among nulls", json!([Value::Null]), Value::Null, true),
        ("the empty string among strings", json!(["", "a"]), json!(""), true),
        ("the empty array among arrays", json!([[], [1]]), json!([]), true),
        ("the empty object among objects", json!([{}, { "a": 1 }]), json!({}), true),
        (
            "an object written in the same member order",
            json!([{ "a": 1, "b": 2 }]),
            json!({ "a": 1, "b": 2 }),
            true,
        ),
        (
            "an object whose members are in another order",
            json!([{ "a": 1, "b": 2 }]),
            json!({ "b": 2, "a": 1 }),
            false,
        ),
        (
            "an object of plain members in another order",
            json!([{ "x": "1", "y": "2" }]),
            json!({ "y": "2", "x": "1" }),
            false,
        ),
        (
            "a NESTED object whose members are in another order",
            json!([{ "o": { "x": 1, "y": 2 } }]),
            json!({ "o": { "y": 2, "x": 1 } }),
            false,
        ),
        (
            "an array of the same elements in the same order",
            json!([[1, 2]]),
            json!([1, 2]),
            true,
        ),
        (
            "an array of the same elements in another order",
            json!([[1, 2]]),
            json!([2, 1]),
            false,
        ),
        ("a string of the same case", json!(["Ab"]), json!("Ab"), true),
        ("a string of another case", json!(["Ab"]), json!("aB"), false),
        ("nothing to look in", json!([]), json!(1), false),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, items, looked_for, _)| {
            (
                one_member_definition("States.ArrayContains($.items, $.value)"),
                json!({ "items": items, "value": looked_for }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "contains", &rows).await;
    for ((case, _, _, carries), described) in cases.iter().zip(settled) {
        let built = succeeded_member(case, &described);
        assert_eq!(
            built,
            Value::Bool(*carries),
            "case {case:?}: expected {carries}, got {built}"
        );
    }
}

// ---------------------------------------------------------------------------
// States.MathRandom's bounds and its seed
// ---------------------------------------------------------------------------

/// `States.MathRandom` reads its bounds as the integers they hold, truncated toward zero,
/// and takes a NUMBER as the optional third argument: a seed of any other type is no
/// argument this function takes, so the execution fails rather than drawing.
///
/// The rows differ along the seed's type (number, fractional number, string, flag, array,
/// object), along whether the bounds are whole or fractional and along their sign.
#[tokio::test]
async fn states_math_random_truncates_its_bounds_and_takes_a_number_seed() {
    /// One row of the table below: the case, the invocation, the seed the document
    /// carries, and the half-open range the draw must fall in — `None` where the
    /// execution must fail instead.
    type RandomRow = (
        &'static str,
        &'static str,
        Value,
        Option<(i64, i64)>,
    );

    let cases: Vec<RandomRow> = vec![
        (
            "a whole seed",
            "States.MathRandom(0, 10, $.seed)",
            json!(42),
            Some((0, 10)),
        ),
        (
            "a fractional seed",
            "States.MathRandom(0, 10, $.seed)",
            json!(42.5),
            Some((0, 10)),
        ),
        (
            "a negative seed",
            "States.MathRandom(0, 10, $.seed)",
            json!(-42),
            Some((0, 10)),
        ),
        (
            "fractional bounds are truncated toward zero",
            "States.MathRandom(0.9, 10.9, $.seed)",
            json!(42),
            Some((0, 10)),
        ),
        (
            "negative fractional bounds are truncated toward zero too",
            "States.MathRandom(-10.9, -0.9, $.seed)",
            json!(42),
            Some((-10, 0)),
        ),
        (
            "a string seed",
            "States.MathRandom(0, 10, $.seed)",
            json!("42"),
            None,
        ),
        (
            "a flag seed",
            "States.MathRandom(0, 10, $.seed)",
            json!(true),
            None,
        ),
        (
            "an array seed",
            "States.MathRandom(0, 10, $.seed)",
            json!([42]),
            None,
        ),
        (
            "an object seed",
            "States.MathRandom(0, 10, $.seed)",
            json!({ "seed": 42 }),
            None,
        ),
        (
            "a seed the document carries no value for",
            "States.MathRandom(0, 10, $.missing)",
            json!(42),
            None,
        ),
        (
            "bounds that truncate to the same integer",
            "States.MathRandom(1.2, 1.8, $.seed)",
            json!(42),
            None,
        ),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, invocation, seed, _)| {
            (
                one_member_definition(invocation),
                json!({ "seed": seed }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "random", &rows).await;
    for ((case, _, _, range), described) in cases.iter().zip(settled) {
        match range {
            Some((low, high)) => {
                let built = succeeded_member(case, &described);
                let drawn = built
                    .as_i64()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a drawn integer, got {built}"));
                assert!(
                    (*low..*high).contains(&drawn),
                    "case {case:?}: expected a draw in [{low}, {high}), got {drawn}"
                );
            }
            None => failed_naming(case, &described, "States.MathRandom"),
        }
    }
}

// ---------------------------------------------------------------------------
// A payload template's path-bearing members
// ---------------------------------------------------------------------------

/// A payload template evaluates EVERY path-bearing member it declares: what bounds one is
/// the document it builds, not a count of its members, so a state that projects a wide
/// record runs.
///
/// The rows differ along how many `"<name>.$"` members the template carries — far more
/// than the 64 a template used to be held to, and either side of that figure — and along
/// what those members evaluate (a path, an intrinsic invocation).
#[tokio::test]
async fn a_payload_template_evaluates_every_path_bearing_member_it_carries() {
    // (case, how many members the template carries)
    let cases: Vec<(&str, usize)> = vec![
        ("one member", 1),
        ("sixty-four members", 64),
        ("sixty-five members", 65),
        ("two hundred members", 200),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, members)| {
            let mut parameters = Map::new();
            for member in 0..*members {
                // Every other member is an intrinsic invocation rather than a path, so
                // the count covers both kinds of expression a template may carry.
                let (name, expression) = match member % 2 {
                    0 => (format!("p{member}"), "$.n".to_string()),
                    _ => (
                        format!("i{member}"),
                        "States.MathRandom(0, 10, 7)".to_string(),
                    ),
                };
                parameters.insert(format!("{name}.$"), Value::String(expression));
            }
            (
                pass_definition(Value::Object(parameters)),
                json!({ "n": 7 }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "wide", &rows).await;
    for ((case, members), described) in cases.iter().zip(settled) {
        let output = succeeded_output(case, &described);
        let built = output.as_object().map(Map::len).unwrap_or_default();
        assert_eq!(
            built, *members,
            "case {case:?}: expected {members} built members, got {built} in {output}"
        );
        for member in (0..*members).step_by(2) {
            let held = output.get(format!("p{member}"));
            assert_eq!(
                held,
                Some(&json!(7)),
                "case {case:?}: expected the member 'p{member}' to carry 7, got {held:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// States.StringToJson's numbers and its duplicate members
// ---------------------------------------------------------------------------

/// `States.StringToJson` reads the document its argument holds with the digits each of its
/// numbers was WRITTEN with — an integer past a binary double's 53 bits included — and
/// keeps the LAST of two members written under the same name.
///
/// The rows differ along how far past that bound the integer is (inside it, one past it, a
/// 30-digit integer), along its sign, along where in the document it sits (a bare scalar,
/// a member, an array element) and along whether the document writes a member twice.
///
/// The output is asserted on as the TEXT the service reports, because parsing it here
/// would round the very digits under test.
#[tokio::test]
async fn states_string_to_json_keeps_the_digits_and_the_last_duplicate_member() {
    /// The integers a binary double holds exactly stop here (2^53).
    const EXACT_TO: &str = "9007199254740992";
    /// The first integer past it, which a double rounds to the one below.
    const PAST_IT: &str = "9007199254740993";
    /// Far past it: the digits an id or an amount can carry.
    const THIRTY_DIGITS: &str = "123456789012345678901234567890";

    // (case, the text the document carries, the output text the run reports)
    let cases: Vec<(&str, String, String)> = vec![
        (
            "a 30-digit integer as a bare scalar",
            THIRTY_DIGITS.to_string(),
            format!("{{\"out\":{THIRTY_DIGITS}}}"),
        ),
        (
            "the integer a double is still exact to",
            EXACT_TO.to_string(),
            format!("{{\"out\":{EXACT_TO}}}"),
        ),
        (
            "the first integer past that bound",
            PAST_IT.to_string(),
            format!("{{\"out\":{PAST_IT}}}"),
        ),
        (
            "a negative 30-digit integer",
            format!("-{THIRTY_DIGITS}"),
            format!("{{\"out\":-{THIRTY_DIGITS}}}"),
        ),
        (
            "a wide integer written as a member",
            format!("{{\"id\":{THIRTY_DIGITS}}}"),
            format!("{{\"out\":{{\"id\":{THIRTY_DIGITS}}}}}"),
        ),
        (
            "two wide integers written as array elements",
            format!("[{THIRTY_DIGITS},{PAST_IT}]"),
            format!("{{\"out\":[{THIRTY_DIGITS},{PAST_IT}]}}"),
        ),
        (
            "a member written twice keeps the last value",
            r#"{"k":1,"k":2}"#.to_string(),
            "{\"out\":{\"k\":2}}".to_string(),
        ),
        (
            "a member written twice, the last carrying a wide integer",
            format!("{{\"k\":1,\"k\":{THIRTY_DIGITS}}}"),
            format!("{{\"out\":{{\"k\":{THIRTY_DIGITS}}}}}"),
        ),
        (
            // Nothing was lost, so there is nothing to put back: a signed zero is the
            // number zero, and that is the figure reported.
            "a signed zero is the number zero",
            "-0".to_string(),
            "{\"out\":0}".to_string(),
        ),
        (
            "a whole number this process would otherwise write in exponent form",
            "100000000000000000000".to_string(),
            "{\"out\":100000000000000000000}".to_string(),
        ),
        (
            "a wide integer beside a signed zero",
            format!("{{\"id\":{THIRTY_DIGITS},\"signed\":-0}}"),
            format!("{{\"out\":{{\"id\":{THIRTY_DIGITS},\"signed\":0}}}}"),
        ),
    ];

    let emulator = Emulator::new();
    let rows: Vec<(String, String)> = cases
        .iter()
        .map(|(_, text, _)| {
            (
                one_member_definition("States.StringToJson($.text)"),
                json!({ "text": text }).to_string(),
            )
        })
        .collect();
    let settled = settled_rows(&emulator, "parse", &rows).await;
    for ((case, _, expected), described) in cases.iter().zip(settled) {
        let reported = succeeded_output_text(case, &described);
        assert_eq!(
            &reported, expected,
            "case {case:?}: expected the output {expected:?}, got {reported:?}"
        );
    }
}
