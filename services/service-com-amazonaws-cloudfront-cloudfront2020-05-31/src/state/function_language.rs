// SPDX-License-Identifier: CC0-1.0

//! WHICH LANGUAGE the stored runtime reads the code in, and how that runtime NAMES what it
//! could not read.
//!
//! `FunctionRuntime` admits two runtimes, and the later one's published feature list is what
//! separates them: it is the runtime that reads the `async`/`await` form, so code written in
//! that form and stored against the EARLIER runtime does not parse there at all — the parser
//! stops at the first such token and the run reports where it stopped. The engine this emulator
//! embeds reads one language, the later one, so the earlier runtime's parser is the thing this
//! module stands in for: the stored code is read for a token of the later version BEFORE it is
//! compiled, and a run whose code carries one is the parse failing rather than a run that
//! happened.
//!
//! The reading is a scan for a TOKEN, which is why it is not a parse: a token is only a token
//! where the text is code, so string literals, comments and regular-expression literals are
//! skipped, and a word written where the grammar fixes a NAME — after a member's dot, after a
//! word that binds what follows it, as a parameter or an argument, or before the colon of an
//! object literal's member — is a name rather than the keyword, because the earlier version
//! reserved none of these words and code written for it may use one. A substitution inside a
//! template literal is text to this scan, as the whole literal is.
//!
//! Nothing here COMPILES the code or decides what it means — that is the engine's, and the
//! engine is the embedded QuickJS this crate links rather than anything written here. What this
//! scan answers is one question the engine cannot be asked, because it reads one version of the
//! language and the service offers two: which version-gated keyword the submitted text uses, and
//! which line it is on. It is therefore written here rather than taken from a parser crate: no
//! maintained JavaScript parser gates its grammar by these runtimes' versions, so one would
//! answer a different question at the cost of a second language implementation in the binary.
//!
//! The earlier runtime's own WORDING is read off the same scan. That runtime names an
//! identifier its diagnostic is about in DOUBLE QUOTES and appends the line of the submitted
//! code the identifier is on — the form the token above is reported in — so a raise naming an
//! identifier nothing defines is restated under that wording
//! ([`restated_reference_error`]) instead of carrying the bare account the embedded engine
//! gives of it.
//!
//! What bounds it: the text is the code of a STORED function, already held to the published
//! function-code quota by the create and the update that wrote it
//! ([`super::MAX_FUNCTION_CODE_BYTES`]); the scan is ONE forward pass over it with no recursion
//! and no state that grows with what it reads, so text that is malformed, truncated in the
//! middle of a literal or as large as the quota allows is answered rather than followed.

use std::fmt::Write as _;

/// The tokens the LATER runtime's language version has and the earlier one does not: the
/// `async`/`await` pair, which is that runtime's published language feature.
const LATER_LANGUAGE_TOKENS: [&str; 2] = ["async", "await"];

/// The keywords a `/` may FOLLOW and still open a regular-expression literal rather than divide
/// what came before it — the words that cannot end an expression.
const EXPRESSION_KEYWORDS: [&str; 11] = [
    "return", "typeof", "instanceof", "in", "of", "new", "delete", "void", "do", "else", "yield",
];

/// The keywords that BIND the name written after them, so that name is a name whatever word it
/// is: the earlier language version reserved none of [`LATER_LANGUAGE_TOKENS`], so code written
/// for it may declare one.
const BINDING_KEYWORDS: [&str; 2] = ["var", "function"];

/// The keyword whose `(` opens a PARAMETER LIST rather than an expression, which is what makes
/// the names inside that list names.
const FUNCTION_KEYWORD: &str = "function";

/// The account the runtime gives of code it could not read: the token it stopped at and the
/// line that token is on, as a parse failure naming both.
///
/// `None` for code the runtime `later` reads — either because its runtime is the later one, or
/// because the code uses none of the later version's tokens.
#[must_use]
pub fn unsupported_language_token(source: &str, later_runtime: bool) -> Option<String> {
    if later_runtime {
        return None;
    }
    let (token, line) = later_language_token(source)?;
    let mut reported = String::new();
    // A parse failure, named by the KIND of failure it is: the token the parser stopped at, in
    // the quotation marks a token is named in, and the line of the submitted code it is on.
    let _ = write!(
        reported,
        "SyntaxError: Token \"{token}\" not supported in this version in {line}"
    );
    Some(reported)
}

/// The account the earlier runtime gives of a run that read an identifier nothing defines,
/// restated from `reported` — the account the embedded engine gave of the same raise.
///
/// The earlier runtime names an identifier the way it names a token it stopped at
/// ([`unsupported_language_token`]): the identifier itself in DOUBLE QUOTES, and the one-based
/// line of the submitted code it is read on, appended as ` in <line>`. The embedded engine
/// reads one version of the language and gives its own bare account of such a raise, so the
/// identifier it named is restated here under the earlier runtime's wording.
///
/// `None` for every other account — a raise of another kind, or one naming no single identifier
/// — which is reported as the engine gave it. The line is the identifier's first use as code in
/// `source` ([`first_code_use_line`]); an identifier that stands nowhere in the submitted code
/// is named without one, since there is no line of this code to point at.
#[must_use]
pub fn restated_reference_error(source: &str, reported: &str) -> Option<String> {
    let named = reported
        .strip_prefix(REFERENCE_ERROR_PREFIX)?
        .strip_suffix(NOT_DEFINED)?;
    // One identifier and nothing else: an account that names anything more than a name is not
    // this diagnostic and is left as the engine gave it.
    if named.is_empty()
        || !named.starts_with(is_name_start)
        || !named.chars().all(is_name_part)
    {
        return None;
    }
    let mut restated = String::new();
    let _ = write!(restated, "{REFERENCE_ERROR_PREFIX}\"{named}\"{NOT_DEFINED}");
    if let Some(line) = first_code_use_line(source, named) {
        let _ = write!(restated, " in {line}");
    }
    Some(restated)
}

/// The opening of the account a run gives of an identifier nothing defines: the KIND of raise
/// it was, as the language names it, and the separator an error's kind is joined to what it
/// said by.
const REFERENCE_ERROR_PREFIX: &str = "ReferenceError: ";

/// What such an account says of the identifier it names.
const NOT_DEFINED: &str = " is not defined";

/// The one-based line of `source` on which `identifier` is first READ as code, or `None` for
/// code that reads it nowhere.
///
/// The same reading [`later_language_token`] makes ([`first_code_name`]): a word inside a
/// string, a comment or a regular-expression literal is text rather than code, and a word
/// written where the grammar fixes a NAME — a member after a dot, a declared binding, a
/// parameter — names something of the code's own rather than reading the identifier.
fn first_code_use_line(source: &str, identifier: &str) -> Option<usize> {
    first_code_name(source, |name, line| (name == identifier).then_some(line))
}

/// The FIRST token of the later language version `source` uses, with the one-based line it is
/// on — or `None` for code that uses none.
fn later_language_token(source: &str) -> Option<(&'static str, usize)> {
    first_code_name(source, |name, line| {
        LATER_LANGUAGE_TOKENS
            .into_iter()
            .find(|token| *token == name)
            .map(|token| (token, line))
    })
}

/// The first name READ as code in `source` that `pick` answers for, with `pick` handed the name
/// and the one-based line it stands on.
///
/// ONE forward pass over the text, which is what every question this module answers about the
/// submitted code is read through: the scan is for a NAME, so string, template and
/// regular-expression literals and comments are skipped, and a word written where the grammar
/// fixes a name (after a member's dot, after a word that binds what follows it, as a parameter,
/// or before the colon of an object literal's member) is not offered at all — it names
/// something of the code's own rather than reading a name the runtime has to resolve.
fn first_code_name<Picked>(
    source: &str,
    pick: impl Fn(&str, usize) -> Option<Picked>,
) -> Option<Picked> {
    let text: Vec<char> = source.chars().collect();
    let mut at = 0;
    let mut line = 1;
    // The last thing read as CODE, which decides whether a `/` opens a regular expression: a
    // literal cannot follow something an expression can end with.
    let mut ends_expression = false;
    // Where the next name would stand: after the dot of a member access, after a word that
    // BINDS the name that follows it, or inside the PARAMETER LIST of a function — the `(` that
    // follows `function`, or the name that follows it, up to the `)` that closes it. A name in
    // one of those places is a NAME and not a keyword, whatever the word is. An argument list is
    // NOT one of them: what stands there is an expression, so a word that opens one is the
    // keyword.
    let mut after_member_dot = false;
    let mut after_binder = false;
    let mut after_function = false;
    let mut in_parameters = false;
    while at < text.len() {
        let character = text[at];
        let next = text.get(at + 1).copied();
        match character {
            '\n' => {
                line += 1;
                at += 1;
            }
            '/' if next == Some('/') => {
                at = skipped_to(&text, at + 2, |held, _| held == '\n');
            }
            '/' if next == Some('*') => {
                let (ended, lines) = skipped_block_comment(&text, at + 2);
                at = ended;
                line += lines;
            }
            '/' if !ends_expression => {
                at = skipped_literal(&text, at + 1, '/');
                ends_expression = true;
                after_member_dot = false;
                after_binder = false;
                after_function = false;
            }
            '\'' | '"' | '`' => {
                let opened = at + 1;
                let ended = skipped_literal(&text, opened, character);
                line += text[opened..ended.min(text.len())]
                    .iter()
                    .filter(|held| **held == '\n')
                    .count();
                at = ended;
                ends_expression = true;
                after_member_dot = false;
                after_binder = false;
                after_function = false;
            }
            held if is_name_start(held) => {
                let ended = skipped_to(&text, at, |held, _| !is_name_part(held));
                let name: String = text[at..ended].iter().collect();
                // A name used as a NAME rather than as a keyword — the name of a member (after
                // a dot, or before the colon of an object literal's member), the name a
                // declaration binds, or a parameter of a function — is a name
                // whatever the word is, which is what the earlier language version's own
                // grammar says of a word the later one reserved.
                let named = after_member_dot
                    || after_binder
                    || in_parameters
                    || text
                        .get(skipped_to(&text, ended, |held, _| !held.is_whitespace()))
                        == Some(&':');
                if !named {
                    if let Some(picked) = pick(&name, line) {
                        return Some(picked);
                    }
                }
                // A keyword cannot END an expression, so a `/` after one opens a literal; any
                // other name can, so a `/` after it divides.
                ends_expression = !EXPRESSION_KEYWORDS.contains(&name.as_str());
                // A `(` opens a parameter list where it follows `function`, or the name a
                // `function` declared; anywhere else it opens an expression.
                after_function = name == FUNCTION_KEYWORD || (after_function && after_binder);
                after_member_dot = false;
                after_binder = BINDING_KEYWORDS.contains(&name.as_str());
                at = ended;
            }
            held => {
                if !held.is_whitespace() {
                    // A value, a name and a closing bracket can end an expression; an operator
                    // and an opening bracket cannot.
                    ends_expression = matches!(held, ')' | ']' | '}') || held.is_ascii_digit();
                    after_member_dot = held == '.';
                    after_binder = false;
                    // A parameter list runs from the `(` of a function's header to its `)`, so
                    // the commas inside it stay in it and every other character leaves it.
                    in_parameters = match held {
                        '(' => after_function,
                        ',' => in_parameters,
                        _ => false,
                    };
                    after_function = false;
                }
                at += 1;
            }
        }
    }
    None
}

/// The index at or after `from` where `stop` first answers true, or the end of `text`.
fn skipped_to(
    text: &[char],
    from: usize,
    stop: impl Fn(char, Option<char>) -> bool,
) -> usize {
    let mut at = from;
    while at < text.len() {
        if stop(text[at], text.get(at + 1).copied()) {
            return at;
        }
        at += 1;
    }
    text.len()
}

/// The index just past the literal that `closing` ends, starting from `from` (the first
/// character INSIDE it), with a backslash taking the character after it out of consideration.
fn skipped_literal(text: &[char], from: usize, closing: char) -> usize {
    let mut at = from;
    while at < text.len() {
        match text[at] {
            '\\' => at += 2,
            held if held == closing => return at + 1,
            // A line ends an unterminated single-quoted, double-quoted or
            // regular-expression literal, so the scan does not run on past it as code.
            '\n' if closing != '`' => return at,
            _ => at += 1,
        }
    }
    text.len()
}

/// The index just past a block comment starting at `from` (the first character inside it), with
/// the number of lines it spans.
fn skipped_block_comment(text: &[char], from: usize) -> (usize, usize) {
    let mut at = from;
    let mut lines = 0;
    while at < text.len() {
        if text[at] == '\n' {
            lines += 1;
        }
        if text[at] == '*' && text.get(at + 1) == Some(&'/') {
            return (at + 2, lines);
        }
        at += 1;
    }
    (text.len(), lines)
}

/// Whether `character` can START a name in this language.
fn is_name_start(character: char) -> bool {
    character.is_alphabetic() || character == '_' || character == '$'
}

/// Whether `character` can be PART of a name in this language.
fn is_name_part(character: char) -> bool {
    is_name_start(character) || character.is_numeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Code the LATER runtime reads is read whatever it says: the tokens of the later language
    /// version are only refused for the earlier runtime.
    #[test]
    fn the_later_runtime_reads_every_token() {
        for source in [
            "async function handler(event) { await 1; return event.request; }\n",
            "function handler(event) { return event.request; }\n",
        ] {
            assert_eq!(
                unsupported_language_token(source, true),
                None,
                "case {source:?}: the later runtime reads its own language"
            );
        }
    }

    /// The earlier runtime stops at the FIRST token of the later version, reporting the token
    /// and the line it is on — and reads code that uses none, including text and comments that
    /// merely spell one.
    #[test]
    fn the_earlier_runtime_stops_at_the_first_later_token() {
        // (the case, the code, what the earlier runtime reports about it).
        let rows: [(&str, &str, Option<&str>); 18] = [
            (
                "an async handler on the first line",
                "async function handler(event) { return event.request; }\n",
                Some("SyntaxError: Token \"async\" not supported in this version in 1"),
            ),
            (
                "an async handler further down",
                "var held = 1;\nasync function handler(event) { return held; }\n",
                Some("SyntaxError: Token \"async\" not supported in this version in 2"),
            ),
            (
                "an await inside a function",
                "function handler(event) {\n    var held = 1;\n    return await held;\n}\n",
                Some("SyntaxError: Token \"await\" not supported in this version in 3"),
            ),
            (
                "an async arrow bound to a name",
                "\n\nvar handler = async (event) => event.request;\n",
                Some("SyntaxError: Token \"async\" not supported in this version in 3"),
            ),
            (
                "an async method of an object literal",
                "var held = {\n    async run() { return 1; }\n};\n",
                Some("SyntaxError: Token \"async\" not supported in this version in 2"),
            ),
            (
                "the word inside a string the code returns",
                "function handler(event) { return { async: 'await async' }; }\n",
                None,
            ),
            (
                "the word inside a comment",
                "// async handler\n/* await here\n   async there */\nfunction handler() {}\n",
                None,
            ),
            (
                "the word as a member name",
                "function handler(event) { return event.async + event.await; }\n",
                None,
            ),
            (
                "the word inside a regular expression literal",
                "function handler(event) {\n    return /async|await/.test(event.request.uri);\n}\n",
                None,
            ),
            (
                "a division before a word that is not a token",
                "function handler(event) { var held = 4 / 2; return held / 2; }\n",
                None,
            ),
            (
                "the word inside a template literal",
                "function handler(event) { return `async ${event.version}`; }\n",
                None,
            ),
            (
                "code the earlier runtime reads",
                "function handler(event) {\n    var request = event.request;\n    return request;\n}\n",
                None,
            ),
            (
                // The earlier version reserved neither word, so code written for it may use
                // one as a NAME: as a parameter, as a declared variable and as a function's
                // own name.
                "the word as a parameter name",
                "function handler(async, await) { return 1; }\n",
                None,
            ),
            (
                "the word as a declared variable",
                "var await = 1;\nfunction handler(event) { return event.request; }\n",
                None,
            ),
            (
                "the word as a function's own name",
                "function async(event) { return event; }\n",
                None,
            ),
            (
                // An ARGUMENT is an expression, not a name, so a word that opens one is the
                // keyword even though it stands after a `(` or a `,`.
                "an async function passed as an argument",
                "function handler(event) {\n\
                 \x20   return Promise.resolve().then(async function () { return event; });\n\
                 }\n",
                Some("SyntaxError: Token \"async\" not supported in this version in 2"),
            ),
            (
                "an await in an argument",
                "function handler(event) {\n\
                 \x20   return String(await event);\n\
                 }\n",
                Some("SyntaxError: Token \"await\" not supported in this version in 2"),
            ),
            (
                "an await in a condition",
                "function handler(event) {\n\
                 \x20   if (await event) { return event; }\n\
                 \x20   return null;\n\
                 }\n",
                Some("SyntaxError: Token \"await\" not supported in this version in 2"),
            ),
        ];
        for (case, source, expected) in rows {
            let reported = unsupported_language_token(source, false);
            assert_eq!(
                reported.as_deref(),
                expected,
                "case {case}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// Text the scan cannot read as whole code is still ANSWERED rather than followed: a
    /// literal or a comment nothing closes, an escape at the very end, and code as large as the
    /// stored-code quota allows each come back with a verdict.
    #[test]
    fn malformed_truncated_and_oversized_text_is_answered() {
        // (the case, the text, whether the earlier runtime must refuse it).
        let rows: [(&str, String, bool); 8] = [
            (
                "a string literal nothing closes",
                "var held = 'async".to_string(),
                false,
            ),
            (
                "a block comment nothing closes",
                "/* async await".to_string(),
                false,
            ),
            (
                "a template literal nothing closes",
                "var held = `async ${1}".to_string(),
                false,
            ),
            (
                "an escape at the very end",
                "var held = 'a\\".to_string(),
                false,
            ),
            (
                "a regular-expression literal nothing closes",
                "var held = /async".to_string(),
                false,
            ),
            ("nothing at all", String::new(), false),
            (
                "a token on the line after a literal nothing closed",
                "var held = '\nasync function handler() {}\n".to_string(),
                true,
            ),
            (
                // As large as the published function-code quota allows, with the token at the
                // very end: the scan reads it all and answers rather than giving up.
                "code as large as the quota allows",
                format!(
                    "{}async function handler(event) {{ return event; }}\n",
                    "var held = 1;\n".repeat(crate::state::MAX_FUNCTION_CODE_BYTES / 14)
                ),
                true,
            ),
        ];
        for (case, source, refused) in rows {
            let reported = unsupported_language_token(&source, false);
            assert_eq!(
                reported.is_some(),
                refused,
                "case {case}: expected refused={refused}, got {reported:?}"
            );
        }
    }

    /// The earlier runtime's account of an identifier nothing defines: the identifier in double
    /// quotes and the line of the submitted code it is READ on — which is the line the scan
    /// above reads, so text that merely spells the word decides nothing.
    #[test]
    fn an_undefined_identifier_is_named_in_quotes_with_the_line_it_is_read_on() {
        // (the case, the code, the account the engine gave, what the runtime states).
        let rows: [(&str, &str, &str, Option<&str>); 9] = [
            (
                "read on the first line",
                "var held = missing;\n",
                "ReferenceError: missing is not defined",
                Some("ReferenceError: \"missing\" is not defined in 1"),
            ),
            (
                "read further down",
                "function handler(event) {\n    return missing;\n}\n",
                "ReferenceError: missing is not defined",
                Some("ReferenceError: \"missing\" is not defined in 2"),
            ),
            (
                "spelled in a string before it is read",
                "var label = 'missing';\nvar held = missing;\n",
                "ReferenceError: missing is not defined",
                Some("ReferenceError: \"missing\" is not defined in 2"),
            ),
            (
                "spelled in a comment before it is read",
                "// missing\nvar held = missing;\n",
                "ReferenceError: missing is not defined",
                Some("ReferenceError: \"missing\" is not defined in 2"),
            ),
            (
                "a member of that name read before it",
                "var held = event.missing;\nvar other = missing;\n",
                "ReferenceError: missing is not defined",
                Some("ReferenceError: \"missing\" is not defined in 2"),
            ),
            (
                // The identifier stands nowhere in the submitted code, so there is no line of
                // this code to point at and the runtime names it alone.
                "an identifier the code does not read",
                "function handler(event) { return event.request; }\n",
                "ReferenceError: missing is not defined",
                Some("ReferenceError: \"missing\" is not defined"),
            ),
            (
                "a raise of another kind",
                "function handler(event) { throw new TypeError('bad shape'); }\n",
                "TypeError: bad shape",
                None,
            ),
            (
                "an account naming more than one word",
                "var held = 1;\n",
                "ReferenceError: can't access lexical declaration 'held' is not defined",
                None,
            ),
            (
                "an account naming nothing at all",
                "var held = 1;\n",
                "ReferenceError:  is not defined",
                None,
            ),
        ];
        for (case, source, reported, expected) in rows {
            let restated = restated_reference_error(source, reported);
            assert_eq!(
                restated.as_deref(),
                expected,
                "case {case}: expected {expected:?}, got {restated:?}"
            );
        }
    }
}
