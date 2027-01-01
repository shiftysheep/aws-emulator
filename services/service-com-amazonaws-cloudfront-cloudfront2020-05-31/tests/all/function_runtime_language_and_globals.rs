// SPDX-License-Identifier: CC0-1.0

//! What the stored RUNTIME decides about the code it runs: the language version it is read in
//! and the globals it is prepared with — end to end over HTTP.
//!
//! **The rules under test.**
//!
//! 1. `FunctionConfig$Runtime` is the enum `FunctionRuntime`, whose two values
//!    (`smithy_query(query="shape",shape="FunctionRuntime")`) are different RUNTIMES: the later
//!    one provides the `Buffer` built-in, over which the bytes of a string are the bytes of the
//!    encoding that string is written in (so a buffer's `length` is a byte count) and those
//!    bytes are read back under any encoding the runtime names, and the earlier one provides no
//!    such global — so the same statement that computes an encoding under the later runtime is a
//!    read of something that does not exist under the earlier one.
//! 2. The later runtime also reads a LATER LANGUAGE: code written with the `async`/`await` form
//!    runs under it, and the same code stored against the earlier runtime does not parse there —
//!    the run is reported as the parse failing, naming the token the parser stopped at and the
//!    line of the submitted code it is on, with no event object.
//! 3. An algorithm the built-in `crypto` module's `createHash`/`createHmac` does not name is
//!    refused as the KIND of failure it is — a type error naming the algorithm the caller
//!    asked for, verbatim — so code that branches on the kind of error it caught, or reports
//!    which algorithm was refused, reads both off the error.
//! 4. The earlier runtime NAMES an identifier its diagnostic is about the same way wherever the
//!    diagnostic comes from: the identifier in double quotes, followed by the one-based line of
//!    the submitted code it stands on. So a run of code that reads an identifier that runtime
//!    defines nothing for reports `ReferenceError: "<identifier>" is not defined in <line>`,
//!    exactly as a parse that stopped at a token reports that token and its line (rule 2).
//!
//! The rows differ along what each rule generalises over: WHICH encoding a buffer is written in
//! and read back under, which way the conversion goes, which `Buffer` call is made; WHERE in
//! the submitted code the later language's token appears and WHICH of the two tokens it is;
//! WHICH algorithm name is refused, including one differing only in case from a named one; and
//! WHICH identifier is read, WHERE in the code it is read, and what else of the text spells the
//! same word.

use ::serde_json::Value as Json;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer, Node};
use crate::function_lifecycle::{create_function, Create};
use crate::function_test_run::{test_function, VIEWER_REQUEST_EVENT};

/// The two values `FunctionRuntime` admits, spelled out here so a wrong constant in the crate
/// cannot make these assertions pass.
const RUNTIME_LATER: &str = "cloudfront-js-2.0";
const RUNTIME_EARLIER: &str = "cloudfront-js-1.0";

/// The FIXED part of the error message a test reports for a run that failed — the whole fixed
/// text, as a literal, for the same reason.
const FUNCTION_FAILED_SENTENCE: &str =
    "The CloudFront function associated with the CloudFront distribution is invalid or could \
     not run. ";

/// The document a result reports for a run that returned no event object.
const EMPTY_EVENT_OBJECT: &str = "{}";

/// Where a run's own probe travels back to the test: one header of the request the handler
/// returns, so what is asserted is a value the CODE computed.
const PROBE_HEADER: &str = "/request/headers/x-probe/value";

/// The code every probing row below is wrapped in: `body` computes `probe`, and the handler
/// hands it back on the returned request.
fn program(body: &str) -> String {
    format!(
        "function handler(event) {{\n\
         {body}\
         \x20   var request = event.request;\n\
         \x20   request.headers['x-probe'] = {{ value: String(probe) }};\n\
         \x20   return request;\n\
         }}\n"
    )
}

/// What one run reported: both halves of the result, which every served test carries.
struct Ran {
    error: String,
    output: String,
}

/// Create the function `name` with `code` against `runtime`, test it over the viewer-request
/// event object, and answer what the result reported.
async fn ran(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    runtime: &'static str,
    code: &str,
) -> Ran {
    let create = Create {
        case: "a function whose runtime is under test",
        name: name.to_string(),
        comment: "runs under test".to_string(),
        runtime,
        code: code.as_bytes().to_vec(),
        associations: Vec::new(),
        tags: Vec::new(),
    };
    let created = create_function(router, &create.xml()).await;
    assert_eq!(
        created.status, 201,
        "case {case}: the create must answer HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let etag = created.header("etag").to_string();
    let answer = test_function(router, name, None, VIEWER_REQUEST_EVENT.as_bytes(), &etag).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: a run is answered HTTP 200, got {} with {}",
        answer.status, answer.raw
    );
    Ran {
        error: member(answer.root(), "FunctionErrorMessage", case, &answer),
        output: member(answer.root(), "FunctionOutput", case, &answer),
    }
}

/// One member of the `TestResult` document, or a panic naming the case: both members this suite
/// reads are present on every result that is served at all.
fn member(result: &Node, name: &str, case: &str, answer: &Answer) -> String {
    result
        .text_at(name)
        .unwrap_or_else(|| panic!("case {case}: the result carries no {name}: {}", answer.raw))
        .to_string()
}

/// The probe the run handed back, read off the event object it returned.
fn probe(run: &Ran, case: &str) -> String {
    let document: Json = ::serde_json::from_str(&run.output).unwrap_or_else(|error| {
        panic!(
            "case {case}: expected the returned event object, got {:?} ({error})",
            run.output
        )
    });
    document
        .pointer(PROBE_HEADER)
        .and_then(Json::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the returned event object carries no probe at {PROBE_HEADER}: {}",
                run.output
            )
        })
        .to_string()
}

/// Every encoding a buffer is written in and read back under, with the value the run must
/// compute — the rows of rule 1.
///
/// (the case, the body computing `probe`, the text the probe must be).
fn buffer_table() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "the byte count of ASCII text",
            "\x20   var probe = Buffer.from('abc', 'utf8').length;\n",
            "3",
        ),
        (
            // Two bytes for the accented letter, three for the currency sign: a byte count and
            // not a character count.
            "the byte count of text outside ASCII",
            "\x20   var probe = Buffer.from('\\u00e9\\u20ac', 'utf8').length;\n",
            "5",
        ),
        (
            "the byte count a call states with no encoding",
            "\x20   var probe = Buffer.from('abc').length;\n",
            "3",
        ),
        (
            "utf8 bytes written as base64",
            "\x20   var probe = Buffer.from('hello', 'utf8').toString('base64');\n",
            "aGVsbG8=",
        ),
        (
            "utf8 bytes written as hex",
            "\x20   var probe = Buffer.from('hello', 'utf8').toString('hex');\n",
            "68656c6c6f",
        ),
        (
            "base64 text read back as the string it encodes",
            "\x20   var probe = Buffer.from('aGVsbG8=', 'base64').toString('utf8');\n",
            "hello",
        ),
        (
            "hex text read back as the string it encodes",
            "\x20   var probe = Buffer.from('68656c6c6f', 'hex').toString();\n",
            "hello",
        ),
        (
            "one byte of the buffer",
            "\x20   var probe = Buffer.from('abc', 'utf8')[1];\n",
            "98",
        ),
        (
            "the byte length of text outside ASCII",
            "\x20   var probe = Buffer.byteLength('\\u00e9\\u20ac', 'utf8');\n",
            "5",
        ),
        (
            "two buffers joined",
            "\x20   var probe = Buffer.concat([Buffer.from('ab'), Buffer.from('cd')])\n\
             \x20       .toString('utf8');\n",
            "abcd",
        ),
        (
            "a buffer of zeroed bytes",
            "\x20   var probe = Buffer.alloc(4).toString('hex');\n",
            "00000000",
        ),
        (
            "what a buffer is",
            "\x20   var probe = Buffer.isBuffer(Buffer.from('a'));\n",
            "true",
        ),
    ]
}

/// RULE 1: the later runtime provides `Buffer`, over the bytes of the encoding a string is
/// written in — and the earlier runtime provides no such global, so the same code reports a
/// read of something that does not exist.
#[tokio::test]
async fn the_later_runtime_provides_the_buffer_built_in() {
    let router = emulator();

    for (index, (case, body, expected)) in buffer_table().into_iter().enumerate() {
        let code = program(body);
        let run = ran(
            &router,
            case,
            &format!("buffer_later_{index}"),
            RUNTIME_LATER,
            &code,
        )
        .await;
        assert_eq!(
            run.error, "",
            "case {case}: expected a run that failed at nothing, got {:?}",
            run.error
        );
        let computed = probe(&run, case);
        assert_eq!(
            computed, expected,
            "case {case}: expected the run to compute {expected:?}, got {computed:?}"
        );

        // The SAME code under the earlier runtime: the global is not there, which is what the
        // run reports, and it produced no event object of its own.
        let earlier = ran(
            &router,
            case,
            &format!("buffer_earlier_{index}"),
            RUNTIME_EARLIER,
            &code,
        )
        .await;
        assert_eq!(
            earlier.output, EMPTY_EVENT_OBJECT,
            "case {case}: a run that failed returned no event object, got {:?}",
            earlier.output
        );
        assert_eq!(
            earlier.error,
            format!(
                "{FUNCTION_FAILED_SENTENCE}ReferenceError: \"Buffer\" is not defined in 2"
            ),
            "case {case}: expected the earlier runtime to report Buffer as undefined, got {:?}",
            earlier.error
        );
    }
}

/// Every placement of a later-language token, with the line the parser must report it on — the
/// rows of rule 2.
///
/// (the case, the code, the token, the line it is on).
fn language_table() -> Vec<(&'static str, String, &'static str, usize)> {
    vec![
        (
            "an async handler declared on the first line",
            "async function handler(event) {\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "async",
            1,
        ),
        (
            "an async handler declared after a statement",
            "var held = 1;\n\
             async function handler(event) {\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "async",
            2,
        ),
        (
            "an await before the handler is declared",
            "var pending = Promise.resolve('/old');\n\
             var held = await pending;\n\
             function handler(event) {\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "await",
            2,
        ),
        (
            "an async function the handler awaits",
            "async function resolved(event) {\n\
             \x20   return event.request;\n\
             }\n\
             function handler(event) {\n\
             \x20   return resolved(event);\n\
             }\n"
                .to_string(),
            "async",
            1,
        ),
    ]
}

/// RULE 2: the earlier runtime does not read the later language's tokens — the run reports the
/// parse failing at the first such token, naming it and the line it is on, and returns no event
/// object; the later runtime runs the same code.
#[tokio::test]
async fn the_earlier_runtime_does_not_read_the_later_language() {
    let router = emulator();

    for (index, (case, code, token, line)) in language_table().into_iter().enumerate() {
        let earlier = ran(
            &router,
            case,
            &format!("language_earlier_{index}"),
            RUNTIME_EARLIER,
            &code,
        )
        .await;
        let expected = format!(
            "{FUNCTION_FAILED_SENTENCE}SyntaxError: Token \"{token}\" not supported in this \
             version in {line}"
        );
        assert_eq!(
            earlier.error, expected,
            "case {case}: expected {expected:?}, got {:?}",
            earlier.error
        );
        assert_eq!(
            earlier.output, EMPTY_EVENT_OBJECT,
            "case {case}: code that never parsed returned no event object, got {:?}",
            earlier.output
        );

        // The SAME code under the later runtime, which reads that language: it runs, and the
        // event object it answered with is the one it returned.
        let later = ran(
            &router,
            case,
            &format!("language_later_{index}"),
            RUNTIME_LATER,
            &code,
        )
        .await;
        assert_eq!(
            later.error, "",
            "case {case}: the later runtime reads its own language, got {:?}",
            later.error
        );
        let document: Json = ::serde_json::from_str(&later.output).unwrap_or_else(|error| {
            panic!(
                "case {case}: expected the returned event object, got {:?} ({error})",
                later.output
            )
        });
        assert_eq!(
            document.pointer("/request/uri").and_then(Json::as_str),
            Some("/old"),
            "case {case}: expected the request the handler returned, got {}",
            later.output
        );
    }
}

/// RULE 3: an algorithm the `crypto` module does not name is refused as a type error naming
/// that algorithm verbatim, while an algorithm it names is not refused at all.
#[tokio::test]
async fn an_algorithm_the_crypto_module_does_not_name_is_refused_by_kind_and_name() {
    let router = emulator();

    // The algorithms the module names are `md5`, `sha1` and `sha256`
    // (`state::function_builtin_modules::DIGEST_ALGORITHMS`); every other name is refused. The
    // rows name digests a developer reaches for, one that differs from a named one only in
    // case, and one that is not an algorithm name at all.
    let rows: [(&str, &str, &str); 5] = [
        ("a longer digest of the same family", "sha512", "refused"),
        ("a digest of another family", "ripemd160", "refused"),
        ("a named digest spelled in capitals", "SHA256", "named"),
        ("a name that is no algorithm", "rot13", "refused"),
        ("an algorithm the module names", "md5", "named"),
    ];

    for (index, (case, algorithm, outcome)) in rows.into_iter().enumerate() {
        // The code CATCHES the refusal and reports what it caught, so what is asserted is what
        // function code reads off the error rather than how the run failed.
        let body = format!(
            "\x20   var crypto = require('crypto');\n\
             \x20   var probe;\n\
             \x20   try {{\n\
             \x20       crypto.createHash('{algorithm}').update('a').digest('hex');\n\
             \x20       probe = 'named';\n\
             \x20   }} catch (error) {{\n\
             \x20       probe = error.name + ':' + error.message;\n\
             \x20   }}\n"
        );
        let run = ran(
            &router,
            case,
            &format!("crypto_algorithm_{index}"),
            RUNTIME_LATER,
            &program(&body),
        )
        .await;
        assert_eq!(
            run.error, "",
            "case {case}: the code caught the refusal, so the run failed at nothing, got {:?}",
            run.error
        );
        let caught = probe(&run, case);
        let expected = if outcome == "named" {
            "named".to_string()
        } else {
            format!("TypeError:not supported algorithm: \"{algorithm}\"")
        };
        assert_eq!(
            caught, expected,
            "case {case}: expected the code to catch {expected:?}, got {caught:?}"
        );
    }
}

/// Every reading of an identifier the earlier runtime defines nothing for, with the identifier
/// it names and the line it must point at — the rows of rule 4.
///
/// (the case, the code, the identifier, the line of its first reading).
fn undefined_identifier_table() -> Vec<(&'static str, String, &'static str, usize)> {
    vec![
        (
            "an identifier read before the handler is declared",
            "var held = absentOnFirstLine;\n\
             function handler(event) {\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "absentOnFirstLine",
            1,
        ),
        (
            "an identifier read inside the handler",
            "function handler(event) {\n\
             \x20   var held = absentInsideHandler;\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "absentInsideHandler",
            2,
        ),
        (
            // A comment that spells the word is TEXT: the line the diagnostic points at is the
            // line the identifier is READ on.
            "an identifier a comment names before it is read",
            "function handler(event) {\n\
             \n\
             \x20   // absentAfterComment is read on the line below\n\
             \x20   var held = absentAfterComment;\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "absentAfterComment",
            4,
        ),
        (
            "an identifier a string spells before it is read",
            "function handler(event) {\n\
             \x20   var label = 'absentAfterString';\n\
             \x20   return absentAfterString;\n\
             }\n"
                .to_string(),
            "absentAfterString",
            3,
        ),
        (
            // A MEMBER of that name is a member of an object, read without failing at all; the
            // identifier itself is read on the line after it.
            "a member of the event spelled the same way",
            "function handler(event) {\n\
             \x20   var held = event.absentAsMember;\n\
             \x20   return absentAsMember;\n\
             }\n"
                .to_string(),
            "absentAsMember",
            3,
        ),
        (
            "an identifier read twice",
            "function handler(event) {\n\
             \x20   var first = absentTwice;\n\
             \x20   var second = absentTwice;\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "absentTwice",
            2,
        ),
        (
            // The global the later runtime provides and this one does not, read as the base of
            // a member call on the third line.
            "the buffer built-in called on the third line",
            "function handler(event) {\n\
             \x20   var text = event.request.uri;\n\
             \x20   var bytes = Buffer.from(text, 'utf8');\n\
             \x20   return event.request;\n\
             }\n"
                .to_string(),
            "Buffer",
            3,
        ),
    ]
}

/// RULE 4: a run under the earlier runtime that reads an identifier nothing defines is reported
/// as that runtime names one — the identifier in double quotes and the line of the submitted code
/// it is read on — and produces no event object. The later runtime, whose engine gives its own
/// account of the same raise, reports the kind of failure it was and the identifier it was
/// about; this suite pins the earlier runtime's WORDING, which is the one that differs.
#[tokio::test]
async fn the_earlier_runtime_names_an_undefined_identifier_and_its_line() {
    let router = emulator();

    for (index, (case, code, identifier, line)) in
        undefined_identifier_table().into_iter().enumerate()
    {
        let earlier = ran(
            &router,
            case,
            &format!("undefined_identifier_earlier_{index}"),
            RUNTIME_EARLIER,
            &code,
        )
        .await;
        let expected = format!(
            "{FUNCTION_FAILED_SENTENCE}ReferenceError: \"{identifier}\" is not defined in {line}"
        );
        assert_eq!(
            earlier.error, expected,
            "case {case}: expected {expected:?}, got {:?}",
            earlier.error
        );
        assert_eq!(
            earlier.output, EMPTY_EVENT_OBJECT,
            "case {case}: a run that failed returned no event object, got {:?}",
            earlier.output
        );

        // The SAME code under the later runtime: whatever that runtime's own engine defines, a
        // reading it cannot resolve is still reported as a reference to the identifier the code
        // named — and code whose identifier that runtime DOES define (the buffer built-in) runs.
        let later = ran(
            &router,
            case,
            &format!("undefined_identifier_later_{index}"),
            RUNTIME_LATER,
            &code,
        )
        .await;
        if identifier == "Buffer" {
            assert_eq!(
                later.error, "",
                "case {case}: the later runtime provides the buffer built-in, got {:?}",
                later.error
            );
            continue;
        }
        assert!(
            later.error.contains("ReferenceError") && later.error.contains(identifier),
            "case {case}: expected the later runtime to report a reference to {identifier:?}, \
             got {:?}",
            later.error
        );
    }
}
