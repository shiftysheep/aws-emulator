// SPDX-License-Identifier: CC0-1.0

//! What one published event entry's `Detail` is held to: the published nesting
//! bound, the numbers a JSON document of this API may carry, and the one read
//! that builds a parse tree out of a caller's text.

use super::*;

/// How deeply one published event entry's `Detail` may nest JSON containers.
///
/// "PutEvents will only process nested JSON up to 1000 levels deep" (this
/// service's `PutEvents` documentation): the published bound is on the DOCUMENT
/// the entry carries, not on the parser that happens to read it, so it is
/// stated here and checked by [`validate_detail`] — the `serde_json` parse-depth
/// default is an order of magnitude below it and refusing at that default would
/// reject documents AWS publishes.
pub const MAX_DETAIL_DEPTH: usize = 1000;

/// Why one entry's `Detail` cannot be published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailRefusal {
    /// Not a JSON object: `Detail` is "a valid JSON object"
    /// (`PutEventsRequestEntry$Detail`), and a pattern reaches into it, so
    /// anything else names no event document.
    NotAnObject,
    /// Nests deeper than [`MAX_DETAIL_DEPTH`] containers; carries the depth
    /// that was measured, so the refusal states what it found.
    TooDeep(usize),
    /// Writes an INTEGER outside the range an integer of such a document is
    /// read as ([`integer_outside_the_read_range`]): the document names a
    /// number this API cannot carry, so it is no more publishable than text
    /// that is no object.
    IntegerNotCarried,
}

impl DetailRefusal {
    /// What a refused entry's `ErrorMessage` states. The condition is a
    /// property of the document the entry carried, so the wording names the
    /// bound it passed rather than echoing the document back.
    pub fn message(&self) -> String {
        match self {
            // Both are the one verdict a caller acts on — the document the
            // entry carried is not one this API publishes — and the service
            // states it in those words, naming no part of the document.
            Self::NotAnObject | Self::IntegerNotCarried => "Detail is malformed.".to_string(),
            Self::TooDeep(depth) => format!(
                "Detail nests JSON {depth} levels deep, which exceeds the maximum nesting depth \
                 of {MAX_DETAIL_DEPTH} levels."
            ),
        }
    }
}

/// How many levels of JSON containers `text` nests at its deepest point.
///
/// Measured by walking the bytes, not by recursing, so it answers for a
/// document far deeper than anything that may be parsed — which is what lets
/// [`MAX_DETAIL_DEPTH`] be enforced BEFORE a parser descends into it. Only the
/// container delimiters matter, and a delimiter inside a JSON string is text
/// rather than structure, so strings (and their escapes) are skipped. A closing
/// delimiter with nothing open is ignored: such text is not JSON at all and the
/// read reports that.
pub fn json_nesting_depth(text: &str) -> usize {
    let mut open = 0usize;
    let mut deepest = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in text.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                open += 1;
                deepest = deepest.max(open);
            }
            b'}' | b']' => open = open.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

/// Whether one entry's `Detail` is a publishable event document.
///
/// Its checks are made WITHOUT descending into the document: the depth comes
/// from [`json_nesting_depth`]'s byte walk, the form comes from reading the
/// text as one JSON object whose member values are left as raw text — which
/// `serde_json` does with an explicit stack rather than by recursion — and the
/// numbers come from a second byte walk
/// ([`integer_outside_the_read_range`]). So an entry is judged on whatever
/// stack it arrives on, however deeply it nests, and a document past the
/// published [`MAX_DETAIL_DEPTH`] is refused here without ever being read —
/// only building the parse tree ([`parse_detail`]) costs depth, and nothing
/// reaches that until this has passed.
///
/// The depth charge comes FIRST, so text that is both unbalanced and deep in
/// delimiters is reported as past the bound rather than as malformed — the
/// delimiter walk is what decides whether the text may be read at all, and both
/// answers are the same per-entry refusal to a caller.
pub fn validate_detail(detail: &str) -> Result<(), DetailRefusal> {
    let depth = json_nesting_depth(detail);
    if depth > MAX_DETAIL_DEPTH {
        return Err(DetailRefusal::TooDeep(depth));
    }
    let mut reader = ::serde_json::Deserializer::from_str(detail);
    // The document's own depth bound is the one checked above, so the parser's
    // default must not refuse first.
    reader.disable_recursion_limit();
    // Read as a stream of documents, which is how the parser is asked for ONE
    // value and then for the end of the input: text carrying a second document,
    // or trailing bytes that are not whitespace, is not one JSON document. The
    // member values stay raw, so nothing below the top level is descended into.
    type RawMembers = ::std::collections::BTreeMap<String, Box<::serde_json::value::RawValue>>;
    let mut documents = reader.into_iter::<RawMembers>();
    if !matches!(documents.next(), Some(Ok(_))) {
        return Err(DetailRefusal::NotAnObject);
    }
    if documents.next().is_some() {
        return Err(DetailRefusal::NotAnObject);
    }
    // Read LAST, over text already known to be one JSON object: a number is
    // only a number of this document where the document is one at all, so text
    // that is no object is reported as that and never for a numeral inside it.
    if integer_outside_the_read_range(detail) {
        return Err(DetailRefusal::IntegerNotCarried);
    }
    Ok(())
}

/// The characters a JSON number is written with, after the first: the digits and
/// the three characters that make a numeral a fraction or carry an exponent.
///
/// What ENDS a numeral is a character outside this set — a delimiter, a space —
/// so a literal is taken as the run of these characters following its first,
/// which is how a numeral is read off the text without parsing the document
/// around it.
const NUMERAL_CHARACTERS: [u8; 14] = *b"0123456789-+.e";

/// The characters that make a numeral one read as a FRACTION rather than as an
/// integer: the decimal point and the exponent marker in either case.
const FRACTIONAL_MARKERS: [char; 3] = ['.', 'e', 'E'];

/// Whether `text` writes a JSON INTEGER outside the range such an integer is
/// read as — the signed 64-bit range.
///
/// An integer of an event document is read as a signed 64-bit integer, so a
/// document writing one past either end of that range names a number the
/// service cannot carry at all: the value it would be published with is not the
/// value that was written, which is why the entry is refused rather than
/// published. A numeral written as a FRACTION — one carrying a decimal point or
/// an exponent — is read as a double, which is a different domain with its own
/// range, so those are not integers of this check.
///
/// Read by walking the bytes rather than by descending into the document, for
/// the reason [`json_nesting_depth`] is: the answer must not depend on how
/// deeply the numeral sits. Outside a string every numeral is a VALUE (JSON
/// writes every member name as a string), so the walk skips strings and their
/// escapes and reads each remaining numeral as the run of numeral characters it
/// is. A numeral this cannot read is left to the parse that already admitted
/// the document.
fn integer_outside_the_read_range(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    while let Some(&byte) = bytes.get(index) {
        index += 1;
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        if byte == b'"' {
            in_string = true;
            continue;
        }
        if !byte.is_ascii_digit() && byte != b'-' {
            continue;
        }
        let start = index - 1;
        while bytes
            .get(index)
            .is_some_and(|byte| NUMERAL_CHARACTERS.contains(&byte.to_ascii_lowercase()))
        {
            index += 1;
        }
        let numeral = &text[start..index];
        if !numeral.contains(FRACTIONAL_MARKERS) && numeral.parse::<i64>().is_err() {
            return true;
        }
    }
    false
}

/// How deeply a JSON document may nest before its parse tree is built on a
/// stack of this module's own sizing.
///
/// Building a [`::serde_json::Value`] DESCENDS one frame per container level, and
/// a frame of that parse costs on the order of two kilobytes, so a document near
/// [`MAX_DETAIL_DEPTH`] needs more stack than a thread serving a request is
/// guaranteed to have. Up to this depth — where every realistic document sits —
/// the tree is built in place; past it the build moves to a thread whose stack is
/// sized for the published bound ([`DEEP_PARSE_STACK_BYTES`]). So how deeply a
/// document nests decides HOW the tree is built and never whether the process
/// survives building it.
const IN_PLACE_PARSE_DEPTH: usize = 64;

/// The stack a deep parse ([`parse_json_document`]) is given: a generous charge
/// per level of [`MAX_DETAIL_DEPTH`], so the deepest document this service
/// publishes is read with room to spare.
const DEEP_PARSE_STACK_BYTES: usize = 8 * 1024 * MAX_DETAIL_DEPTH;

/// The name the deep parse's thread carries, so a stack trace taken during one
/// says which work it belongs to.
const DEEP_PARSE_THREAD_NAME: &str = "eventbridge-json-parse";

/// `text` read as EXACTLY one JSON document, with the parser's own depth default
/// lifted — whatever stack this runs on is the stack the parse descends into, so
/// every caller comes through [`parse_json_document`], which provides one.
///
/// `None` for text that is not one JSON document: a second document, or trailing
/// bytes that are not whitespace, is not one.
fn read_one_json_document(text: &str) -> Option<::serde_json::Value> {
    let mut reader = ::serde_json::Deserializer::from_str(text);
    reader.disable_recursion_limit();
    let mut documents = reader.into_iter::<::serde_json::Value>();
    let Some(Ok(value)) = documents.next() else {
        return None;
    };
    documents.next().is_none().then_some(value)
}

/// One JSON document of `depth` levels ([`json_nesting_depth`]) as a parse tree,
/// read on a stack sized for that depth.
///
/// The ONE place this service builds a tree out of text a caller supplied. A
/// document no deeper than [`IN_PLACE_PARSE_DEPTH`] is read in place; a deeper
/// one is read on a scoped thread whose stack is sized for the published bound,
/// which is joined before this returns, so nothing is left running behind the
/// request. A scoped thread rather than a blocking-pool task: the SIZED stack is
/// the whole point, and a pool task takes the runtime's size, which no caller
/// here can set. A parse that panics, or a thread this process cannot start,
/// answers `None` — the same answer unreadable text gets.
fn parse_json_document(text: &str, depth: usize) -> Option<::serde_json::Value> {
    if depth <= IN_PLACE_PARSE_DEPTH {
        return read_one_json_document(text);
    }
    ::std::thread::scope(|scope| {
        ::std::thread::Builder::new()
            .name(DEEP_PARSE_THREAD_NAME.to_string())
            .stack_size(DEEP_PARSE_STACK_BYTES)
            .spawn_scoped(scope, || read_one_json_document(text))
            .ok()?
            .join()
            .ok()?
    })
}

/// One entry's `Detail` as the parse tree a rule's `EventPattern` is matched
/// against, or `None` when it is not a publishable document at all.
///
/// Building the tree is the one read of a `Detail` that DESCENDS into it, one
/// frame per level, so it is as deep as the document nests. The published
/// [`MAX_DETAIL_DEPTH`] is therefore charged HERE too, with the same byte walk
/// [`validate_detail`] uses and before the parser is handed anything: the bound
/// on the recursion is a property of this function rather than of the order its
/// callers happen to check things in, so no caller can reach the parser with a
/// document past it. The stack that depth needs is PROVIDED rather than assumed
/// ([`parse_json_document`]), so a document at the bound is read on a stack sized
/// for it instead of on whatever the request arrived on.
pub fn parse_detail(detail: &str) -> Option<::serde_json::Value> {
    let depth = json_nesting_depth(detail);
    if depth > MAX_DETAIL_DEPTH {
        return None;
    }
    let value = parse_json_document(detail, depth)?;
    value.is_object().then_some(value)
}

/// The text a target was DELIVERED, as the parse tree a delivery reads it from.
///
/// A Kinesis data stream target's `PartitionKeyPath` selects a value out of the
/// event the target is handed, so the delivery has to read that text back as a
/// document. Any JSON document is one — the handover may carry the target's own
/// `Input` rather than the event envelope — so the form is not narrowed here;
/// `None` for text that is not a single JSON document, or that nests past the
/// published bound, allowing for the level the envelope wraps a `Detail` in.
///
/// The depth is charged with the same byte walk [`parse_detail`] uses and before
/// the parser is handed anything, and the stack that depth needs is provided
/// ([`parse_json_document`]) — for the reasons [`parse_detail`] states.
pub fn parse_delivered_event(text: &str) -> Option<::serde_json::Value> {
    let depth = json_nesting_depth(text);
    if depth > MAX_DETAIL_DEPTH + ENVELOPE_LEVELS {
        return None;
    }
    parse_json_document(text, depth)
}
