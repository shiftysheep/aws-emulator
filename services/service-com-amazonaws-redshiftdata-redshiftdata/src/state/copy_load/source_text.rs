// SPDX-License-Identifier: CC0-1.0

//! Reading the BYTES a `COPY` source object carries as the text a load loads.
//!
//! "COPY … expects the source data to be character-delimited UTF-8 text", so
//! bytes that are not valid UTF-8 are an ENCODING error and not an error about
//! the shape of the row: the load reports the byte sequence that broke the
//! decoding and which of the four ways a byte string fails UTF-8 it is, against
//! the column the field belongs to — unless `ACCEPTINVCHARS` names the
//! character to "replace each invalid UTF-8 character with", which loads the
//! field with that character in place of every invalid sequence instead of
//! rejecting the row.

/// One record read out of one source object.
#[derive(Debug, Default)]
pub(super) struct SourceRecord {
    /// Its 1-based line number in the object.
    pub(super) line: i64,
    /// Its fields, as the load reads them.
    pub(super) fields: Vec<String>,
    /// The first invalid UTF-8 sequence its bytes carried, for a load that does
    /// not replace them.
    pub(super) invalid_utf8: Option<InvalidUtf8>,
    /// One entry per field an invalid sequence WAS replaced in, carrying that
    /// field's 0-based index, which are the fields a load that replaces them
    /// logs. The index is `None` for a record read as one text rather than as
    /// fields.
    pub(super) replaced: Vec<Option<usize>>,
}

/// An invalid UTF-8 byte sequence one record carried.
#[derive(Debug)]
pub(super) struct InvalidUtf8 {
    /// The 0-based index of the field it was in, or `None` for a record read as
    /// one text rather than as fields.
    pub(super) field: Option<usize>,
    /// Its bytes, lower-case hex, one group per byte.
    pub(super) hex: String,
    /// Which way those bytes fail UTF-8 ([`utf8_error_ordinal`]).
    pub(super) ordinal: u8,
    /// Where the sequence starts in the field, in bytes.
    pub(super) offset: i64,
}

impl InvalidUtf8 {
    /// The reason the load records for it: the engine's own wording for a value
    /// that is not UTF-8, naming the sequence that broke the decoding and which
    /// way it did.
    pub(super) fn reason(&self) -> String {
        format!(
            "String contains invalid or unsupported UTF8 codepoints. Bad UTF8 hex sequence: {} \
             (error {})",
            self.hex, self.ordinal
        )
    }
}

/// How many replaced fields ONE record keeps. The replacement log names the
/// COLUMN each replacement happened in, and "the maximum number of columns you
/// can define in a single table is 1,600" (Amazon Redshift *Limits and quotas*),
/// so no record can name more than that many of them: a record carrying more
/// fields is one the load rejects for its shape, and nothing past this bound is
/// ever logged.
const MAX_REPLACED_FIELDS: usize = 1_600;

/// Read one record's fields as the texts the load loads, reporting the first
/// field whose bytes are not valid UTF-8.
pub(super) fn record_fields<'a>(
    line: i64,
    fields: impl Iterator<Item = &'a [u8]>,
    replacement: Option<char>,
) -> SourceRecord {
    let mut texts: Vec<String> = Vec::new();
    let mut invalid_utf8: Option<InvalidUtf8> = None;
    let mut replaced: Vec<Option<usize>> = Vec::new();
    for (index, bytes) in fields.enumerate() {
        let read = field_text(bytes, replacement);
        texts.push(read.text);
        if read.replaced && replaced.len() < MAX_REPLACED_FIELDS {
            replaced.push(Some(index));
        }
        if let Some(mut invalid) = read.invalid {
            if invalid_utf8.is_none() {
                // The field the load stopped on is the one it reports, so the
                // FIRST one that is not UTF-8 is the one kept.
                invalid.field = Some(index);
                invalid_utf8 = Some(invalid);
            }
        }
    }
    SourceRecord {
        line,
        fields: texts,
        invalid_utf8,
        replaced,
    }
}

/// One field's bytes, read as the text they load as.
#[derive(Debug)]
pub(super) struct FieldText {
    /// The text itself for valid UTF-8, the text with every invalid sequence
    /// replaced for a load that replaces them, and otherwise the text as far as
    /// it reads.
    pub(super) text: String,
    /// The first invalid sequence the bytes carry, for a load that does not
    /// replace them.
    pub(super) invalid: Option<InvalidUtf8>,
    /// Whether an invalid sequence WAS replaced in it.
    pub(super) replaced: bool,
}

/// Read one field's bytes as the text they load as.
pub(super) fn field_text(bytes: &[u8], replacement: Option<char>) -> FieldText {
    match std::str::from_utf8(bytes) {
        Ok(text) => FieldText {
            text: text.to_string(),
            invalid: None,
            replaced: false,
        },
        Err(error) => match replacement {
            Some(character) => FieldText {
                text: replaced(bytes, character),
                invalid: None,
                replaced: true,
            },
            None => FieldText {
                text: String::from_utf8_lossy(bytes).into_owned(),
                invalid: Some(first_invalid(bytes, &error)),
                replaced: false,
            },
        },
    }
}

/// The bytes with every invalid UTF-8 sequence replaced by `character`: one
/// replacement per sequence, whatever the length of the sequence, which is what
/// `ACCEPTINVCHARS` loads in place of "each invalid UTF-8 character".
fn replaced(bytes: &[u8], character: char) -> String {
    let mut text = String::new();
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(tail) => {
                text.push_str(tail);
                return text;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                if let Ok(head) = std::str::from_utf8(&rest[..valid]) {
                    text.push_str(head);
                }
                text.push(character);
                match error.error_len() {
                    Some(length) => rest = &rest[valid.saturating_add(length).min(rest.len())..],
                    // The data ends inside the sequence, so there is nothing
                    // after it to read.
                    None => return text,
                }
            }
        }
    }
}

/// The first invalid UTF-8 sequence of `bytes`, as the error `std` reported for
/// them describes it.
fn first_invalid(bytes: &[u8], error: &std::str::Utf8Error) -> InvalidUtf8 {
    let offset = error.valid_up_to();
    let sequence = match error.error_len() {
        Some(length) => &bytes[offset..offset.saturating_add(length).min(bytes.len())],
        // Nothing is wrong with these bytes except that the data ends before the
        // sequence they begin is complete, so the whole tail is the sequence.
        None => &bytes[offset..],
    };
    InvalidUtf8 {
        field: None,
        hex: hex_sequence(sequence),
        ordinal: utf8_error_ordinal(bytes.get(offset).copied(), error.error_len()),
        offset: i64::try_from(offset).unwrap_or(i64::MAX),
    }
}

/// A byte sequence as the load reports it: each byte in lower-case hexadecimal,
/// one group per byte.
fn hex_sequence(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<String>>()
        .join(" ")
}

/// Which of the ways a byte string fails to be UTF-8 this one is, as the
/// ordinal the load's reason reports. They are the four a decoder can tell
/// apart, from the byte it stopped on and whether the data ran out there:
///
/// 1. a byte no UTF-8 encoding carries anywhere (`c0`, `c1`, `f5`–`ff`);
/// 2. a sequence the data ends in the middle of;
/// 3. a continuation byte (`80`–`bf`) where a sequence has to start;
/// 4. a sequence whose continuation bytes do not follow its lead byte, or one
///    that encodes a code point UTF-8 excludes — an overlong form, or a
///    surrogate.
fn utf8_error_ordinal(first: Option<u8>, error_len: Option<usize>) -> u8 {
    match first {
        Some(0xc0 | 0xc1 | 0xf5..=0xff) => 1,
        Some(0x80..=0xbf) => 3,
        _ if error_len.is_none() => 2,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One byte string and what reading it as a field reports.
    struct TextRow {
        case: &'static str,
        bytes: &'static [u8],
        /// The hex sequence and ordinal the load reports, or `None` when the
        /// bytes are valid UTF-8.
        invalid: Option<(&'static str, u8)>,
        /// The text a load replacing invalid sequences with `?` loads.
        replaced: &'static str,
    }

    /// RULE: a field whose bytes are not valid UTF-8 reports the sequence that
    /// broke the decoding in hexadecimal and which way it did, and a load that
    /// replaces invalid sequences loads one replacement character per sequence.
    ///
    /// The rows span every way a byte string fails UTF-8 — a byte no encoding
    /// carries, a truncated sequence, a stray continuation byte, a surrogate and
    /// an overlong form — beside valid ASCII and valid multi-byte text.
    #[test]
    fn a_field_reports_the_sequence_that_broke_its_decoding() {
        let rows = [
            TextRow {
                case: "valid ASCII",
                bytes: b"alpha",
                invalid: None,
                replaced: "alpha",
            },
            TextRow {
                case: "valid multi-byte text",
                bytes: "pr\u{fc}fung \u{1f600}".as_bytes(),
                invalid: None,
                replaced: "pr\u{fc}fung \u{1f600}",
            },
            TextRow {
                case: "a byte no UTF-8 encoding carries",
                bytes: b"a\xffb",
                invalid: Some(("ff", 1)),
                replaced: "a?b",
            },
            TextRow {
                case: "a lead byte the data ends after",
                bytes: b"ab\xe2\x82",
                invalid: Some(("e2 82", 2)),
                replaced: "ab?",
            },
            TextRow {
                case: "a stray continuation byte",
                bytes: b"a\xbfb",
                invalid: Some(("bf", 3)),
                replaced: "a?b",
            },
            TextRow {
                case: "a surrogate code point",
                bytes: b"a\xed\xa0\x80b",
                invalid: Some(("ed", 4)),
                replaced: "a???b",
            },
            TextRow {
                case: "an overlong encoding",
                bytes: b"a\xc0\xafb",
                invalid: Some(("c0", 1)),
                replaced: "a??b",
            },
            TextRow {
                case: "two invalid sequences",
                bytes: b"\xffa\xff",
                invalid: Some(("ff", 1)),
                replaced: "?a?",
            },
        ];

        for row in rows {
            let read = field_text(row.bytes, None);
            assert!(
                !read.replaced,
                "case {:?}: a load naming no replacement replaces nothing",
                row.case
            );
            let invalid = read.invalid;
            let reported = invalid
                .as_ref()
                .map(|invalid| (invalid.hex.as_str(), invalid.ordinal));
            assert_eq!(
                reported, row.invalid,
                "case {:?}: expected {:?}, got {reported:?}",
                row.case, row.invalid
            );
            if let Some((hex, ordinal)) = row.invalid {
                let reason = invalid.expect("an invalid sequence was reported").reason();
                assert_eq!(
                    reason,
                    format!(
                        "String contains invalid or unsupported UTF8 codepoints. Bad UTF8 hex \
                         sequence: {hex} (error {ordinal})"
                    ),
                    "case {:?}: the reason must name the sequence, got {reason:?}",
                    row.case
                );
            }
            let accepted = field_text(row.bytes, Some('?'));
            assert!(
                accepted.invalid.is_none(),
                "case {:?}: a load that replaces invalid sequences rejects nothing, got {:?}",
                row.case,
                accepted.invalid
            );
            assert_eq!(
                accepted.replaced,
                row.invalid.is_some(),
                "case {:?}: a replacement is logged exactly when the bytes carried an invalid \
                 sequence",
                row.case
            );
            assert_eq!(
                accepted.text, row.replaced,
                "case {:?}: expected {:?}, got {:?}",
                row.case, row.replaced, accepted.text
            );
        }
    }
}
