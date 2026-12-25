// SPDX-License-Identifier: CC0-1.0

//! The `MetadataExtraction` program a dynamically partitioned destination derives each
//! record's PARTITION KEYS with, and the bounds the run of a client-supplied program is made
//! under.
//!
//! "The configuration of the dynamic partitioning mechanism that creates smaller data sets
//! from the streaming data by partitioning it based on partition keys"
//! (`DynamicPartitioningConfiguration`): the keys of one record come from the
//! `MetadataExtractionQuery` of the destination's enabled `MetadataExtraction` processor, a jq
//! program the engine runs over the record as JSON ([`partition_keys`],
//! [`extract_partition_keys`]) — and the program a client may configure at all is the one this
//! emulator can run inside a bound it states rather than a clock ([`admissible_program`]).
//!
//! Moved out of [`super`] whole: the delivery path asks this module for the keys and does
//! nothing else with the program.

use super::*;

/// The partition keys `query` derives from each record, in the records' own order.
///
/// A record the program produced no object of scalars for — unreadable JSON, a program
/// this emulator will not run or cannot compile, an output that is not an object, a value
/// that is not a scalar — is one whose metadata extraction failed, and carries that
/// `error-output-type` instead. Every answer here is one of those two: nothing is left
/// pending on a program, so no caller can wedge the delivery of a stream by configuring
/// one.
///
/// HOW THE RUN IS BOUNDED. The program is run by [`jaq_core`], a maintained jq
/// implementation, because `JsonParsingEngine` names jq (`JQ-1.6`) and a jq program means
/// what jq says it means and not what a hand-written subset of it would. It is
/// CLIENT-supplied, so:
///
/// * STEPS and MEMORY — [`extract_partition_keys`] registers NO library function at all,
///   so the program has no generating or recursive function to call, and
///   [`admissible_program`] refuses the constructs that re-apply an expression or grow a
///   value without bound. One run's values are then at most [`MAX_PROGRAM_TOKENS`] times
///   [`MAX_EXTRACTED_RECORD_BYTES`], and its steps a straight-line walk of the same size:
///   both bounded by the program and the data rather than by a clock. The arithmetic is set
///   out on [`admissible_program`].
/// * DEPTH — [`MAX_PROGRAM_DEPTH`], checked on the TEXT before anything parses it, and the
///   thread's stack is sized for that depth ([`METADATA_EXTRACTION_STACK_BYTES`]).
/// * OUTPUT — only the FIRST output of each record is read, and what it may carry is
///   capped ([`scalar_object`]).
/// * HOST — the engine is given no library functions, no inputs, no variables and no
///   module path, so there is no `env`, `input`, `include`, `debug` or any other
///   host-reaching native in it: a program can reach nothing but the record handed to it.
/// * CANCELLATION — the run reads a flag this waiter sets, between records, and stops
///   there; a run bounded as above cannot be inside one record for long, so this is what
///   ends a run the waiter has given up on rather than leaving it to finish the buffer.
/// * BACKSTOP — the run gets only [`METADATA_EXTRACTION_BUDGET`] of wall clock, on a
///   thread of its own that is never joined (so neither a request nor the shutdown waits
///   on it) and whose permit the WAITER releases. A run that had to be cancelled is charged
///   against [`MAX_ABANDONED_EXTRACTIONS`] for the life of the process, and the program
///   that caused it is never run again, so the feature fails closed instead of letting a
///   caller start one such run per put.
pub(super) async fn partition_keys(query: String, records: &[StoredRecord]) -> Option<Vec<GroupKeys>> {
    let data: Vec<Vec<u8>> = records.iter().map(|record| record.data.clone()).collect();
    let failed = vec![GroupKeys::Failed(METADATA_EXTRACTION_FAILED); data.len()];
    if let Err(refusal) = admissible_program(&query) {
        ::tracing::warn!(%refusal, "the metadata extraction query is not one this emulator runs");
        return Some(failed);
    }
    if has_overrun(&query) {
        ::tracing::warn!(
            "this metadata extraction query has already overrun its budget once, so it was \
             not run again"
        );
        return Some(failed);
    }
    if abandoned_budget_spent() {
        ::tracing::warn!(
            "this process has abandoned as many metadata extraction runs as it ever will, so \
             no further query is run"
        );
        return Some(failed);
    }
    let Some(permit) = ExtractionPermit::take() else {
        ::tracing::warn!(
            "too many metadata extraction queries are already running, so this one was not \
             started"
        );
        return Some(failed);
    };
    // The program runs on a thread of its own, with a stack sized for the depth bound and a
    // name that identifies it: never a runtime worker, and never joined, so a program that
    // did not come back cannot hold a request, the delivery loop or the shutdown. The run
    // reads `cancelled` between records, so this waiter can end it.
    let cancelled = ::std::sync::Arc::new(::std::sync::atomic::AtomicBool::new(false));
    let (sender, receiver) = ::std::sync::mpsc::channel();
    let program = query.clone();
    let run_cancelled = ::std::sync::Arc::clone(&cancelled);
    let spawned = ::std::thread::Builder::new()
        .name(METADATA_EXTRACTION_THREAD.to_string())
        .stack_size(METADATA_EXTRACTION_STACK_BYTES)
        .spawn(move || {
            let _ = sender.send(extract_partition_keys(&program, &data, &run_cancelled));
        });
    // The handle is KEPT for as long as this waiter runs, so the run is not forgotten the
    // instant it is started; a synchronous run cannot be aborted from outside, which is
    // what `cancelled` above is for.
    let Ok(handle) = spawned else {
        ::tracing::warn!("a thread for the metadata extraction query could not be started");
        return Some(failed);
    };
    let deadline = ::std::time::Instant::now() + METADATA_EXTRACTION_BUDGET;
    loop {
        match receiver.try_recv() {
            // The permit is released HERE, by this waiter, whichever way the wait ends.
            Ok(keys) => return Some(keys),
            // The run ended without an answer: it panicked, which is the program's own
            // failure and not a defect of the records.
            Err(::std::sync::mpsc::TryRecvError::Disconnected) => {
                ::tracing::warn!("the metadata extraction query could not be run");
                return Some(failed);
            }
            Err(::std::sync::mpsc::TryRecvError::Empty) => {}
        }
        if ::std::time::Instant::now() >= deadline {
            cancelled.store(true, ::std::sync::atomic::Ordering::Release);
            let charged = charge_abandoned_extraction();
            ::tracing::warn!(
                charged,
                finished = handle.is_finished(),
                "the metadata extraction query did not come back inside its budget, so it \
                 was cancelled"
            );
            remember_overrun(query);
            drop(permit);
            return Some(failed);
        }
        ::tokio::time::sleep(METADATA_EXTRACTION_POLL).await;
    }
}

/// What an open bracket of a metadata-extraction program is, which is what decides whether
/// a `,` inside it separates ELEMENTS or generates VALUES.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bracket {
    /// A container construction — `{…}`, or a `[…]` that does not follow something
    /// indexable. A `,` inside one separates the elements that container collects, so each
    /// of them is one more copy of what the construction is given: the factor those elements
    /// multiply the value by is charged against [`MAX_PROGRAM_VALUE_GROWTH`].
    Construction,
    /// A group (`(…)`) or an index / slice bracket. A `,` inside one is jq's generator: it
    /// yields two values and a pipe re-applies everything after it once per value.
    Generating,
}

/// Why a metadata-extraction program is not one this emulator runs at all.
///
/// Every check is applied to the TEXT, so no descent over the program has begun when one
/// is refused, and together they are what bound the run's steps, memory and depth
/// ([`partition_keys`]). A program is refused when:
///
/// * it nests deeper than [`MAX_PROGRAM_DEPTH`], or carries more than
///   [`MAX_PROGRAM_TOKENS`] tokens;
/// * it DEFINES a function (`def`), which — with no library function registered — is the
///   one construct left that may call itself, or re-applies an expression once per element
///   of a value: `reduce` and `foreach` re-apply their update expression that way, and a
///   BINDING (`f as $x | g`) re-applies `g` once per output of `f`, which over an iterated
///   path is the same unbounded chain under another spelling;
/// * it carries `+`, `*`, `-` or a lone `/`, the operators that GROW a value out of
///   proportion to the one they were given (`+` concatenates and merges, `*` repeats a
///   string and merges deeply, `-` subtracts one array from another by comparing every pair
///   of their elements, and `/` over two strings SPLITS one into an array of its pieces —
///   one piece per occurrence of the separator), so repeated application of any of them
///   costs far more than the record it started from. None of the four is needed to read a
///   partition key out of a JSON document, which is what a `MetadataExtractionQuery` is
///   for; the DOUBLED `/` — the alternative operator `//`, which takes one of two values
///   and grows neither — is admitted;
/// * it ASSIGNS into a value (`=`, `|=`, `//=`, and any other operator ending in a lone
///   `=`), which embeds a value into a field of itself and chains, so a handful of tokens
///   multiplies the record many times over; the COMPARISONS `==`, `!=`, `<=` and `>=` are
///   admitted, since each yields one boolean whatever it was given;
/// * it carries any punctuation outside the set this accounting can cost — the admitted
///   ones are the forms a program needs to read a partition key out of a JSON document
///   (`.`, `?`, a string literal, an identifier, `[`/`]`, `{`/`}`, `(`/`)`, `|`, `,`, `:`,
///   `$`, `//`, a comparison) — so an operator this scanner was never taught, jq's or a
///   future engine's, is refused rather than silently charged one ordinary token;
/// * it interpolates (`\(…)`), whose contents are an expression this accounting does not
///   read, so brackets, tokens and a definition inside one would be charged nothing;
/// * it carries more than [`MAX_PROGRAM_CONSTRUCTIONS`] container constructions, counted
///   with every `{` and with every `[` that does not follow something INDEXABLE — a
///   keyword is not indexable, so the `[` of `if . then [., .] else . end` is counted as
///   the construction the engine reads it as rather than as an index — or constructions
///   whose element counts MULTIPLY to more than [`MAX_PROGRAM_VALUE_GROWTH`], charged as
///   each of them closes: a construction collecting `n` elements, each of which may be the
///   whole input, grows that input `n`-fold, and the growth of a chain of them is the
///   product of their widths rather than their number;
/// * it carries more than [`MAX_PROGRAM_ITERATIONS`] iterations — a `[]` where an index
///   would go, which is jq's GENERATOR over a value's elements — or jq's recursive descent
///   `..`, which generates one output per sub-value at every depth, or a `,` anywhere but
///   inside a container construction, which is jq's own generator of two values (`(.a, .b)`)
///   rather than the separator of the elements `{a:.x,b:.y}` collects. A generator is the
///   one form whose outputs are MANY, and a pipe re-applies everything after it once per
///   output, so generators MULTIPLY what the straight-line accounting below charges for;
/// * it carries a string literal this scanner cannot read as the engine would — one that
///   never closes, or that carries a raw line break jq does not admit — because a scanner
///   that read the text differently from the engine would be shown one program while the
///   engine ran another. A `#` comment runs to the end of its line, exactly as jq reads
///   one, so nothing can be hidden behind one either.
///
/// THE MEMORY BOUND those last three give. With no library function registered there is no
/// recursion; with no definition, no loop form and no binding there is nothing that
/// re-applies an expression over a value, and with at most one generator there is at most
/// one expression whose outputs are many — so a program is STRAIGHT-LINE over at most the
/// elements of ONE value: it either takes the input APART (a path, an index, a slice, one
/// iteration, a comparison, `if`, `//`, `|`) or CONSTRUCTS one container from it. A
/// construction collecting `n` elements grows its input `n`-fold and a chain of `k` of them
/// grows it by the PRODUCT of their widths — so with that product capped
/// ([`MAX_PROGRAM_VALUE_GROWTH`], charged as each construction closes), the generators
/// capped at one (whose outputs together are no larger than the input they came out of) and
/// the input itself capped ([`MAX_EXTRACTED_RECORD_BYTES`]), the largest value one run can
/// build is at most [`MAX_PROGRAM_VALUE_GROWTH`] times [`MAX_EXTRACTED_RECORD_BYTES`], and
/// at most [`MAX_RUNNING_METADATA_EXTRACTIONS`] runs hold one at a time. The steps it takes
/// are bounded the same way: a straight-line walk of at most [`MAX_PROGRAM_TOKENS`] tokens
/// over a value of at most that size. What the run then HANDS BACK is read off the engine's
/// own value before it is materialised as a document ([`extract_partition_keys`]), so a
/// program whose output is not already the small object of scalars a partition is read out
/// of costs no copy of it either.
///
/// A program this refuses is a program whose records go to the error output, which is what
/// Firehose does with a query whose metadata extraction does not succeed.
pub(super) fn admissible_program(query: &str) -> Result<(), &'static str> {
    // The brackets open right now, innermost last — which is what tells a `,` that SEPARATES
    // the elements of one container from one that GENERATES two values — each beside how many
    // ELEMENTS it has collected so far, which is the factor a construction multiplies the
    // value it is given by. Its length is the nesting depth, and the depth bound below is
    // enforced as it grows, so it holds at most [`MAX_PROGRAM_DEPTH`] entries however long
    // the text is.
    let mut brackets: Vec<(Bracket, usize)> = Vec::new();
    let mut tokens = 0usize;
    let mut constructions = 0usize;
    // How much the constructions read so far multiply the record between them: the PRODUCT of
    // their element counts, since each element of a construction may be the whole input and a
    // construction applied to another's output multiplies their widths. Charged as each one
    // closes, so nothing past the bound is read.
    let mut growth = 1usize;
    // How many GENERATORS the program carries: an iteration (`[]` where an index would go)
    // yields one output per element of its value, and a pipe re-applies what follows it once
    // per output, so these multiply where a construction merely scales.
    let mut iterations = 0usize;
    // Whether the bracket now open was charged as an INDEX and nothing has been read inside
    // it yet — so the `]` that closes it makes the pair jq's iteration rather than an index
    // or a slice. Cleared by every token read inside the brackets, and carried across
    // whitespace and across a `#` comment, because `.a[ ]` and `.a[ # c\n ]` iterate exactly
    // as `.a[]` does.
    let mut empty_index_bracket = false;
    let mut in_string = false;
    let mut escaped = false;
    let mut word = String::new();
    // Whether the previous token can be INDEXED into, which is what tells `.foo[0]` and
    // `.["a"]` (an index or a slice) from `[.foo]` (a construction).
    let mut indexable = false;
    // Whether a `#` comment is running: jq comments run to the end of the line, so what
    // follows one on that line is not program text — a scanner that missed them could be
    // shown one program and the engine another.
    let mut in_comment = false;
    // Whether a `/` is waiting to be read: a LONE one is division, which over two strings
    // splits one into an array, while a doubled one is the cheap alternative operator `//`.
    // The two are told apart by the character after the first slash, so it is held until
    // then rather than refused or admitted on sight.
    let mut pending_slash = false;
    // The same for an `=` that may still turn out to be the `==` of a comparison: held
    // until the next character says whether it assigns.
    let mut pending_equals = false;
    // The last program character read outside a string or a comment, which is what tells
    // the `=` of `!=`, `<=` and `>=` from the one that assigns.
    let mut previous = '\0';
    for character in query.chars() {
        if in_comment {
            in_comment = character != '\n';
            continue;
        }
        // A `def` inside a string literal defines nothing, and neither does one inside a
        // longer identifier, so the text is read as tokens rather than searched.
        if in_string {
            match character {
                '(' if escaped => return Err("it interpolates"),
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => {
                    in_string = false;
                    indexable = true;
                }
                // A jq string literal does not carry a raw line break (`\n` is how one
                // carries that), so this is text this scanner cannot read as the engine
                // would: refuse rather than guess.
                '\n' | '\r' => return Err("it carries a string this emulator cannot read"),
                _ => {}
            }
            continue;
        }
        if pending_slash {
            pending_slash = false;
            if character == '/' {
                // `//`, the alternative operator: it takes one of two values it is given
                // and grows neither, so it is one ordinary token.
                tokens += 1;
                indexable = false;
                continue;
            }
            return Err("it carries an operator that grows a value");
        }
        if pending_equals {
            pending_equals = false;
            if character == '=' {
                // `==`, a comparison: it yields one boolean whatever it was given.
                tokens += 1;
                indexable = false;
                continue;
            }
            return Err("it assigns into a value");
        }
        let preceding = previous;
        previous = character;
        // Whether the bracket now open was still empty when this character was read: the
        // flag is cleared here and re-set only by the `[` that opens an index bracket and by
        // whitespace inside one, so every other token read inside the brackets ends the
        // empty-bracket form.
        let inside_empty_bracket = empty_index_bracket;
        empty_index_bracket = false;
        if character.is_alphanumeric() || character == '_' {
            word.push(character);
            continue;
        }
        // Every word ENDS here, whatever ended it — a `#` comment and a `"` string
        // literal end one as surely as an operator does, so the word is flushed before
        // either is entered. A word carried across one would be concatenated with the
        // identifier characters that follow it and charged as a single unknown identifier:
        // `inadmissible_word` would no longer recognise the keyword it hides, and because
        // an identifier is indexable where a keyword is not, the `[` after it would be
        // charged as an index rather than as the construction it is — which is the
        // accounting `MAX_PROGRAM_CONSTRUCTIONS` bounds the value of one run with.
        if !word.is_empty() {
            if let Some(refusal) = inadmissible_word(&word) {
                return Err(refusal);
            }
            // A jq KEYWORD is not a value, so nothing can be indexed out of it: the `[`
            // after one opens a construction, which is why a keyword leaves `indexable`
            // off where an identifier or a literal sets it.
            indexable = !is_keyword(&word);
            word.clear();
            tokens += 1;
        }
        if character == '#' {
            in_comment = true;
            // A comment READS nothing, and jq runs one to the end of its line, so it is
            // whitespace to the engine: an index bracket holding only a comment is still
            // the empty-bracket form the engine reads as an iteration. Carried here, and
            // left untouched by the comment's own characters and by the line break that
            // ends it, so `.a[ # c\n ]` is charged as the iteration it is.
            empty_index_bracket = inside_empty_bracket;
            continue;
        }
        if character == '"' {
            in_string = true;
            tokens += 1;
            continue;
        }
        match character {
            '(' | '[' | '{' => {
                tokens += 1;
                // `(` groups rather than constructs, and a `[` right after something
                // indexable is an index, a slice or an ITERATION.
                let bracket = if character == '{' || (character == '[' && !indexable) {
                    constructions += 1;
                    // A `,` inside a construction separates the elements it collects.
                    Bracket::Construction
                } else {
                    // A `,` inside a group or an index bracket yields TWO values, and a
                    // pipe re-applies what follows once per value.
                    Bracket::Generating
                };
                brackets.push((bracket, 1));
                if brackets.len() > MAX_PROGRAM_DEPTH {
                    // The ONE place the depth bound lives, applied as the nesting grows:
                    // nothing is read past it, and the stack above cannot hold more than it
                    // admits.
                    return Err("it nests deeper than this emulator reads");
                }
                // Which of the three that `[` is decided by what closes it: nothing inside
                // it makes the pair jq's iteration.
                empty_index_bracket = character == '[' && indexable;
                indexable = false;
            }
            ')' | ']' | '}' => {
                // A construction that has closed is one whose width is now known, so the
                // factor it multiplies its input by is charged here — before anything further
                // is read, and whatever the construction count admits.
                if let Some((Bracket::Construction, elements)) = brackets.pop() {
                    growth = growth.saturating_mul(elements);
                    if growth > MAX_PROGRAM_VALUE_GROWTH {
                        return Err("it builds a value larger than this emulator runs");
                    }
                }
                tokens += 1;
                if character == ']' && inside_empty_bracket {
                    iterations += 1;
                }
                indexable = true;
            }
            // `-` is here for the same reason as `+` and `*`, and a lone `/` for the same
            // reason again: in jq neither is numeric-only — `Str / Str` splits a string
            // into an array and `Array - Array` subtracts one from the other elementwise —
            // so either can hand the engine a value far larger, and a walk far longer, than
            // the record the accounting above charges for. A `/` is held by `pending_slash`
            // above instead, because `//` is not division.
            '+' | '*' | '-' => return Err("it carries an operator that grows a value"),
            '/' => {
                pending_slash = true;
            }
            character if character.is_whitespace() => {
                // Whitespace reads nothing, so an index bracket holding only whitespace is
                // still the empty-bracket form the engine reads as an iteration.
                empty_index_bracket = inside_empty_bracket;
            }
            // jq's recursive descent `..` generates one output per sub-value of the record,
            // at every depth of it, so what follows it in a pipe is re-applied that many
            // times — a generator whose output count is the record's own nesting rather than
            // anything this accounting charges for. Nothing is needed of it to read a
            // partition key out of a document.
            '.' if preceding == '.' => return Err("it descends recursively through a value"),
            '.' | '?' => {
                tokens += 1;
                indexable = true;
            }
            // An `=` completing a comparison is one token; a lone one ASSIGNS, which
            // embeds a value into a field of itself and chains, so it is held until the
            // next character says which it is.
            '=' if matches!(preceding, '!' | '<' | '>') => {
                tokens += 1;
                indexable = false;
            }
            '=' => {
                pending_equals = true;
            }
            // A `,` is jq's own generator wherever it is not separating the elements of a
            // container: `(.a, .b) | f` applies `f` once per value, and a chain of such
            // groups multiplies that per link — the growth the accounting below is written
            // to exclude. Inside a construction it only separates the elements that
            // construction collects, which is what `{dept:.dept,region:.region}` needs.
            ',' if brackets.last().map(|(bracket, _)| *bracket) != Some(Bracket::Construction) => {
                return Err("it generates more than one value")
            }
            // Inside a construction it is the separator of the elements that construction
            // collects, so it widens by one more element the value this program builds.
            ',' => {
                if let Some((_, elements)) = brackets.last_mut() {
                    *elements += 1;
                }
                tokens += 1;
                indexable = false;
            }
            // The punctuation a program needs to take a JSON record apart: the pipe, an
            // object key separator, a binding's `$`, and the two halves of a
            // comparison. Everything else is refused below rather than charged one
            // ordinary token, so an operator this accounting was never taught cannot slip
            // through it.
            '|' | ':' | '$' | '<' | '>' | '!' => {
                tokens += 1;
                indexable = false;
            }
            _ => return Err("it carries a construct this emulator does not run"),
        }
    }
    if in_string {
        // Text whose string literal never closes is text this scanner cannot read as the
        // engine would, so it is refused rather than admitted on a partial reading.
        return Err("it carries a string this emulator cannot read");
    }
    if pending_slash {
        // A program ending in a single slash carries division, whatever follows it would
        // have been.
        return Err("it carries an operator that grows a value");
    }
    if pending_equals {
        // And one ending in a single `=` assigns, whatever follows it would have been.
        return Err("it assigns into a value");
    }
    if let Some(refusal) = inadmissible_word(&word) {
        return Err(refusal);
    }
    if !word.is_empty() {
        tokens += 1;
    }
    if tokens > MAX_PROGRAM_TOKENS {
        return Err("it carries more tokens than this emulator reads");
    }
    if constructions > MAX_PROGRAM_CONSTRUCTIONS {
        return Err("it constructs more containers than this emulator runs");
    }
    if iterations > MAX_PROGRAM_ITERATIONS {
        return Err("it iterates over a value more than this emulator runs");
    }
    Ok(())
}

/// Why a jq KEYWORD makes a program inadmissible, or `None` for a word that does not.
///
/// The forms whose evaluation is not bounded by the program's own text: a definition may
/// call itself, `reduce` / `foreach` re-apply their update expression once per element of
/// the value they are given, and a BINDING (`f as $x | g`) re-applies `g` once per output
/// of `f` — so over an iterated path (`.items[] as $i | …`) it re-applies it once per
/// element exactly as a loop does, and nesting bindings multiplies that per level. One
/// construction inside any of them is worth an unbounded chain of them, which is what the
/// memory bound [`admissible_program`] documents rests on not happening.
pub(super) fn inadmissible_word(word: &str) -> Option<&'static str> {
    match word {
        "def" => Some("it defines a function"),
        "reduce" | "foreach" | "as" => Some("it loops over a value"),
        _ => None,
    }
}

/// Whether `word` is one of jq's own KEYWORDS rather than a name, a literal or a function.
///
/// What it decides is the one thing the construction count turns on: a keyword is not a
/// value, so nothing can be indexed out of one, and a `[` that follows it therefore opens
/// an array CONSTRUCTION ("`[ if . then [., .] else . end, . ]`") where the same bracket
/// after an identifier or a literal is an index or a slice. Reading it the other way would
/// leave a construction uncounted, and with it the memory bound
/// [`admissible_program`] documents.
pub(super) fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "if" | "then"
            | "elif"
            | "else"
            | "end"
            | "try"
            | "catch"
            | "as"
            | "and"
            | "or"
            | "not"
            | "label"
            | "import"
            | "include"
            | "def"
            | "reduce"
            | "foreach"
    )
}

/// Compile `query` once and run it over every record. See [`partition_keys`].
///
/// The engine is built DEFAULT-DENY: `Loader::new([])` gives it no definition to load and
/// `Compiler::default()` registers no native function, so the only things a program can
/// name are jq's own core constructs over the value handed to it — path access, object and
/// array construction, comparison, `if`, `try`, `|` and `,`; the looping forms core jq also
/// has are refused before this runs ([`admissible_program`]). Nothing that reads the
/// environment, a file, an input stream or another module exists in this engine to be
/// called, and nothing that generates values without bound (`range`, `repeat`, `while`,
/// `until`, `recurse`) does either. A program naming one does not compile, and its records
/// go to the error output.
///
/// `cancelled` is read between records, so a waiter that has given up ends the run rather
/// than leaving it to walk the rest of the buffer.
pub(super) fn extract_partition_keys(
    query: &str,
    data: &[Vec<u8>],
    cancelled: &::std::sync::atomic::AtomicBool,
) -> Vec<GroupKeys> {
    use ::jaq_core::load::{Arena, File, Loader};
    use ::jaq_core::{Compiler, Ctx, RcIter};
    use ::jaq_json::Val;

    let failed = GroupKeys::Failed(METADATA_EXTRACTION_FAILED);
    let arena = Arena::default();
    let loader = Loader::new([]);
    let Ok(modules) = loader.load(&arena, File { code: query, path: () }) else {
        return vec![failed; data.len()];
    };
    let Ok(filter) = Compiler::<_, ::jaq_core::Native<Val>>::default().compile(modules) else {
        return vec![failed; data.len()];
    };
    data.iter()
        .map(|record| {
            if cancelled.load(::std::sync::atomic::Ordering::Acquire) {
                return failed.clone();
            }
            // The other half of the memory bound: what one run can build is a multiple of
            // what it is given, so what it is given is capped. A record past it has no
            // keys derived, like any other record whose extraction did not succeed.
            if record.len() > MAX_EXTRACTED_RECORD_BYTES {
                return failed.clone();
            }
            let Ok(value) = ::serde_json::from_slice::<::serde_json::Value>(record) else {
                // Bytes the program could never be handed: the extraction reads each record
                // as JSON first, so this record derived no keys for a reason that is about
                // the record itself ([`METADATA_EXTRACTION_NON_JSON`]).
                return GroupKeys::Failed(METADATA_EXTRACTION_NON_JSON);
            };
            let derived = (|| {
                let inputs = RcIter::new(::std::iter::empty());
                let output = filter
                    .run((Ctx::new([], &inputs), Val::from(value)))
                    .next()?
                    .ok()?;
                // Read off the ENGINE's own value first: a program whose output is not
                // already the small object of scalars a partition is read out of derives no
                // keys, so it is answered here rather than by materialising that output as a
                // JSON document and measuring it afterwards. The engine shares a container
                // behind a reference count where the document would be a tree of its own, so
                // this is the check that keeps a large output from being copied at all.
                if !is_scalar_object(&output) {
                    return None;
                }
                scalar_object(&::serde_json::Value::from(output))
            })();
            derived.map_or_else(|| failed.clone(), |keys| {
                GroupKeys::Derived(PartitionKeys::from_query(keys))
            })
        })
        .collect()
}
