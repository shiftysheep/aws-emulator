// SPDX-License-Identifier: CC0-1.0

//! The TEXT of an XML request element a service carries VERBATIM, restated where the codec's
//! trim cannot take it away.
//!
//! # The gap this closes
//!
//! The framework's XML reader strips XML layout whitespace (space, tab, carriage return and
//! line feed) from the edges of an element's text, because that is where a formatter's
//! indentation sits — right for every value whose own lexical space ignores the whitespace
//! around it (a boolean, a number, a timestamp), and wrong for a value whose BYTES are the
//! value: an object key or an identifier a caller chose, or a document in a text format of its
//! own such as a PEM envelope, whose terminating line ending is part of it. Such a value
//! reaches a handler already trimmed, so what the caller stored and what it reads back differ
//! in bytes it never asked to have changed.
//!
//! The spec's own remedy is the character reference, the same one
//! [`crate::xml_carriage_returns`] uses on the response side: `&#32;` is not indentation, it
//! is a character, so the reader resolves it and never reads it as layout. The structural fix
//! belongs in that reader, which a service crate cannot edit (`vendor/` is read-only), so this
//! module closes it on the REQUEST side, over the document a client sent: the whitespace at
//! the edges of the elements a service names becomes the references that state the same
//! characters ([`end_whitespace_as_references`]), and nothing else about the document changes.
//!
//! # How a service uses it
//!
//! A service names the elements whose text it carries verbatim — the catalog is the service's
//! own, derived from its model — and folds the document before the codec reads it:
//!
//! ```ignore
//! let folded = fold_element_text(body, &["EncodedKey"], &end_whitespace_as_references);
//! ```
//!
//! [`fold_element_text`] is the one walk such a fold is written over, for every service and
//! for every fold: the document is read with the maintained XML reader this workspace reads
//! and writes XML with, an element is matched by NAME the way the codec matches it, and every
//! attribute, comment and CDATA section is written back exactly as it arrived. A document that
//! reader cannot walk, and a fold that states nothing differently, both answer `None`, so a
//! caller uses the bytes exactly as they arrived.

use quick_xml::events::{BytesText, Event};
use quick_xml::{Reader, Writer};

/// The XML character reference for each whitespace character an element's text may begin or
/// end with — the form that states that character where the codec's trim cannot take it away,
/// and which the codec then decodes back to the character itself.
///
/// XML 1.0's own whitespace (§2.3 `S`): space, tab, carriage return and line feed.
pub const XML_WHITESPACE_REFERENCES: [(char, &str); 4] = [
    (' ', "&#32;"),
    ('\t', "&#9;"),
    ('\r', "&#13;"),
    ('\n', "&#10;"),
];

/// `raw` with the whitespace it begins and ends with written as character references, or
/// `None` when it begins and ends with none (and so states itself already), and for text the
/// ends of which are not the whole of it and whose middle is not UTF-8 — which no re-spelling
/// can state, and which the framework's own parser is left to refuse.
///
/// Read as BYTES: every character folded is ASCII ([`XML_WHITESPACE_REFERENCES`]), so the ends
/// are found without decoding, and the middle travels through unchanged.
#[must_use]
pub fn end_whitespace_as_references(raw: &[u8]) -> Option<String> {
    let is_xml_whitespace =
        |byte: u8| XML_WHITESPACE_REFERENCES.iter().any(|(ws, _)| *ws as u32 == u32::from(byte));
    let reference = |byte: u8| {
        XML_WHITESPACE_REFERENCES
            .iter()
            .find(|(ws, _)| *ws as u32 == u32::from(byte))
            .map(|(_, reference)| *reference)
            .unwrap_or_default()
    };
    let leading = raw.iter().take_while(|byte| is_xml_whitespace(**byte)).count();
    let trailing = raw[leading..]
        .iter()
        .rev()
        .take_while(|byte| is_xml_whitespace(**byte))
        .count();
    if leading == 0 && trailing == 0 {
        return None;
    }
    // The middle is what the ends leave: for text that is whitespace all the way through there
    // is none, and every character of it is stated once.
    let middle = ::std::str::from_utf8(&raw[leading..raw.len() - trailing]).ok()?;
    let mut stated: String = raw[..leading].iter().map(|byte| reference(*byte)).collect();
    stated.push_str(middle);
    stated.extend(raw[raw.len() - trailing..].iter().map(|byte| reference(*byte)));
    Some(stated)
}

/// `document` with the TEXT of every element named in `catalog` replaced by what `folded`
/// states it as, or `None` when `folded` states none of them differently (in which case nothing
/// is rewritten and the original bytes are used).
///
/// The ONE walk every such fold is written over, so no two of them can drift apart in how they
/// read a document: an element is matched by NAME, which is what the codec matches it by too,
/// its text is handed to `folded` as the BYTES it arrived as, and what comes back is written
/// as pre-escaped character data — so a value is decoded exactly once. Everything else — every
/// other element, every attribute, every comment, every CDATA section — is written back
/// exactly as it arrived.
#[must_use]
pub fn fold_element_text(
    document: &[u8],
    catalog: &[&str],
    folded: &dyn Fn(&[u8]) -> Option<String>,
) -> Option<Vec<u8>> {
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut changed = false;
    // Whether the element whose text is being read is one of the catalog's.
    let mut in_catalog = false;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) => {
                in_catalog = catalog
                    .iter()
                    .any(|element| element.as_bytes() == start.name().as_ref());
                writer.write_event(Event::Start(start)).ok()?;
            }
            Ok(Event::Text(text)) if in_catalog => match folded(text.as_ref()) {
                Some(stated) => {
                    changed = true;
                    writer
                        .write_event(Event::Text(BytesText::from_escaped(stated)))
                        .ok()?;
                }
                None => {
                    writer.write_event(Event::Text(text)).ok()?;
                }
            },
            Ok(Event::End(end)) => {
                in_catalog = false;
                writer.write_event(Event::End(end)).ok()?;
            }
            Ok(other) => {
                writer.write_event(other).ok()?;
            }
            // A document the XML reader cannot walk is left for the framework's own
            // parser to refuse, so the refusal a client sees is the framework's.
            Err(_) => return None,
        }
    }
    changed.then(|| writer.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The document `folded` states, as text.
    fn folded(document: &str, catalog: &[&str]) -> Option<String> {
        fold_element_text(document.as_bytes(), catalog, &end_whitespace_as_references)
            .map(|bytes| String::from_utf8(bytes).expect("a UTF-8 document"))
    }

    /// RULE: the whitespace at the EDGES of a catalogued element's text is restated as the
    /// character references that state the same characters, the text between those edges is
    /// untouched, and every other part of the document — another element's text, an attribute,
    /// a comment, a CDATA section — is written back exactly as it arrived.
    ///
    /// The rows differ along what the rule generalises over: which whitespace character sits at
    /// the edge, whether it leads, trails or both, how many of them there are, whether the
    /// element appears once or twice, whether the value is whitespace throughout, and the forms
    /// that state no edge whitespace at all.
    #[test]
    fn edge_whitespace_of_a_catalogued_element_is_restated_as_a_character_reference() {
        // (case, the document as sent, the document it is read as)
        let rows: [(&str, &str, Option<&str>); 11] = [
            (
                "a value ending in the line feed a PEM file carries",
                "<Config><Key>-----BEGIN-----\nAAA\n-----END-----\n</Key></Config>",
                Some("<Config><Key>-----BEGIN-----\nAAA\n-----END-----&#10;</Key></Config>"),
            ),
            (
                "a value ending in a carriage return and a line feed",
                "<Key>value\r\n</Key>",
                Some("<Key>value&#13;&#10;</Key>"),
            ),
            ("a value opening with a space", "<Key> value</Key>", Some("<Key>&#32;value</Key>")),
            (
                "a value padded at both edges with a tab",
                "<Key>\tvalue\t</Key>",
                Some("<Key>&#9;value&#9;</Key>"),
            ),
            (
                "two of the element in one document",
                "<a><Key>one\n</Key></a><b><Key>two\n</Key></b>",
                Some("<a><Key>one&#10;</Key></a><b><Key>two&#10;</Key></b>"),
            ),
            (
                "a value that is whitespace throughout",
                "<Key>\n</Key>",
                Some("<Key>&#10;</Key>"),
            ),
            (
                "interior whitespace with no edge whitespace",
                "<Key>-----BEGIN-----\nAAA\n-----END-----</Key>",
                None,
            ),
            (
                "another element whose indentation is layout",
                "<Config>\n  <Name>\n  n\n  </Name>\n</Config>",
                None,
            ),
            ("no catalogued element at all", "<Config><Name>n</Name></Config>", None),
            ("an empty element", "<Key></Key>", None),
            ("an unclosed element whose value states no edge whitespace", "<Key>value", None),
        ];

        for (case, sent, expected) in rows {
            let actual = folded(sent, &["Key"]);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: only the elements the CATALOG names are folded — the same document under an empty
    /// catalog, and under a catalog naming another element, is read exactly as it arrived.
    #[test]
    fn only_a_catalogued_element_is_folded() {
        let document = "<Config><Key>value\n</Key><Name>name\n</Name></Config>";
        for (case, catalog, expected) in [
            ("no element at all", &[][..], None),
            (
                "another element",
                &["Name"][..],
                Some("<Config><Key>value\n</Key><Name>name&#10;</Name></Config>"),
            ),
            (
                "both elements",
                &["Key", "Name"][..],
                Some("<Config><Key>value&#10;</Key><Name>name&#10;</Name></Config>"),
            ),
        ] {
            let actual = folded(document, catalog);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
