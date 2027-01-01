// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata a write carries, as the object stores it and as a read states it.
//!
//! "When uploading an object, you can also assign metadata to the object. You provide this
//! optional information as a name-value pair when you send a PUT or POST Object request"
//! (`PutObjectRequest$Metadata`), and the pairs travel as the `x-amz-meta-`-prefixed HEADERS
//! of that request and of every answer that reports them (`Metadata` is bound
//! `httpPrefixHeaders "x-amz-meta-"` on the writes and on `GetObjectOutput` /
//! `HeadObjectOutput` alike —
//! `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`).
//!
//! The model declares no charset, no encoding and no canonical form on `Metadata`, on its value
//! shape `MetadataValue` or on any member that carries it. What a header field can CARRY is another
//! matter: a field value is a byte string that declares no charset — "words of \*TEXT MAY contain
//! characters from character sets other than ISO-8859-1 only when encoded" (RFC 2616, *Message
//! Headers*) — so a client that wants text outside US-ASCII carried as plain ASCII states it as an
//! RFC 2047 ENCODED WORD (`=?<charset>?<encoding>?<text>?=`, in the `B` or the `Q` encoding).
//!
//! RULE: a pair whose value arrives as an encoded word states the TEXT that word spells, so the
//! word is DECODED before the object stores it ([`stored_user_metadata`]) — the encoding is how the
//! text travelled, not part of it. Two writes of one text therefore store one value whichever
//! spelling each chose: its `B` word, its `Q` word, either in any charset a reading recovers. A
//! value that is no encoded word is text the client meant literally and is stored byte for byte —
//! plain text, a base64 blob, a digest over the metadata, and text that merely resembles a word
//! alike.
//!
//! A read states the value the object holds ([`reported_metadata_value`]). The ONE thing it cannot
//! replay is a value a RESPONSE header field cannot carry — a byte outside the visible US-ASCII
//! such a field value admits, which is exactly what the decoded text of a word carries
//! ([`carried_as_itself`] says why such a byte cannot leave this process) — and such a value is
//! stated as the `Q` word of that text ([`canonical_encoded_word`]) rather than being dropped, so
//! the two spellings a client may have written come back as that one word.
//!
//! A pair carrying a byte outside the visible US-ASCII a text copy of a header value admits
//! (`http::HeaderValue::to_str`) reaches no deserialized `Metadata` map at all, and is stored as
//! the text its bytes spell rather than being dropped ([`stored_user_metadata`]).

use ::std::collections::{BTreeMap, HashMap};

/// The marks around an RFC 2047 encoded word: `=?` opens it and `?=` closes it.
const ENCODED_WORD_OPEN: &str = "=?";
/// See [`ENCODED_WORD_OPEN`].
const ENCODED_WORD_CLOSE: &str = "?=";
/// What separates an encoded word's fields inside those marks (RFC 2047, *Syntax of
/// encoded-words*).
const ENCODED_WORD_SEPARATOR: char = '?';

/// The charset the word a read states such text in names: UTF-8, the encoding of the text the
/// object holds, which is Rust text and so is already UTF-8.
const CANONICAL_CHARSET: &str = "UTF-8";

/// The ENCODING that word names — `Q`, the quoted-printable-like spelling in which "any 8-bit
/// value may be represented by `=` followed by two hexadecimal digits" and "characters other than
/// `=`, `?` and `_` … may be represented as themselves" (RFC 2047, *The "Q" encoding*), which is
/// the form S3 states such a value in (recorded behaviour). It keeps the ASCII of the text
/// readable where the `B` encoding would base64 the whole of it.
const CANONICAL_ENCODING: &str = "Q";

/// The ASCII space, which a `Q` word may spell as `_` (RFC 2047, *The "Q" encoding*) — and which
/// is therefore one of the characters that cannot stand for itself inside one.
const Q_SPACE: &str = "_";

/// The prefix the pairs of a write travel under, which the model binds the `Metadata` map of
/// every write with (`smithy_query(query="operation",operation="PutObject")` reports
/// `Metadata: {httpPrefixHeaders: "x-amz-meta-"}`) and whose own binding strips it off the name
/// each pair is stored under.
pub const METADATA_HEADER_PREFIX: &str = "x-amz-meta-";

/// The user-defined metadata a write STORES, given the pairs its `x-amz-meta-` headers
/// carried: the TEXT each value states ([`stored_metadata_text`]).
///
/// The names are kept exactly as the request sent them, and the order is the map's own, which
/// is what makes two writes of the same pairs store the same metadata.
///
/// `metadata` is the map the write's own binding deserialized and `parts` is the request AS IT
/// ARRIVED, which is what fills in the pairs that map could not carry: a pair carrying a byte
/// outside the visible US-ASCII a text copy of a header value admits reaches no `Metadata` map
/// at all, and a write reading its pairs from that map alone would store nothing for it, so
/// such a pair is stored from the field's own octets ([`field_text`]). A pair the map DOES
/// carry is the one kept: that is the value this write's own deserialization settled on, which
/// is the header's own text, and its octets are the field's own, because a text copy of a field
/// holds only bytes that stand for themselves.
pub fn stored_user_metadata(
    metadata: Option<&HashMap<String, String>>,
    parts: &::http::request::Parts,
) -> BTreeMap<String, String> {
    let mut stored: BTreeMap<String, String> = metadata
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), stored_metadata_value(value)))
        .collect();
    for (name, value) in parts.headers.iter() {
        let Some(pair) = name.as_str().strip_prefix(METADATA_HEADER_PREFIX) else {
            continue;
        };
        stored
            .entry(pair.to_string())
            .or_insert_with(|| stored_metadata_text(value.as_bytes()));
    }
    stored
}

/// The text a pair whose value arrived as TEXT states: the text an encoded word spells
/// ([`decoded_words`]), or that text itself where it carries no word.
///
/// What a pair the write's own binding deserialized is read by, and what a pair a BROWSER FORM
/// submitted is read by through it: such a value is already text, so its own characters are what
/// it states where no word is in it — unlike a field read from the request's own octets
/// ([`stored_metadata_text`]), whose bytes a reading has to settle first.
fn stored_metadata_value(value: &str) -> String {
    decoded_words(value.as_bytes()).unwrap_or_else(|| value.to_string())
}

/// The text a pair whose field carried `value` STATES, which is what the object holds: the text an
/// encoded word spells ([`decoded_words`]), or the octets the field carried as the text they
/// spell ([`field_text`]).
pub fn stored_metadata_text(value: &[u8]) -> String {
    decoded_words(value).unwrap_or_else(|| field_text(value))
}

/// The text the RFC 2047 encoded words in `value` spell, or `None` for a value carrying none this
/// grammar admits — which is what leaves the value to be read as the text it already states.
///
/// A value that arrives as an encoded word states the text that word spells, so the word is
/// DECODED: the charset and the encoding say how the text was carried over a field that
/// admits only ASCII, which makes them part of the transfer rather than of the value — "an
/// 'encoded-word' may be used … to replace a 'word' entity within a 'phrase'", and a reader of
/// such a field "must parse and decode" it (RFC 2047, *MIME Part Three: Message Header
/// Extensions*). Two clients stating one text therefore store one value however each spelled it:
/// its `B` word, its `Q` word, either in any charset a reading recovers.
///
/// The decoding is the message-header format's own implementation (the `rfc2047-decoder` crate),
/// so the grammar is read by the crate that publishes it rather than a second time here: both
/// encodings, the charset labels, and a word among surrounding clear text alike. A word LONGER
/// than the 75 characters RFC 2047 bounds one at is decoded all the same: that bound is there so
/// a MAIL header can be folded across lines at the whitespace between words, and an HTTP field
/// value may not be folded at all (RFC 9110 deprecates obs-fold, and HTTP/2 cannot express it),
/// so a client with a long value has no second word to put the rest in. What bounds the text is
/// the metadata ceiling the write is judged against ([`super::MAX_OBJECT_METADATA_BYTES`]).
///
/// `None` for a value with no word in it at all, and for one whose word that grammar does not
/// admit — a field too many, whitespace inside the encoded text — which is text the client meant
/// literally, so it is stored as it stands rather than guessed at. A word whose charset LABEL
/// names no registered reading is still a word the grammar admits, and its encoded bytes are read
/// as the text they spell.
fn decoded_words(value: &[u8]) -> Option<String> {
    // A value holding no opening mark holds no word, and almost every pair holds none: the
    // format's own reader is asked only about a value that could carry one.
    if !value.windows(ENCODED_WORD_OPEN.len()).any(|window| {
        window == ENCODED_WORD_OPEN.as_bytes()
    }) {
        return None;
    }
    ::rfc2047_decoder::Decoder {
        // The word-length bound belongs to a mail header, not to this field (see above), so a
        // word past it is decoded rather than left as it stands.
        too_long_encoded_word: ::rfc2047_decoder::RecoverStrategy::Decode,
    }
    .decode(value)
    .ok()
}

/// `value`'s bytes as the text they spell: the ISO-8859-1 characters each byte names, the charset
/// a field value's bytes are read in when they are read as text at all — "words of \*TEXT MAY
/// contain characters from character sets other than ISO-8859-1 only when encoded" (RFC 2616,
/// *Message Headers*), so the charset a field value's own octets state is that one.
///
/// The mapping is ONE byte to ONE character, which is what makes it REVERSIBLE: the bytes the
/// field carried are recoverable from the text, so the value a read reports re-states exactly the
/// octets the write sent ([`reported_metadata_value`] re-spells them where a response field cannot
/// carry them as themselves). Reading the same bytes as UTF-8 instead would collapse a multi-byte
/// sequence onto one character, and the value reported back would carry FEWER octets than the
/// write sent — the metadata channel is opaque bytes, so that is a loss.
///
/// The SAME reading the system-metadata half of this store gives a header's bytes
/// ([`super::system_metadata`] shares this function), so one request's `Content-Disposition` and
/// its `x-amz-meta-` pair cannot be read as two different texts.
pub(super) fn field_text(value: &[u8]) -> String {
    value.iter().copied().map(char::from).collect()
}

/// How large the user-defined metadata a write SUBMITTED is: the bytes of every `x-amz-meta-`
/// header FIELD the request carried, summed over the pair's name (the part below the prefix,
/// which is the name the pair is stored under) and its value — "the sum of the number of bytes in
/// the UTF-8 encoding of each key and value" (Amazon S3 User Guide, *Working with object
/// metadata*) — TOGETHER WITH every other header the write carries whose value S3 holds in that
/// same metadata.
///
/// There is one such header, and the model says so: "Amazon S3 stores the value of this header in
/// the object metadata" (`PutObjectRequest$WebsiteRedirectLocation`, bound to
/// [`super::WEBSITE_REDIRECT_LOCATION_HEADER`]). Its key is that header's own name, the name the
/// value is held under, and it is measured with its value exactly as a pair is — so a write whose
/// redirect alone fills the budget is past the ceiling even though it carries no `x-amz-meta-`
/// pair at all, which is what a client trimming an over-large write has to be told.
///
/// What [`super::MAX_OBJECT_METADATA_BYTES`] bounds. The refusal S3 answers a write past it with
/// is about the metadata HEADERS the request carried ("Your metadata headers exceed the maximum
/// allowed metadata size"), and that is what the total is summed over: every field AS SUBMITTED,
/// so a request that sends one name several times carried each of those fields, where the pairs
/// the object would hold keep one value per name ([`stored_user_metadata`] collapses them).
/// Measured off the request rather than off the object, so the total a refusal reports is the
/// request's own — which is what a caller trims its headers by.
///
/// The transport headers a framed upload carries (`content-encoding: aws-chunked`,
/// `transfer-encoding`, the trailer the body's checksum arrives in) are NOT metadata of the
/// object: they describe how the request's bytes travelled, and none of them is a value S3 is
/// documented to store in the object metadata, so none counts here.
///
/// A field is measured by the OCTETS it carried, which for a value a text copy of the request can
/// hold is the length of that text and for one it cannot is the length of the bytes themselves.
pub fn submitted_metadata_bytes(parts: &::http::request::Parts) -> usize {
    let pairs: usize = parts
        .headers
        .iter()
        .filter_map(|(name, value)| {
            name.as_str()
                .strip_prefix(METADATA_HEADER_PREFIX)
                .map(|pair| pair.len() + value.as_bytes().len())
        })
        .sum();
    let redirect = parts
        .headers
        .get(super::WEBSITE_REDIRECT_LOCATION_HEADER)
        .map_or(0, |value| {
            super::WEBSITE_REDIRECT_LOCATION_HEADER.len() + value.as_bytes().len()
        });
    pairs + redirect
}

/// The user-defined metadata a READ of the object REPORTS, given the pairs it stores: every
/// value as the object holds it ([`reported_metadata_value`]).
///
/// The map every reader's `Metadata` member is filled from, so a read and a head of one object
/// report one metadata.
pub fn reported_user_metadata(metadata: &BTreeMap<String, String>) -> HashMap<String, String> {
    metadata
        .iter()
        .map(|(name, value)| (name.clone(), reported_metadata_value(value)))
        .collect()
}

/// One stored metadata value as a read states it: the TEXT the object holds, in the one spelling a
/// response field value can carry it in.
///
/// What a read reports is the text the write stored and nothing else: plain text, a base64 blob and
/// a digest a client compares against the bytes it sent all come back as they stand. Nothing here
/// decodes a value — the word a write arrived as was already read for its text on the way in
/// ([`stored_metadata_text`]), so a value whose decoded text is ITSELF an encoding of other text
/// keeps that inner layer.
///
/// The ONE value not carried as it stands is one a RESPONSE field value cannot hold — a byte
/// outside the visible US-ASCII, which is what the text of a word outside US-ASCII carries and what
/// a write sending raw bytes stores, or a control character — which is reported as the RFC 2047
/// encoded word of the text it holds ([`canonical_encoded_word`]), the one ASCII form a field value
/// can state such text in, rather than being dropped. That is also why every spelling a client may
/// have written one text in comes back as that ONE word.
///
/// That word is ONE, however long the text: the word-length bound of RFC 2047 is there so a MAIL
/// header can be folded across lines at the whitespace between words, and an HTTP field value may
/// not be folded at all (RFC 9110 deprecates obs-fold, and HTTP/2 cannot express it), so a value
/// split into several words could not be carried. What bounds the text is the metadata ceiling
/// the write is already judged against ([`super::Object::metadata_bytes`]).
pub fn reported_metadata_value(value: &str) -> String {
    match value.bytes().all(carried_as_itself) {
        true => value.to_string(),
        false => canonical_encoded_word(value),
    }
}

/// `text` as the RFC 2047 encoded word of it: the `Q` encoding, over UTF-8.
///
/// Every byte of the text's UTF-8 spelling that a `Q` word may state as itself does — "characters
/// other than `=`, `?` and `_` … may be represented as themselves" — the space is written as `_`
/// ([`Q_SPACE`]) and every other byte as "`=` followed by two hexadecimal digits" (RFC 2047, *The
/// "Q" encoding*), which is how the bytes outside US-ASCII the word exists for are carried. The
/// hexadecimal is upper-case, the case that section's own grammar writes it in.
///
/// `pub(super)`: the SYSTEM-metadata half of this store states a text a response field value
/// cannot carry the same way ([`super::system_metadata`]), so the two report one text as one
/// value.
pub(super) fn canonical_encoded_word(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        match byte {
            b' ' => encoded.push_str(Q_SPACE),
            b'=' | b'?' | b'_' => encoded.push_str(&hex_escape(byte)),
            byte if carried_as_itself(byte) && byte != b'\t' => encoded.push(char::from(byte)),
            byte => encoded.push_str(&hex_escape(byte)),
        }
    }
    format!(
        "{ENCODED_WORD_OPEN}{CANONICAL_CHARSET}{ENCODED_WORD_SEPARATOR}{CANONICAL_ENCODING}\
         {ENCODED_WORD_SEPARATOR}{encoded}{ENCODED_WORD_CLOSE}"
    )
}

/// One byte as the escape a `Q` word states it with: `=` and its two upper-case hexadecimal
/// digits.
fn hex_escape(byte: u8) -> String {
    format!("={byte:02X}")
}

/// Whether a response header field value can carry `byte` as itself: the visible US-ASCII
/// characters, the space and the horizontal tab.
///
/// The bytes outside that set are `obs-text` as far as HTTP is concerned (RFC 9110 §5.5), but
/// they cannot leave this process: a response reaches the wire as an `http::Response` whose
/// header values are built from TEXT (`vendor/smithy-server-runtime`'s
/// `http_response_from_runtime_api`, which hands each value to the builder as `&str` and refuses
/// a byte outside the visible US-ASCII such a value admits), so a read that reported such a byte
/// as itself could send no response at all.
///
/// `pub(super)`: see [`canonical_encoded_word`].
pub(super) fn carried_as_itself(byte: u8) -> bool {
    matches!(byte, b'\t' | 0x20..=0x7e)
}

#[cfg(test)]
mod tests {
    use ::base64::Engine as _;

    use super::*;

    /// RULE: a value that arrives as an RFC 2047 encoded word states the TEXT that word spells,
    /// so the object holds that text; every other value is held as the octets the field carried.
    ///
    /// The rows differ along what the rule generalises over: the ENCODING one text is spelled in
    /// (both of RFC 2047's), the case of the charset and encoding labels, the charset itself, the
    /// scripts the text is written in, a word among clear text — beside the values that are no
    /// word at all: a word's own marks in ordinary text, a base64 blob, text carrying a space or
    /// a tab, a word the grammar does not admit, and the empty value.
    #[test]
    fn a_metadata_value_states_the_text_its_spelling_carries() {
        let rows = [
            ("the Q encoding of text outside US-ASCII", "=?UTF-8?Q?caf=C3=A9?=", "café"),
            ("the B encoding of that same text", "=?UTF-8?B?Y2Fmw6k=?=", "café"),
            ("a lower-cased charset and encoding", "=?utf-8?q?caf=C3=A9?=", "café"),
            (
                "the Q word of the same text's ISO-8859-1 bytes",
                "=?ISO-8859-1?Q?caf=E9?=",
                "café",
            ),
            (
                "a word whose text carries a space",
                "=?UTF-8?Q?caf=C3=A9_au_lait?=",
                "café au lait",
            ),
            (
                "a B word of text in two scripts",
                "=?UTF-8?B?Y2Fmw6kg5pel5pys6Kqe?=",
                "café 日本語",
            ),
            ("a word whose own text is US-ASCII", "=?UTF-8?Q?plain_note?=", "plain note"),
            ("ordinary text", "a plain value", "a plain value"),
            ("ordinary text carrying one of a word's marks", "why?=", "why?="),
            (
                "a base64 blob a client compares with what it wrote",
                "Y2Fmw6k=",
                "Y2Fmw6k=",
            ),
            (
                "text carrying the characters a Q word reserves",
                "a=b?c_d e",
                "a=b?c_d e",
            ),
            ("text carrying a tab", "left\tright", "left\tright"),
            (
                "a word with whitespace inside it, which the grammar admits none of",
                "=?UTF-8?Q?caf =C3=A9?=",
                "=?UTF-8?Q?caf =C3=A9?=",
            ),
            (
                "a word whose charset label names no registered reading, whose bytes are read \
                 as the text they spell",
                "=?x-private?B?Y2Fm?=",
                "caf",
            ),
            (
                "a word among clear text, which states that text too",
                "note: =?UTF-8?Q?caf=C3=A9?= here",
                "note: café here",
            ),
            ("the empty value", "", ""),
        ];
        for (case, sent, expected) in rows {
            let stored = stored_user_metadata(
                Some(&HashMap::from([("note".to_string(), sent.to_string())])),
                &write_parts(&[]),
            );
            let held = stored.get("note").map(String::as_str);
            assert_eq!(
                held,
                Some(expected),
                "case {case:?}: expected the object to hold {expected:?}, got {held:?}"
            );
        }
    }

    /// Every pair of a write is stored under the name it arrived with, holding the text its
    /// value states — including the pair whose value no text copy of the request could carry,
    /// which the request's own headers are what state.
    #[test]
    fn every_pair_of_a_write_is_stored() {
        let q_word = "=?UTF-8?Q?caf=C3=A9?=";
        let b_word = "=?UTF-8?B?Y2Fmw6k=?=";
        let carried = HashMap::from([
            ("q-spelling".to_string(), q_word.to_string()),
            ("b-spelling".to_string(), b_word.to_string()),
            ("plain".to_string(), "value".to_string()),
        ]);
        // The write as it ARRIVED: the three pairs above beside one whose value carries a byte
        // outside US-ASCII, which no text copy of a header value holds and so is in no map.
        let sent = write_parts(&[
            ("x-amz-meta-q-spelling", q_word.as_bytes()),
            ("x-amz-meta-b-spelling", b_word.as_bytes()),
            ("x-amz-meta-plain", b"value"),
            ("x-amz-meta-bytes", b"caf\xe9"),
        ]);
        let stored = stored_user_metadata(Some(&carried), &sent);
        for (case, name, expected) in [
            ("the Q spelling states its text", "q-spelling", "café"),
            ("the B spelling states the same text", "b-spelling", "café"),
            ("ordinary text is stored as sent", "plain", "value"),
            ("bytes outside US-ASCII state the text they spell", "bytes", "café"),
        ] {
            let held = stored.get(name).map(String::as_str);
            assert_eq!(
                held,
                Some(expected),
                "case {case:?}: expected {expected:?} under {name:?}, got {stored:?}"
            );
        }
        let nothing = write_parts(&[]);
        assert!(
            stored_user_metadata(None, &nothing).is_empty(),
            "a write carrying no metadata stores none, got {:?}",
            stored_user_metadata(None, &nothing)
        );
    }

    /// RULE over the OCTETS a pair carries: the channel is opaque bytes, so the value a read
    /// reports re-states EXACTLY the octets the write's header carried — a value no text copy of
    /// the request can hold is read as the one character its byte names (ISO-8859-1), and the
    /// word a read states such text in carries those very octets again.
    ///
    /// The rows differ along the bytes the field carried: bytes that ARE valid UTF-8 (which a
    /// UTF-8 reading would collapse onto fewer octets), bytes that are not, a lone high byte, a
    /// two-byte sequence, a three-byte one, and bytes mixed with US-ASCII.
    #[test]
    fn a_pair_reports_exactly_the_octets_the_write_carried() {
        let rows: &[(&str, &[u8])] = &[
            ("the UTF-8 of one accented letter", b"caf\xc3\xa9"),
            ("bytes that are no UTF-8 at all", b"caf\xe9"),
            ("a lone high byte", b"\xff"),
            ("the UTF-8 of a three-byte character", b"\xe6\x97\xa5\xe6\x9c\xac"),
            ("high bytes mixed with US-ASCII", b"a\xc3\xa9b\xe9c"),
            ("US-ASCII alone", b"plain value"),
        ];
        for (case, carried) in rows {
            let stored = stored_user_metadata(
                None,
                &write_parts(&[("x-amz-meta-note", carried)]),
            );
            let held = stored.get("note").map(String::as_str).unwrap_or_default();
            // Every byte of the field is one character of the stored text, so the octets are
            // recoverable from what the object holds.
            let recovered: Vec<u8> = held.chars().map(|held| held as u32 as u8).collect();
            assert_eq!(
                recovered.as_slice(),
                *carried,
                "case {case:?}: the stored text {held:?} must spell the octets the field carried"
            );
            // And what a read reports re-states those same octets: either the value itself,
            // where a response field can carry it, or the encoded word of that text, whose
            // charset is the UTF-8 the stored text encodes to.
            let reported = reported_metadata_value(held);
            let reported_octets = match encoded_word_octets(&reported) {
                Some(octets) => octets,
                None => reported.clone().into_bytes(),
            };
            assert_eq!(
                reported_octets.as_slice(),
                *carried,
                "case {case:?}: the reported {reported:?} must re-state the octets the field \
                 carried, got {reported_octets:?}"
            );
        }
    }

    /// The octets an RFC 2047 `Q` word over UTF-8 states, read back the way a client reads one:
    /// the escapes and the literals are the word's UTF-8 bytes, and the text they spell is read
    /// as the ISO-8859-1 a field value's own octets are ([`field_text`]).
    fn encoded_word_octets(reported: &str) -> Option<Vec<u8>> {
        let encoded = reported
            .strip_prefix("=?UTF-8?Q?")?
            .strip_suffix(ENCODED_WORD_CLOSE)?;
        let mut utf8 = Vec::new();
        let mut rest = encoded.as_bytes();
        while let Some((head, tail)) = rest.split_first() {
            match head {
                b'=' => {
                    let (digits, after) = tail.split_at_checked(2)?;
                    let digits = ::std::str::from_utf8(digits).ok()?;
                    utf8.push(u8::from_str_radix(digits, 16).ok()?);
                    rest = after;
                }
                b'_' => {
                    utf8.push(b' ');
                    rest = tail;
                }
                byte => {
                    utf8.push(*byte);
                    rest = tail;
                }
            }
        }
        let text = String::from_utf8(utf8).ok()?;
        Some(text.chars().map(|held| held as u32 as u8).collect())
    }

    /// A write whose headers carried `headers`, as it arrived.
    fn write_parts(headers: &[(&str, &[u8])]) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("PUT").uri("/bucket/key");
        for (name, value) in headers {
            builder = builder.header(
                *name,
                ::http::HeaderValue::from_bytes(value).expect("the row must state a header"),
            );
        }
        builder
            .body(())
            .expect("the row must state a request")
            .into_parts()
            .0
    }

    /// RULE, over the SPELLINGS a client may choose for one text: every spelling states that one
    /// text, so a write stores one value whichever it chose and a read states that one value —
    /// the `B` word and the `Q` word of one text are ONE value, not two.
    ///
    /// The rows differ along the TEXT: one script, two scripts, text carrying a space, text
    /// carrying the characters a `Q` word reserves, and text that is US-ASCII — and each row is
    /// written in four spellings built from the text itself rather than pasted.
    #[test]
    fn every_spelling_of_one_text_stores_and_reports_one_value() {
        let texts = [
            ("one script", "café"),
            ("two scripts", "café crème 日本語"),
            ("text carrying a space", "café au lait"),
            ("text carrying the characters a Q word reserves", "a=b?c_d é"),
            ("text that is US-ASCII", "plain note"),
        ];
        for (case, text) in texts {
            for (spelling, sent) in [
                ("a B word over UTF-8", b_word(CANONICAL_CHARSET, text)),
                ("a B word over a lower-cased charset", b_word("utf-8", text)),
                ("a Q word", q_word(CANONICAL_CHARSET, text)),
                ("a Q word over a lower-cased charset", q_word("utf-8", text)),
            ] {
                let held = stored_metadata_text(sent.as_bytes());
                assert_eq!(
                    held, text,
                    "case {case:?} ({spelling}): expected the object to hold {text:?}, got \
                     {held:?}"
                );
                // And what a read states for it is one value for every spelling: the text
                // itself where a response field can carry it, and the `Q` word of that text
                // where it cannot.
                let reported = reported_metadata_value(&held);
                let owed = reported_metadata_value(text);
                assert_eq!(
                    reported, owed,
                    "case {case:?} ({spelling}): expected {owed:?}, got {reported:?}"
                );
                // And the value a client reads back is one it can write back: storing it again
                // holds the same text, so the round trip has a fixed point.
                let again = stored_metadata_text(reported.as_bytes());
                assert_eq!(
                    again, text,
                    "case {case:?} ({spelling}): writing the reported value back must hold \
                     {text:?}, got {again:?}"
                );
            }
        }
    }

    /// RULE: decoding removes the ONE layer the transfer added — the word itself — so a word
    /// whose text is ITSELF an encoding of other text keeps that inner layer, and the value a
    /// client compares with what it wrote is still there.
    ///
    /// The rows differ along the text the inner layer encodes and the outer encoding, each built
    /// from the text itself: a value decoded twice would come back with a layer collapsed.
    #[test]
    fn a_doubly_encoded_word_keeps_its_inner_layer() {
        for (case, text) in [
            ("one script", "café"),
            ("two scripts", "café 日本語"),
            ("text that is US-ASCII", "plain note"),
        ] {
            // The text's own UTF-8 bytes read back as ISO-8859-1 characters, then encoded as
            // UTF-8 again: the DOUBLE encoding a client that re-encodes an already-encoded
            // value sends.
            let doubled: String = text.bytes().map(char::from).collect();
            for (spelling, sent) in [
                ("a Q word of the doubled text", q_word(CANONICAL_CHARSET, &doubled)),
                ("a B word of the doubled text", b_word(CANONICAL_CHARSET, &doubled)),
            ] {
                let held = stored_metadata_text(sent.as_bytes());
                assert_eq!(
                    held, doubled,
                    "case {case:?} ({spelling}): expected the inner layer {doubled:?} to be what \
                     the object holds, got {held:?}"
                );
            }
        }
    }

    /// RULE over what the stored value CARRIES: a value a response field value can carry is
    /// reported as it stands, and a value it cannot — a byte outside the visible US-ASCII, or a
    /// control character — is reported as the RFC 2047 `Q` encoded word of that text.
    ///
    /// The rows differ along which bytes the stored text carries and how close it comes to a
    /// word's syntax: US-ASCII, US-ASCII with a tab, a base64 blob, text ending in a word's
    /// closing mark, a well-formed word, a word with a space inside it, a word with a field too
    /// many, a word in a charset no reading recovers, text outside US-ASCII (which only raw bytes
    /// store), a control character no field value may hold, and text outside US-ASCII carrying
    /// the three characters a `Q` word cannot state as themselves.
    #[test]
    fn a_value_is_reported_as_the_field_can_carry_it() {
        let rows = [
            ("US-ASCII text", "plain value", "plain value"),
            ("US-ASCII text carrying a tab", "left\tright", "left\tright"),
            ("a base64 blob that is no word", "Y2Fmw6k=", "Y2Fmw6k="),
            ("text ending in a word's closing mark", "why?=", "why?="),
            (
                "a well-formed Q word, which is echoed as written",
                "=?UTF-8?Q?caf=C3=A9?=",
                "=?UTF-8?Q?caf=C3=A9?=",
            ),
            (
                "a well-formed B word, which is echoed as written",
                "=?UTF-8?B?Y2Fmw6k=?=",
                "=?UTF-8?B?Y2Fmw6k=?=",
            ),
            (
                "a word with a space inside it, which no word may carry",
                "=?UTF-8?Q?caf =C3=A9?=",
                "=?UTF-8?Q?caf =C3=A9?=",
            ),
            (
                "a word with a field too many",
                "=?UTF-8?Q?a?b?=",
                "=?UTF-8?Q?a?b?=",
            ),
            (
                "a word in a charset no reading recovers",
                "=?x-private?B?Y2Fm?=",
                "=?x-private?B?Y2Fm?=",
            ),
            ("text outside US-ASCII", "café", "=?UTF-8?Q?caf=C3=A9?="),
            (
                "a control character no field value can carry",
                "left\nright",
                "=?UTF-8?Q?left=0Aright?=",
            ),
            (
                "text outside US-ASCII carrying the characters a Q word reserves",
                "a=b?c_d é",
                "=?UTF-8?Q?a=3Db=3Fc=5Fd_=C3=A9?=",
            ),
            ("the empty value", "", ""),
        ];
        for (case, stored, expected) in rows {
            let reported = reported_metadata_value(stored);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            // And what a read reports is always a value a response header field can carry,
            // whatever the object holds.
            assert!(
                reported.bytes().all(carried_as_itself),
                "case {case:?}: {reported:?} carries a byte no field value can hold"
            );
        }
    }

    /// RULE over the CHARSET a client states one text in: the charset a word names is no part of
    /// what a read reports either, so a word in any charset — one this process could read its
    /// bytes in, and one no reading recovers — comes back exactly as the object holds it.
    ///
    /// The rows differ along the charset and the encoding the client chose, with each word's bytes
    /// taken from the text's own spelling in that charset.
    #[test]
    fn a_word_in_another_charset_is_reported_as_written() {
        let text = "café";
        let latin1: Vec<u8> = text.chars().map(|held| held as u32 as u8).collect();
        for (case, stored) in [
            (
                "the B word of its ISO-8859-1 bytes",
                format!(
                    "=?ISO-8859-1?B?{}?=",
                    ::base64::engine::general_purpose::STANDARD.encode(&latin1)
                ),
            ),
            (
                "the Q word of its ISO-8859-1 bytes",
                format!("=?iso-8859-1?Q?{}?=", hex_escaped(&latin1)),
            ),
            (
                "the US-ASCII word of text that is US-ASCII",
                "=?us-ascii?Q?plain=5Fnote?=".to_string(),
            ),
            (
                "a word whose charset no reading of a field's bytes recovers",
                "=?x-private?B?Y2Fm?=".to_string(),
            ),
        ] {
            let reported = reported_metadata_value(&stored);
            assert_eq!(
                reported, stored,
                "case {case:?}: expected {stored:?} back, got {reported:?}"
            );
        }
    }

    /// `text` spelled as an RFC 2047 `B` word under `charset`, over its UTF-8 bytes.
    fn b_word(charset: &str, text: &str) -> String {
        format!(
            "=?{charset}?B?{}?=",
            ::base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
        )
    }

    /// `text` spelled as an RFC 2047 `Q` word under `charset`, over its UTF-8 bytes: the most
    /// conservative spelling a client may choose, every byte written as its hex escape
    /// ([`hex_escaped`]), so a row differs from the canonical word in every byte it can.
    fn q_word(charset: &str, text: &str) -> String {
        format!("=?{charset}?Q?{}?=", hex_escaped(text.as_bytes()))
    }

    /// `bytes` as the encoded text of a `Q` word, each byte written as `=` and its two upper-case
    /// hex digits — which the `Q` encoding admits for any byte at all (RFC 2047, *The "Q"
    /// encoding*).
    fn hex_escaped(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|byte| format!("={byte:02X}"))
            .collect::<String>()
    }
}
