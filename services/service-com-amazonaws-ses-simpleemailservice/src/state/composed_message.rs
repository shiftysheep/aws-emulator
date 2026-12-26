// SPDX-License-Identifier: CC0-1.0

//! The RFC 5322 document Amazon SES COMPOSES for a message a caller handed it as parts, and
//! the pieces of that document every composition of this crate shares.
//!
//! `SendEmail` states whose document it is: "you specify the sender, the recipient, and the
//! message body, and Amazon SES assembles the message for you" — so a send that carries a
//! `Message` rather than a raw MIME document still has one message, written here, and that
//! document is what the account's own receive path saves
//! ([`super::inbound_delivery`]) and what a DKIM signature covers
//! ([`super::dkim`]).
//!
//! One composer, so the message a template renders to
//! ([`super::template_rendering`]) and the message a send composes cannot disagree about how a
//! part is declared: a message carrying BOTH body parts is `multipart/alternative` with the
//! text part and then the HTML part — least rich first, as MIME orders alternatives — and one
//! carrying a single part IS that part, under the UTF-8 character set its content may need,
//! declared `7bit` when every byte of it is ASCII and `8bit` otherwise. A message that also
//! carries FILES is a `multipart/mixed` document whose first part is that body and whose
//! later parts are the files ([`Attachment`], RFC 2046 section 5.1.3).

use std::time::SystemTime;

/// The line ending a MIME message's headers and part delimiters are written with (RFC 5322).
pub const CRLF: &str = "\r\n";

/// The domain Amazon SES's own message identifiers are scoped to, which the `Message-ID` of a
/// message it composes is written under ([`message_id_header`]).
const MESSAGE_ID_DOMAIN: &str = "amazonses.com";

/// The parts ONE message is composed from.
///
/// Every field is what the request that was accepted carried, or what this service minted for
/// it; a field the message does not carry contributes no header line at all, which is what
/// makes this one composer serve a rendered template (subject and body parts only) and a
/// `SendEmail` (an addressed message) both.
#[derive(Debug)]
pub struct Composition<'a> {
    /// The `Message-ID` field's value, already in the `<...>` form a message identifier takes
    /// ([`message_id_header`]), and `None` for a composition that is not a message being sent.
    pub message_id: Option<&'a str>,
    /// The `From` address.
    pub from: Option<&'a str>,
    /// The `To` addresses.
    pub to: &'a [String],
    /// The `Cc` addresses.
    pub cc: &'a [String],
    /// The `Reply-To` addresses.
    pub reply_to: &'a [String],
    /// The `Subject`.
    pub subject: Option<&'a str>,
    /// The header fields the request asked for beside those, in the order it sent them.
    pub headers: &'a [(String, String)],
    /// The text body part.
    pub text: Option<&'a str>,
    /// The HTML body part.
    pub html: Option<&'a str>,
    /// The files the message carries beside its body, in the order the send listed them, and
    /// empty for a message that carries none ([`Attachment`]).
    pub attachments: &'a [Attachment<'a>],
    /// The instant the message was composed, which is its `Date` — the origination date every
    /// mail message carries.
    pub composed_at: SystemTime,
}

/// One FILE a message carries beside its body, as the MIME part the document declares it as.
///
/// Every field is what the send stated for it; the member docs quoted here are the ones an
/// attachment's own members carry (`Attachment$FileName`, `$ContentType`,
/// `$ContentDisposition`, `$ContentTransferEncoding`, `$ContentId`, `$ContentDescription`,
/// `$RawContent`), and a field the send left out contributes no header line of its own.
#[derive(Debug, Clone, Copy)]
pub struct Attachment<'a> {
    /// "The file name for the attachment as it will appear in the email."
    pub file_name: &'a str,
    /// "The MIME type of the attachment", and `None` for one that states none — which is the
    /// unstated type MIME reads as [`DEFAULT_ATTACHMENT_CONTENT_TYPE`].
    pub content_type: Option<&'a str>,
    /// "A standard descriptor indicating how the attachment should be rendered in the email.
    /// Supported values: `ATTACHMENT` or `INLINE`."
    pub content_disposition: Option<&'a str>,
    /// "Specifies how the attachment is encoded. Supported values: `BASE64`,
    /// `QUOTED_PRINTABLE`, `SEVEN_BIT`."
    pub content_transfer_encoding: Option<&'a str>,
    /// "Unique identifier for the attachment, used for referencing attachments with INLINE
    /// disposition in HTML content."
    pub content_id: Option<&'a str>,
    /// "A brief description of the attachment content."
    pub content_description: Option<&'a str>,
    /// "The raw data of the attachment."
    pub raw_content: &'a [u8],
}

impl<'a> Composition<'a> {
    /// A composition carrying only a subject and body parts: the message a RENDERED template
    /// is, which addresses nobody of itself.
    #[must_use]
    pub fn of_parts(
        subject: Option<&'a str>,
        text: Option<&'a str>,
        html: Option<&'a str>,
        composed_at: SystemTime,
    ) -> Self {
        Self {
            message_id: None,
            from: None,
            to: &[],
            cc: &[],
            reply_to: &[],
            subject,
            headers: &[],
            text,
            html,
            attachments: &[],
            composed_at,
        }
    }
}

/// The `Message-ID` value a message Amazon SES accepted in `region` carries: the id the send
/// was accepted under, in the addr-spec form RFC 5322 §3.6.4 gives a message identifier.
#[must_use]
pub fn message_id_header(message_id: &str, region: &str) -> String {
    format!("<{message_id}@{region}.{MESSAGE_ID_DOMAIN}>")
}

/// The RFC 5322 document `message` composes to.
#[must_use]
pub fn compose(message: &Composition<'_>) -> String {
    let mut composed = String::new();
    push_field(&mut composed, "Date", &date_header(message.composed_at));
    if let Some(message_id) = message.message_id {
        push_field(&mut composed, "Message-ID", message_id);
    }
    if let Some(from) = message.from {
        push_field(&mut composed, "From", from);
    }
    for (name, addresses) in [
        ("To", message.to),
        ("Cc", message.cc),
        ("Reply-To", message.reply_to),
    ] {
        if !addresses.is_empty() {
            push_field(&mut composed, name, &address_list(addresses));
        }
    }
    if let Some(subject) = message.subject {
        push_field(&mut composed, "Subject", subject);
    }
    composed.push_str("MIME-Version: 1.0");
    composed.push_str(CRLF);
    for (name, value) in message.headers {
        push_field(&mut composed, name, value);
    }
    if message.attachments.is_empty() {
        push_bodies(&mut composed, message.text, message.html);
        return composed;
    }
    // A message carrying files is a MIXED document: its body parts are its first part and
    // each file is a part of its own (RFC 2046 section 5.1.3). The parts are written out
    // first, because the delimiter that separates them has to be a value none of them
    // carries ([`part_boundary`]).
    let mut body = String::new();
    push_bodies(&mut body, message.text, message.html);
    let files: Vec<(String, String)> = message.attachments.iter().map(attachment_part).collect();
    let mut written: Vec<&str> = vec![body.as_str()];
    written.extend(files.iter().map(|(_, encoded)| encoded.as_str()));
    let boundary = part_boundary(&written);
    composed.push_str(&format!(
        "Content-Type: multipart/mixed; boundary=\"{boundary}\"{CRLF}{CRLF}"
    ));
    composed.push_str(&format!("--{boundary}{CRLF}"));
    composed.push_str(&body);
    composed.push_str(CRLF);
    for (headers, encoded) in &files {
        composed.push_str(&format!("--{boundary}{CRLF}"));
        composed.push_str(headers);
        composed.push_str(CRLF);
        composed.push_str(encoded);
        composed.push_str(CRLF);
    }
    composed.push_str(&format!("--{boundary}--{CRLF}"));
    composed
}

/// Append the BODY of a message — its text part, its HTML part, or both as the alternatives
/// they are — to a document being composed, with the part headers each of them declares.
fn push_bodies(composed: &mut String, text: Option<&str>, html: Option<&str>) {
    match (text, html) {
        (Some(text), Some(html)) => {
            let boundary = part_boundary(&[text, html]);
            composed.push_str(&format!(
                "Content-Type: multipart/alternative; boundary=\"{boundary}\"{CRLF}{CRLF}"
            ));
            for (content_type, body) in [("text/plain", text), ("text/html", html)] {
                composed.push_str(&format!("--{boundary}{CRLF}"));
                push_body(composed, content_type, body);
                composed.push_str(CRLF);
            }
            composed.push_str(&format!("--{boundary}--{CRLF}"));
        }
        (Some(text), None) => push_body(composed, "text/plain", text),
        (None, Some(html)) => push_body(composed, "text/html", html),
        // A message with no body part at all still composes to a message, whose body is the
        // nothing it carries.
        (None, None) => push_body(composed, "text/plain", ""),
    }
}

/// One file's MIME part: `(the part's header lines, its body as the part writes it)`.
///
/// The type the part declares is the one the send stated for the file, and the file's name
/// travels on both of the fields that carry it — the media type's `name` parameter and the
/// disposition's `filename` — which is how a mail client names a saved attachment. A part
/// whose send stated an identifier for it carries that identifier in the `<...>` form RFC
/// 2045 gives a content identifier, which is what an `INLINE` part is referenced by from the
/// HTML body.
fn attachment_part(attachment: &Attachment<'_>) -> (String, String) {
    let (encoding, encoded) = encoded_attachment_body(attachment);
    let mut headers = String::new();
    let content_type = attachment
        .content_type
        .unwrap_or(DEFAULT_ATTACHMENT_CONTENT_TYPE);
    push_field(
        &mut headers,
        "Content-Type",
        &format!(
            "{content_type}; name={}",
            quoted_parameter(attachment.file_name)
        ),
    );
    push_field(
        &mut headers,
        "Content-Disposition",
        &format!(
            "{}; filename={}",
            disposition(attachment.content_disposition),
            quoted_parameter(attachment.file_name)
        ),
    );
    push_field(&mut headers, "Content-Transfer-Encoding", encoding);
    if let Some(content_id) = attachment.content_id {
        push_field(&mut headers, "Content-ID", &content_identifier(content_id));
    }
    if let Some(description) = attachment.content_description {
        push_field(&mut headers, "Content-Description", description);
    }
    (headers, encoded)
}

/// The media type a part whose send stated none is read as: "any data whose type is
/// unknown" (RFC 2046 section 4.5.1).
pub const DEFAULT_ATTACHMENT_CONTENT_TYPE: &str = "application/octet-stream";

/// `value` as a header field PARAMETER: the quoted-string form, whose two special characters
/// — the quote that closes it and the backslash that escapes — are escaped inside it (RFC 5322
/// section 3.2.4).
///
/// A file name is the caller's, so it is written as a quoted string rather than interpolated
/// raw: a name carrying a quote would otherwise close the parameter and make the rest of it
/// read as something else.
fn quoted_parameter(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// The disposition a part declares for a file: the one the send asked for, and otherwise the
/// one an attached file has.
///
/// `AttachmentContentDisposition` admits `ATTACHMENT` and `INLINE`; the field spells the same
/// two values in the lower case RFC 2183 writes them in.
fn disposition(stated: Option<&str>) -> &'static str {
    match stated {
        Some(stated) if stated.eq_ignore_ascii_case("INLINE") => "inline",
        _ => "attachment",
    }
}

/// `content_id` as a `Content-ID` field's value: a message identifier is written inside
/// angle brackets (RFC 2045 section 7), so a value that does not already carry them gets
/// them.
fn content_identifier(content_id: &str) -> String {
    let trimmed = content_id.trim();
    if trimmed.starts_with('<') && trimmed.ends_with('>') {
        return trimmed.to_string();
    }
    format!("<{trimmed}>")
}

/// `(the transfer encoding a file's part declares, the file's data as that part carries
/// it)`.
///
/// `AttachmentContentTransferEncoding` admits `BASE64`, `QUOTED_PRINTABLE` and `SEVEN_BIT`,
/// and each is written by the maintained codec of that encoding rather than by a second copy
/// of its rule here. A send that states none leaves the choice to SES, which carries
/// arbitrary data over a 7-bit path: that is base64 (RFC 2045 section 6.8).
fn encoded_attachment_body(attachment: &Attachment<'_>) -> (&'static str, String) {
    let stated = attachment.content_transfer_encoding.unwrap_or_default();
    if stated.eq_ignore_ascii_case("QUOTED_PRINTABLE") {
        return (
            "quoted-printable",
            ::quoted_printable::encode_to_str(attachment.raw_content),
        );
    }
    if stated.eq_ignore_ascii_case("SEVEN_BIT") {
        return (
            "7bit",
            String::from_utf8_lossy(attachment.raw_content).into_owned(),
        );
    }
    ("base64", base64_part(attachment.raw_content))
}

/// `raw` in base64, broken into the lines a MIME part carries it in: "the encoded output
/// stream must be represented in lines of no more than 76 characters each" (RFC 2045 section
/// 6.8).
fn base64_part(raw: &[u8]) -> String {
    let encoded = ::base64::Engine::encode(&::base64::engine::general_purpose::STANDARD, raw);
    encoded
        .as_bytes()
        .chunks(MAX_BASE64_LINE_CHARACTERS)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(CRLF)
}

/// How many base64 characters one line of an encoded part carries (RFC 2045 section 6.8).
const MAX_BASE64_LINE_CHARACTERS: usize = 76;

/// The addresses of one address field, as that field's value: a comma-separated list, which is
/// how RFC 5322 §3.4 writes one.
fn address_list(addresses: &[String]) -> String {
    addresses.join(", ")
}

/// Append the header field `name: value` to a message being composed.
fn push_field(message: &mut String, name: &str, value: &str) {
    message.push_str(name);
    message.push_str(": ");
    message.push_str(&header_text(value));
    message.push_str(CRLF);
}

/// Append one body — its content type, its transfer encoding and the body itself — to a
/// message being composed.
fn push_body(message: &mut String, content_type: &str, body: &str) {
    message.push_str(&format!("Content-Type: {content_type}; charset=UTF-8{CRLF}"));
    message.push_str(&format!(
        "Content-Transfer-Encoding: {}{CRLF}{CRLF}",
        transfer_encoding(body)
    ));
    message.push_str(body);
}

/// The content transfer encoding a body is declared under: `7bit` for a body every byte of
/// which is ASCII, and `8bit` for one carrying text that is not — the body travels as it was
/// submitted either way, so the declaration is what tells a reader which it is.
fn transfer_encoding(body: &str) -> &'static str {
    if body.is_ascii() {
        "7bit"
    } else {
        "8bit"
    }
}

/// `at` as a mail message's `Date` header states an instant: the date-and-time form RFC 5322
/// lays out for it, in UTC, written by the maintained calendar crate rather than by laying the
/// form out here.
fn date_header(at: SystemTime) -> String {
    ::chrono::DateTime::<::chrono::Utc>::from(at).to_rfc2822()
}

/// `text` as one header line: a header is a single line, so a line break inside one is carried
/// as the space that folding leaves.
fn header_text(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\r', '\n'], " ")
}

/// The delimiter the alternatives of one message are separated by: a value no part of this
/// message carries, which is what a MIME boundary has to be.
///
/// Drawn from the system's randomness rather than from the request or from anything stored:
/// the boundary names nothing, it only has to be absent from the content. A draw that does
/// occur in the content is re-drawn, a bounded number of times.
fn part_boundary(bodies: &[&str]) -> String {
    let mut boundary = drawn_boundary();
    for _ in 0..BOUNDARY_DRAWS {
        if !bodies.iter().any(|body| body.contains(&boundary)) {
            break;
        }
        boundary = drawn_boundary();
    }
    boundary
}

/// How many times a boundary is re-drawn before the composition carries on with the last
/// draw: each draw carries 64 bits this process did not choose, so a single collision is
/// already beyond reach.
const BOUNDARY_DRAWS: usize = 4;

/// One boundary draw, in the form a MIME multipart message delimits its parts with.
fn drawn_boundary() -> String {
    format!("----=_Part_{:016x}", super::system_entropy())
}
