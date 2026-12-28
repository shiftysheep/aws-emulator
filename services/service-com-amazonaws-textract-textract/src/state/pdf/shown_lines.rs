// SPDX-License-Identifier: CC0-1.0

//! The text-showing operators that also MOVE TO THE NEXT LINE, stated as the operators they
//! stand for.
//!
//! A PDF content stream shows the text of a line with one of four operators. Two of them show
//! the string where the text position already stands (`Tj`, and `TJ` for a string shown in
//! several pieces); the other two move to the next line FIRST and then show it — `'` is
//! defined as the line-advance `T*` followed by `Tj`, and `"` as the word spacing `Tw`, the
//! character spacing `Tc`, and then that same pair. A page that sets its lines with the
//! short forms therefore states exactly the text a page setting them with the long forms
//! does, and a reader that passes over the short forms reads no text off such a page at all —
//! which, for a document whose every line is set that way, is a page reported as carrying no
//! characters while the document states them plainly.
//!
//! So before a page is extracted, the short forms of its content stream are written out as
//! the sequences they are defined to stand for, leaving every other operator and every
//! operand exactly as the document stated it. Nothing is added to or taken from what the page
//! shows: the same strings are shown, at the same positions, in the same order, under the
//! same spacing — the operators that say so are just the ones the parse reads.
//!
//! A page whose stream states neither short form is left untouched, so the ordinary document
//! is parsed from exactly the bytes it arrived as.
//!
//! WHAT BOUNDS IT: the rewrite is one pass over the operations of a page's own content stream,
//! which the parse has already been held to — the expansion of every stream the document
//! carries is measured against [`super::expansion::MAX_INFLATED_STREAM_BYTES`] before any page
//! is read apart here, so what this walks is bounded by that budget and nothing a request can
//! grow past it.

use ::lopdf::content::{Content, Operation};
use ::lopdf::{Document, Object, ObjectId};

/// The operator that shows a string where the text position stands (PDF `Tj`).
const SHOW: &str = "Tj";

/// The operator that moves to the next line (PDF `T*`).
const NEXT_LINE: &str = "T*";

/// The operator that sets the word spacing (PDF `Tw`).
const WORD_SPACING: &str = "Tw";

/// The operator that sets the character spacing (PDF `Tc`).
const CHARACTER_SPACING: &str = "Tc";

/// The short form that moves to the next line and shows one string (PDF `'`).
const NEXT_LINE_SHOW: &str = "'";

/// The short form that sets the two spacings, moves to the next line and shows one string
/// (PDF `"`).
const SPACED_NEXT_LINE_SHOW: &str = "\"";

/// Write the next-line text-showing operators of the page `page_id` out as the operator
/// sequences they stand for, and say whether the page's stream was rewritten.
///
/// `false` for a page that states neither short form — the ordinary document, whose stream is
/// then left as the document wrote it — and for one whose stream could not be read apart or
/// written back, which is parsed as it stands exactly as before.
pub(super) fn as_long_form(document: &mut Document, page_id: ObjectId) -> bool {
    let Ok(content) = document.get_and_decode_page_content(page_id) else {
        return false;
    };
    if !content.operations.iter().any(is_short_form) {
        return false;
    }
    let mut operations: Vec<Operation> = Vec::with_capacity(content.operations.len());
    for operation in content.operations {
        match long_form(&operation) {
            Some(written) => operations.extend(written),
            None => operations.push(operation),
        }
    }
    let Ok(written) = Content { operations }.encode() else {
        ::tracing::debug!("a page's content stream could not be written back as it was read");
        return false;
    };
    match document.change_page_content(page_id, written) {
        Ok(()) => true,
        Err(error) => {
            ::tracing::debug!(
                error = %error,
                "a page's rewritten content stream could not be put back on the page"
            );
            false
        }
    }
}

/// Whether this operation is one of the two short forms.
fn is_short_form(operation: &Operation) -> bool {
    matches!(
        operation.operator.as_str(),
        NEXT_LINE_SHOW | SPACED_NEXT_LINE_SHOW
    )
}

/// The operators one short form stands for, with its own operands carried over, or `None`
/// for an operation that is no short form — or for one whose operands are not the ones its
/// operator takes, which is the document's own syntax and is left to the parser to read.
fn long_form(operation: &Operation) -> Option<Vec<Operation>> {
    match (operation.operator.as_str(), operation.operands.as_slice()) {
        // `'` is `T*` and then `Tj` of the string it shows.
        (NEXT_LINE_SHOW, [shown @ Object::String(..)]) => Some(vec![
            Operation::new(NEXT_LINE, Vec::new()),
            Operation::new(SHOW, vec![shown.clone()]),
        ]),
        // `"` is the two spacings it carries, and then that same pair.
        (SPACED_NEXT_LINE_SHOW, [word, character, shown @ Object::String(..)]) => Some(vec![
            Operation::new(WORD_SPACING, vec![word.clone()]),
            Operation::new(CHARACTER_SPACING, vec![character.clone()]),
            Operation::new(NEXT_LINE, Vec::new()),
            Operation::new(SHOW, vec![shown.clone()]),
        ]),
        _other => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One operation as a case names it: the operator and how many operands it carries.
    fn shape(operation: &Operation) -> (String, usize) {
        (operation.operator.clone(), operation.operands.len())
    }

    /// What a row expects of the operators one operation is written out as: each operator and
    /// how many operands it carries, or nothing for an operation that is no short form.
    type Written = Option<Vec<(&'static str, usize)>>;

    /// RULE: each short form is written out as exactly the operators the format defines it as,
    /// carrying its own operands, and every other operation is carried over untouched.
    #[test]
    fn a_short_form_is_written_as_the_operators_it_stands_for() {
        let shown = Object::string_literal("Bin code: QX-4471");
        // Rows differ along what the rule generalises over: which short form, and the
        // operations that are no short form at all — one that shows a string where it stands,
        // one that carries no operand, and a short form whose operands are not the ones its
        // operator takes.
        let rows: Vec<(&str, Operation, Written)> = vec![
            (
                "the next-line show",
                Operation::new(NEXT_LINE_SHOW, vec![shown.clone()]),
                Some(vec![(NEXT_LINE, 0), (SHOW, 1)]),
            ),
            (
                "the spaced next-line show",
                Operation::new(
                    SPACED_NEXT_LINE_SHOW,
                    vec![Object::Real(1.5), Object::Integer(2), shown.clone()],
                ),
                Some(vec![
                    (WORD_SPACING, 1),
                    (CHARACTER_SPACING, 1),
                    (NEXT_LINE, 0),
                    (SHOW, 1),
                ]),
            ),
            (
                "a string shown where the position stands",
                Operation::new(SHOW, vec![shown.clone()]),
                None,
            ),
            (
                "the line advance on its own",
                Operation::new(NEXT_LINE, Vec::new()),
                None,
            ),
            (
                "a next-line show carrying no string",
                Operation::new(NEXT_LINE_SHOW, vec![Object::Integer(7)]),
                None,
            ),
            (
                "a spaced next-line show short of its spacings",
                Operation::new(SPACED_NEXT_LINE_SHOW, vec![shown.clone()]),
                None,
            ),
        ];
        for (case, operation, expected) in &rows {
            let written = long_form(operation).map(|written| {
                written
                    .iter()
                    .map(shape)
                    .collect::<Vec<(String, usize)>>()
            });
            let wanted = expected.as_ref().map(|wanted| {
                wanted
                    .iter()
                    .map(|(operator, operands)| ((*operator).to_string(), *operands))
                    .collect::<Vec<(String, usize)>>()
            });
            assert_eq!(
                written, wanted,
                "case {case:?}: expected {wanted:?}, got {written:?}"
            );
        }
    }

    /// RULE: the string a short form shows is carried over EXACTLY, so the text the page
    /// states is the text the rewritten stream shows.
    #[test]
    fn the_string_a_short_form_shows_is_carried_over_as_it_stands() {
        // Rows span what a shown string can carry: plain text, the characters a PDF escapes
        // inside a literal string, and no characters at all.
        let rows = ["Bin code: QX-4471", "a (nested) string \\ here", ""];
        for text in &rows {
            let shown = Object::string_literal(*text);
            let written = long_form(&Operation::new(NEXT_LINE_SHOW, vec![shown]))
                .unwrap_or_else(|| panic!("case {text:?}: the short form is written out"));
            let carried = written
                .iter()
                .find(|operation| operation.operator == SHOW)
                .and_then(|operation| operation.operands.first())
                .cloned();
            assert_eq!(
                carried,
                Some(Object::string_literal(*text)),
                "case {text:?}: the shown string must be carried over as it stands, got \
                 {carried:?}"
            );
        }
    }
}
