// SPDX-License-Identifier: CC0-1.0

//! Whether a type READS a value written as text as one of its own.
//!
//! PostgreSQL gives every type an INPUT FUNCTION, and a value written as text reaches the
//! database through it: the type reads the text as one of its own values or refuses it
//! ("invalid input syntax for type <type>"), rather than reading as much of it as it can and
//! storing something the caller never wrote. The engine behind this data plane has no such
//! function for the types PostgreSQL's catalog names and it does not, so this module is that
//! reading, for the types whose input format is decidable from the text alone:
//!
//! * a NUMBER type reads the digits of a number of its own kind and nothing else — a fraction
//!   is no integer;
//! * `uuid` reads "a sequence of lower-case hexadecimal digits, in several groups separated by
//!   hyphens" ("UUID Type"), which is what the maintained UUID crate this service already
//!   depends on parses, so the accepted spellings are that crate's and not a pattern written
//!   here;
//! * an ARRAY type reads the braced input format of its ELEMENT type — "the array value …
//!   consists of items that are interpreted according to the I/O conversion rules for the
//!   array's element type" ("Arrays") — so each element is held to the element type's own
//!   reading, and the diagnostic names the element that failed and the ELEMENT's type.
//!
//! Every other type reads its own input, which the engine or the rest of this front end
//! answers for: nothing here refuses a value for a type it cannot decide.

use super::{PgType, TypeClass};

/// The type and the value a diagnostic about text the type does not read NAMES: the worded
/// name of the type whose input function refused it, and the text it refused.
///
/// For an array, both are the ELEMENT's — the element type's input function is the one that
/// refused, and the item it refused is the one it names — which is what PostgreSQL reports for
/// an array literal with a bad item.
pub(super) type InputFault = (String, String);

/// What refuses `text` as a value of `pg`, and `None` for text the type READS.
pub(super) fn input_fault(pg: &PgType, text: &str) -> Option<InputFault> {
    reading(pg, text, MAX_ARRAY_DIMENSIONS)
}

/// How many DIMENSIONS of an array literal are read at all: PostgreSQL's own ceiling on an
/// array's dimensions (`MAXDIM`, "the maximum allowed" being 6), which is what bounds the walks
/// here — the text a request carries is the only thing that decides how deeply it nests, so the
/// nesting a request can ask them to descend is capped rather than trusted.
const MAX_ARRAY_DIMENSIONS: usize = 6;

/// How many ITEMS of one array literal are read at all.
///
/// A bound on what one request can make this hold, and not a refusal of a value: the engine's
/// own limit on a single value (`crate::state::MAX_VALUE_BYTES`) is the size of the text, while
/// the items read out of it are objects of their own, so their number is capped here — far
/// above the arrays a client writes or generates, and far below what exhausts this process.
const MAX_ARRAY_ITEMS: usize = 100_000;

/// The same reading, with the dimensions it may still descend.
fn reading(pg: &PgType, text: &str, dimensions: usize) -> Option<InputFault> {
    let refused = || Some((pg.worded_name().to_string(), text.to_string()));
    match pg.class {
        TypeClass::Integer if text.trim().parse::<i64>().is_err() => refused(),
        TypeClass::Float | TypeClass::Decimal if text.trim().parse::<f64>().is_err() => refused(),
        // An array holds items of its element type, each read by that type's own input
        // function; a text that is not an array literal at all is left to the database, which
        // words that condition itself.
        TypeClass::Array => {
            let element = pg.element()?;
            let items = array_items(text)?;
            let deeper = dimensions.checked_sub(1)?;
            items.iter().find_map(|item| {
                let item = item.as_deref()?;
                // An item that is ITSELF a literal is an array of the same type: an array
                // type "allows arrays of any size" and of any number of dimensions
                // ("Arrays"), so a nested literal holds items of the same element type and
                // not one item of it.
                match item.trim_start().starts_with('{') {
                    true => reading(pg, item, deeper),
                    false => reading(element, item, deeper),
                }
            })
        }
        _ if is_uuid(pg) && !reads_as_uuid(text) => refused(),
        _ => None,
    }
}

/// Whether `pg` is the type whose values are UUIDs, by the catalog's own name for it.
fn is_uuid(pg: &PgType) -> bool {
    pg.name == UUID_TYPE
}

/// The catalog name of that type.
const UUID_TYPE: &str = "uuid";

/// Whether `text` is a UUID, as the maintained UUID crate reads one — the spellings
/// PostgreSQL's "UUID Type" documents (the standard hyphenated form, the braced form and the
/// form with the hyphens left out).
fn reads_as_uuid(text: &str) -> bool {
    ::uuid::Uuid::parse_str(text.trim()).is_ok()
}

/// The DOCUMENT this data plane holds an array as, read from the array INPUT FORMAT `text` is
/// written in — the braced form PostgreSQL's "Arrays" chapter documents — with every item read
/// as a value of the element type `element` names.
///
/// What it is for: the engine behind this data plane holds an array as the JSON document of its
/// elements, which is the form it builds for an array CONSTRUCTOR and the form every array
/// function of it reads; a value written in the braced format is the same array, so it is held
/// the same way rather than as the text one caller spelled it with.
///
/// `None` for text that is not an array literal at all, which names no array to hold.
#[must_use]
pub(crate) fn array_document(text: &str, element: &str) -> Option<String> {
    document_of(text, element, MAX_ARRAY_DIMENSIONS)
}

/// The same document, with the dimensions it may still descend ([`MAX_ARRAY_DIMENSIONS`]).
fn document_of(text: &str, element: &str, dimensions: usize) -> Option<String> {
    let pg = super::pg_type(element);
    let items = array_items(text)?;
    let deeper = dimensions.checked_sub(1)?;
    let elements: Vec<::serde_json::Value> = items
        .iter()
        .map(|item| match item.as_deref() {
            None => ::serde_json::Value::Null,
            // A nested literal is an array of the same element type, which is held as the
            // document of ITS items.
            Some(nested) if nested.trim_start().starts_with('{') => {
                match document_of(nested, element, deeper) {
                    Some(document) => ::serde_json::from_str(&document)
                        .unwrap_or(::serde_json::Value::String(nested.to_string())),
                    None => ::serde_json::Value::String(nested.to_string()),
                }
            }
            Some(item) => as_element(&pg, item),
        })
        .collect();
    ::serde_json::to_string(&elements).ok()
}

/// ONE item of such a literal as the value it names, read as the element type holds it: a
/// number for an INEXACT numeric type and for an integer, a boolean for the boolean type, and
/// the text itself for every other type — an EXACT number among them, whose own digits are the
/// value ("the scale … is the count of decimal digits in the fractional part", which a number
/// read back out would not keep) — which is what the engine's own array constructor builds for
/// the same values.
fn as_element(pg: &PgType, item: &str) -> ::serde_json::Value {
    let text = || ::serde_json::Value::String(item.to_string());
    match pg.class {
        TypeClass::Integer => item
            .trim()
            .parse::<i64>()
            .map_or_else(|_| text(), ::serde_json::Value::from),
        TypeClass::Float => item
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(::serde_json::Number::from_f64)
            .map_or_else(text, ::serde_json::Value::Number),
        TypeClass::Boolean => match item.trim().to_ascii_lowercase().as_str() {
            "t" | "true" | "yes" | "on" | "1" => ::serde_json::Value::Bool(true),
            "f" | "false" | "no" | "off" | "0" => ::serde_json::Value::Bool(false),
            _ => text(),
        },
        _ => text(),
    }
}

/// The ITEMS of an array literal, as PostgreSQL's "Arrays" chapter documents the input format:/// the items between the braces, separated by commas, each optionally double-quoted (inside
/// which a backslash escapes the next character), with the unquoted word `NULL` standing for a
/// null item.
///
/// `None` for text that is not an array literal at all — one the braces do not delimit, or one
/// whose quoting or nesting does not close — because that is a condition about the LITERAL and
/// not about any item of it, and the database words it itself.
///
/// A nested literal (an array of arrays) is answered as its own item, so the recursion above
/// reads its items in turn.
///
/// BOUNDED: the text is one value of one request, so how many items it asks this to hold is the
/// request's to choose — a literal naming more than [`MAX_ARRAY_ITEMS`] of them is read as no
/// array literal at all, which leaves the value where it was rather than letting one request
/// allocate without limit.
fn array_items(text: &str) -> Option<Vec<Option<String>>> {
    let body = text.trim();
    let body = body.strip_prefix('{')?.strip_suffix('}')?;
    if body.trim().is_empty() {
        return Some(Vec::new());
    }
    let mut items = Vec::new();
    let mut item = String::new();
    let mut quoted = false;
    let mut escaped = false;
    let mut depth = 0_usize;
    for character in body.chars() {
        if items.len() >= MAX_ARRAY_ITEMS {
            return None;
        }
        if escaped {
            item.push(character);
            escaped = false;
            continue;
        }
        match character {
            '\\' if quoted => escaped = true,
            '"' => {
                quoted = !quoted;
                item.push(character);
            }
            '{' if !quoted => {
                depth = depth.checked_add(1)?;
                item.push(character);
            }
            '}' if !quoted => {
                depth = depth.checked_sub(1)?;
                item.push(character);
            }
            ',' if !quoted && depth == 0 => {
                items.push(std::mem::take(&mut item));
            }
            _ => item.push(character),
        }
    }
    if quoted || escaped || depth != 0 {
        return None;
    }
    items.push(item);
    Some(items.into_iter().map(|item| unquoted(&item)).collect())
}

/// One item of an array literal as the value it names: the text inside its quotes where it is
/// quoted, and `None` for the unquoted word that names a null item.
fn unquoted(item: &str) -> Option<String> {
    let trimmed = item.trim();
    if let Some(inside) = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return Some(inside.to_string());
    }
    if trimmed.eq_ignore_ascii_case(NULL_ITEM) {
        return None;
    }
    Some(trimmed.to_string())
}

/// The unquoted word that names a null item of an array literal, "as the documentation says,
/// … NULL" — quoted, it is the string of those four characters instead.
const NULL_ITEM: &str = "NULL";

#[cfg(test)]
mod tests {
    use super::super::pg_type;
    use super::*;

    /// RULE: a type reads a value written as text as one of its own values or refuses it, and
    /// an ARRAY type holds every ITEM of its literal to the ELEMENT type's own reading — so
    /// the diagnostic names the element type and the item it refused.
    ///
    /// The rows span the type classes this front end decides (integer, floating, exact,
    /// `uuid`), the spellings PostgreSQL documents for a UUID, the item that fails (the first,
    /// a middle one, the last), the forms an item arrives in (bare, quoted, null) and a
    /// literal that is no array literal at all.
    #[test]
    fn a_type_reads_the_text_of_its_own_values_and_an_array_reads_its_elements() {
        const GOOD: &str = "0f1e2d3c-4b5a-4968-8776-a5b4c3d2e1f0";
        const ALSO_GOOD: &str = "123e4567-e89b-12d3-a456-426614174000";
        /// One row of the table below: the case, the declared type, the text, and the fault
        /// that text earns as a value of it.
        type Row<'a> = (&'a str, &'a str, &'a str, Option<(&'a str, &'a str)>);

        // (case, the declared type, the text, the fault it earns)
        let rows: &[Row<'_>] = &[
            ("a whole number as an integer", "int4", "42", None),
            (
                "a fraction as an integer",
                "int4",
                "1.5",
                Some(("integer", "1.5")),
            ),
            ("a fraction as a float", "float8", "1.5", None),
            (
                "a word as an exact number",
                "numeric",
                "abc",
                Some(("numeric", "abc")),
            ),
            ("a uuid in the standard form", "uuid", GOOD, None),
            (
                "a uuid with its hyphens left out",
                "uuid",
                "0f1e2d3c4b5a49688776a5b4c3d2e1f0",
                None,
            ),
            (
                "a uuid in braces",
                "uuid",
                "{0f1e2d3c-4b5a-4968-8776-a5b4c3d2e1f0}",
                None,
            ),
            (
                "a word as a uuid",
                "uuid",
                "not-a-uuid",
                Some(("uuid", "not-a-uuid")),
            ),
            (
                "a uuid missing a digit",
                "uuid",
                "0f1e2d3c-4b5a-4968-8776-a5b4c3d2e1f",
                Some(("uuid", "0f1e2d3c-4b5a-4968-8776-a5b4c3d2e1f")),
            ),
            ("an empty uuid array", "uuid[]", "{}", None),
            (
                "an array of uuids",
                "uuid[]",
                &format!("{{{GOOD},{ALSO_GOOD}}}"),
                None,
            ),
            (
                "the first element of a uuid array malformed",
                "uuid[]",
                &format!("{{not-a-uuid,{GOOD}}}"),
                Some(("uuid", "not-a-uuid")),
            ),
            (
                "the last element of a uuid array malformed",
                "uuid[]",
                &format!("{{{GOOD},{ALSO_GOOD},nope}}"),
                Some(("uuid", "nope")),
            ),
            (
                "a middle element of a uuid array malformed",
                "uuid[]",
                &format!("{{{GOOD},x,{ALSO_GOOD}}}"),
                Some(("uuid", "x")),
            ),
            (
                "a quoted element of a uuid array",
                "uuid[]",
                &format!("{{\"{GOOD}\"}}"),
                None,
            ),
            (
                "a quoted element of a uuid array malformed",
                "uuid[]",
                "{\"not a uuid\"}",
                Some(("uuid", "not a uuid")),
            ),
            (
                "a null element of a uuid array",
                "uuid[]",
                &format!("{{{GOOD},NULL}}"),
                None,
            ),
            (
                "an array of numbers with a word in it",
                "int4[]",
                "{1,2,three}",
                Some(("integer", "three")),
            ),
            (
                "an array of text",
                "text[]",
                "{a,b}",
                None,
            ),
            (
                "a two-dimensional array of numbers",
                "int4[]",
                "{{1,2},{3,4}}",
                None,
            ),
            (
                "a two-dimensional array of numbers with a word in it",
                "int4[]",
                "{{1,2},{3,four}}",
                Some(("integer", "four")),
            ),
            (
                "text that is no array literal at all",
                "uuid[]",
                "not-an-array",
                None,
            ),
            (
                "a uuid array whose quoting does not close",
                "uuid[]",
                "{\"abc}",
                None,
            ),
            (
                "a literal nested deeper than an array has dimensions",
                "int4[]",
                "{{{{{{{nope}}}}}}}",
                None,
            ),
        ];
        for (case, declared, text, expected) in rows {
            let pg = pg_type(declared);
            let actual = input_fault(&pg, text);
            let expected = expected.map(|(named, value)| (named.to_string(), value.to_string()));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?} for {text:?} as {declared}, got {actual:?}"
            );
        }
    }
}
