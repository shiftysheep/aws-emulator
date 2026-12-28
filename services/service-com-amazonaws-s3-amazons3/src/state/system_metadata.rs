// SPDX-License-Identifier: CC0-1.0

//! The SYSTEM-metadata header values a write carries, as the object stores them.
//!
//! A write binds one member per system-metadata header — `Cache-Control`, `Content-Disposition`,
//! `Content-Encoding`, `Content-Language` and `Content-Type` are plain strings on `PutObject`,
//! `CopyObject` and `CreateMultipartUpload` alike
//! (`smithy_query(query="operation",operation="PutObject,CopyObject,CreateMultipartUpload")`) —
//! and the model declares no charset, no encoding and no canonical form on any of them. The value
//! is therefore the caller's own: S3 keeps what the write sent and replays it on every read of the
//! object.
//!
//! What a header field can CARRY is another matter. A field value is a byte string — "words of
//! \*TEXT MAY contain characters from character sets other than ISO-8859-1 only when encoded"
//! (RFC 2616, *Message Headers*) — so a disposition naming a file whose name is written in
//! ISO-8859-1, which is the ordinary way a client states a non-ASCII filename, carries bytes that
//! no TEXT copy of the request holds: the deserialized member of such a write is `None`, because
//! the header reached no text copy at all. A write reading its value from that member alone would
//! store nothing for it, and every later read would report the object as having been written
//! without one.
//!
//! RULE: a write stores the value its header CARRIED, and a read replays it. The member is kept
//! when the request's own deserialization settled on one, and otherwise the value is read off the
//! request as it arrived ([`stored_header_value`]) — so what the object holds is the text the sent
//! bytes spell, whichever of the two states it — and every read reports that value as it stands
//! wherever a response field value can carry it ([`reported_header_value`]), because the value is
//! the caller's own and nothing here re-spells it.

/// The value a write STORES for the system-metadata header `header`, given the member its own
/// binding deserialized and the request AS IT ARRIVED.
///
/// `member` is the deserialized value and is what is kept whenever the write's own deserialization
/// produced one: that is the header's own text. `None` is the case the rule above is about — a
/// value no text copy of the request could carry — so the bytes the header arrived with are read
/// instead and stored as the text they spell, by the reading its `x-amz-meta-` sibling gets
/// (`super::user_metadata`'s own `field_text`). A write that sent no such header at all stores
/// nothing, exactly as before.
#[must_use]
pub fn stored_header_value(
    member: Option<&str>,
    parts: &::http::request::Parts,
    header: &str,
) -> Option<String> {
    match member {
        Some(value) => Some(value.to_string()),
        None => parts
            .headers
            .get(header)
            .map(|value| super::user_metadata::field_text(value.as_bytes())),
    }
}

/// The value a READ reports for a system-metadata header the object holds: that value itself,
/// wherever a response field value can carry it.
///
/// A read replays what the object holds — the value is the caller's own, so a header value is
/// reported byte for byte. Two values it cannot replay as they stand are reported as the RFC 2047
/// encoded word of the text they state ([`super::reported_metadata_value`] applies the identical
/// reading to the sibling `x-amz-meta-` value, so one stored text is reported one way whichever
/// header carries it): one carrying a byte no response field value can state as itself (a byte
/// outside the visible US-ASCII, which an ISO-8859-1 filename travels as and which only a write
/// sending raw bytes stores), and one that IS an encoded word, which states its text in the one
/// canonical spelling of it.
#[must_use]
pub fn reported_header_value(stored: &str) -> String {
    super::user_metadata::reported_metadata_value(stored)
}

/// The header `Content-Disposition` travels on, which `PutObject$ContentDisposition` and the
/// `ContentDisposition` of every read bind (`smithy_query(query="operation",operation="PutObject")`
/// reports `ContentDisposition: {httpHeader: "Content-Disposition"}`).
pub const CONTENT_DISPOSITION_HEADER: &str = "content-disposition";

/// See [`CONTENT_DISPOSITION_HEADER`]; `PutObject$CacheControl` binds this one.
pub const CACHE_CONTROL_HEADER: &str = "cache-control";

/// See [`CONTENT_DISPOSITION_HEADER`]; `PutObject$ContentEncoding` binds this one.
pub const CONTENT_ENCODING_HEADER: &str = "content-encoding";

/// See [`CONTENT_DISPOSITION_HEADER`]; `PutObject$ContentLanguage` binds this one.
pub const CONTENT_LANGUAGE_HEADER: &str = "content-language";

/// See [`CONTENT_DISPOSITION_HEADER`]; `PutObject$ContentType` binds this one.
pub const CONTENT_TYPE_HEADER: &str = "content-type";

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: the case, the bytes the write's header carried (`None` for a
    /// write that sent no such header), and the value the object must then hold.
    type Row = (&'static str, Option<&'static [u8]>, Option<&'static str>);

    /// RULE: a write stores the value its system-metadata header carried — the deserialized
    /// member where there is one, and otherwise the text the sent bytes spell.
    ///
    /// The rows differ along what the value's bytes carry and whether a text copy of the request
    /// could hold them: plain ASCII, ISO-8859-1 octets (no text copy, so no member), the UTF-8
    /// spelling of the same text (a member, kept as it arrived), a value carrying a tab, the empty
    /// value, and a header the write did not send at all.
    #[test]
    fn a_write_stores_the_value_its_header_carried() {
        let rows: [Row; 6] = [
            (
                "plain ASCII",
                Some(b"attachment; filename=\"q1.txt\""),
                Some("attachment; filename=\"q1.txt\""),
            ),
            // The bytes an ISO-8859-1 filename travels as: no text copy of the request holds
            // them, so the member is `None` and the stored value is the text they spell.
            (
                "ISO-8859-1 octets",
                Some(b"attachment; filename=\"r\xe9sum\xe9.txt\""),
                Some("attachment; filename=\"résumé.txt\""),
            ),
            // And the UTF-8 spelling of that same text, whose octets no text copy holds
            // either: each octet is one character of the stored text, so the bytes the field
            // carried are recoverable from what the object holds and a read re-states them.
            (
                "the UTF-8 spelling of that same text",
                Some("attachment; filename=\"résumé.txt\"".as_bytes()),
                Some("attachment; filename=\"rÃ©sumÃ©.txt\""),
            ),
            (
                "a value carrying a tab",
                Some(b"inline;\tfilename=\"q1.txt\""),
                Some("inline;\tfilename=\"q1.txt\""),
            ),
            ("the empty value", Some(b""), Some("")),
            // The one row that sends no header: nothing is stored for it.
            ("no header at all", None, None),
        ];
        for (case, sent, expected) in rows {
            let parts = write_parts(sent.map(|bytes| (CONTENT_DISPOSITION_HEADER, bytes)));
            // What the write's own binding deserialized: the header's text where a text copy of
            // the request can hold it, and nothing where it cannot — which is the request as the
            // framework hands it over.
            let member = parts
                .headers
                .get(CONTENT_DISPOSITION_HEADER)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            let stored =
                stored_header_value(member.as_deref(), &parts, CONTENT_DISPOSITION_HEADER);
            assert_eq!(
                stored.as_deref(),
                expected,
                "case {case:?}: expected the object to hold {expected:?}, got {stored:?}"
            );
        }
    }

    /// Every system-metadata header a write binds is read the same way, so one of them carrying
    /// bytes no text copy holds does not hide the others.
    #[test]
    fn every_system_metadata_header_is_read_the_same_way() {
        let headers = [
            CACHE_CONTROL_HEADER,
            CONTENT_DISPOSITION_HEADER,
            CONTENT_ENCODING_HEADER,
            CONTENT_LANGUAGE_HEADER,
            CONTENT_TYPE_HEADER,
        ];
        for header in headers {
            let parts = write_parts(Some((header, b"caf\xe9")));
            let stored = stored_header_value(None, &parts, header);
            assert_eq!(
                stored.as_deref(),
                Some("café"),
                "case {header:?}: expected the text the sent bytes spell, got {stored:?}"
            );
            // And a value the member DID carry is the one kept, whichever header it is.
            let carried = stored_header_value(Some("no-cache"), &parts, header);
            assert_eq!(
                carried.as_deref(),
                Some("no-cache"),
                "case {header:?}: expected the deserialized member to be kept, got {carried:?}"
            );
        }
    }

    /// RULE on the way OUT: a read reports the stored value as it stands wherever a response
    /// field value can carry it, and a value it cannot carry is stated as an RFC 2047 encoded
    /// word.
    ///
    /// The rows differ along what the stored text carries: plain ASCII, a filename outside ASCII
    /// (which only a write sending raw bytes stores), an ASCII encoded word a client wrote
    /// itself, a value carrying a tab, the empty value, and a control character.
    #[test]
    fn a_read_reports_the_stored_value_as_the_field_can_carry_it() {
        // The one row a field value cannot carry, with its expectation built from the text
        // itself by the encoder this store states such text with rather than pasted.
        let outside_ascii = "attachment; filename=\"résumé.txt\"";
        let as_a_word = super::super::user_metadata::canonical_encoded_word(outside_ascii);
        let control = "inline;\nfilename=\"q1.txt\"";
        let control_word = super::super::user_metadata::canonical_encoded_word(control);
        let rows = [
            (
                "plain ASCII",
                "attachment; filename=\"q1.txt\"",
                "attachment; filename=\"q1.txt\"".to_string(),
            ),
            ("a filename outside ASCII", outside_ascii, as_a_word),
            (
                "an encoded word the client wrote itself",
                "attachment; filename=\"=?UTF-8?Q?r=C3=A9sum=C3=A9.txt?=\"",
                "attachment; filename=\"=?UTF-8?Q?r=C3=A9sum=C3=A9.txt?=\"".to_string(),
            ),
            (
                "a value carrying a tab",
                "inline;\tfilename=\"q1.txt\"",
                "inline;\tfilename=\"q1.txt\"".to_string(),
            ),
            ("the empty value", "", String::new()),
            (
                "a control character no field value can carry",
                control,
                control_word,
            ),
        ];
        for (case, stored, expected) in rows {
            let reported = reported_header_value(stored);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// A write carrying `header`, as it arrived.
    fn write_parts(header: Option<(&str, &[u8])>) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("PUT").uri("/bucket/key");
        if let Some((name, value)) = header {
            builder = builder.header(
                name,
                ::http::HeaderValue::from_bytes(value).expect("the row must state a header"),
            );
        }
        builder
            .body(())
            .expect("the row must state a request")
            .into_parts()
            .0
    }
}
