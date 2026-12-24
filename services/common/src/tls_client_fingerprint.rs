// SPDX-License-Identifier: CC0-1.0

//! The TLS FINGERPRINTS of the client that opened a connection: the JA3 and JA4 hashes a
//! web ACL inspects and a log record of the request reports.
//!
//! A fingerprint is a property of the CLIENT HELLO: the message a TLS client opens a
//! handshake with states the versions, cipher suites, extensions, groups and point formats
//! it offers, in the order that client's own stack writes them, and a hash over those
//! fields identifies the stack without identifying the user. WAF publishes two of them —
//! `FieldToMatch$JA3Fingerprint` is "a 32-character hexadecimal string" and
//! `FieldToMatch$JA4Fingerprint` the newer, structured one — so a plane that terminates a
//! viewer's handshake can state both for the request that follows on it.
//!
//! The hello is PARSED by the maintained TLS parser (`tls-parser`), not by walking the
//! record's bytes here: which fields a hello carries, and how a hello fragmented across
//! records is laid out, is the TLS handshake protocol's business.
//!
//! Nothing here runs or inspects a handshake: it reads the bytes a client already sent —
//! the ones the in-band reading of a connection has buffered
//! ([`crate::in_band_tls`]) — and answers two strings. A connection opened in the CLEAR has
//! no hello, and so no fingerprint at all, which is what makes a web ACL's
//! `FallbackBehavior` the answer for it.

use ::std::fmt::Write as _;

/// The fingerprints of one client's hello.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientFingerprints {
    /// The JA3 fingerprint: "a 32-character hexadecimal string"
    /// (`FieldToMatch$JA3Fingerprint`) — the MD5 digest of the JA3 field string
    /// ([`ja3_string`]), in lowercase hexadecimal.
    pub ja3: String,
    /// The JA4 fingerprint of the same hello: the three-part `a_b_c` string
    /// ([`ja4_fingerprint`]).
    pub ja4: String,
}

/// The fingerprints of the client whose hello `hello` holds, or `None` when those bytes
/// carry no client hello this parser can read.
///
/// `hello` is the TLS record (or records) the handshake opened with, exactly as the client
/// sent them.
#[must_use]
pub fn fingerprints(hello: &[u8]) -> Option<ClientFingerprints> {
    let offered = offered(hello)?;
    Some(ClientFingerprints {
        ja3: ja3_fingerprint(&offered),
        ja4: ja4_fingerprint(&offered),
    })
}

/// What one client hello OFFERS, in the order the client wrote it: everything the two
/// fingerprints are computed over.
#[derive(Debug, Default, PartialEq, Eq)]
struct Offered {
    /// The version the hello's own `legacy_version` field states.
    legacy_version: u16,
    /// The highest version the `supported_versions` extension offers, when the hello
    /// carries that extension.
    supported_version: Option<u16>,
    /// The cipher suites offered, GREASE values left out.
    ciphers: Vec<u16>,
    /// The extension types carried, in order, GREASE values left out.
    extensions: Vec<u16>,
    /// The named groups the `supported_groups` extension offers, GREASE left out.
    groups: Vec<u16>,
    /// The formats the `ec_point_formats` extension offers.
    point_formats: Vec<u8>,
    /// The signature algorithms the `signature_algorithms` extension offers, in order,
    /// GREASE left out.
    signature_algorithms: Vec<u16>,
    /// The server name the `server_name` extension asks for, if any.
    server_name: bool,
    /// The application protocols the `application_layer_protocol_negotiation` extension
    /// offers, in order.
    alpn: Vec<String>,
}

/// Read `hello` into what it offers, or `None` when it is no readable client hello.
///
/// A hello may be FRAGMENTED across TLS records, so the handshake bytes of the records the
/// buffer holds are joined before the handshake message is read — the layering TLS itself
/// defines, and the reason the parser is handed the joined bytes rather than one record.
fn offered(hello: &[u8]) -> Option<Offered> {
    let mut rest = hello;
    let mut handshake: Vec<u8> = Vec::new();
    let mut header = None;
    while let Ok((remaining, record)) = ::tls_parser::parse_tls_raw_record(rest) {
        // Every record consumes at least its own header, so this walk always advances; the
        // guard states that invariant rather than trusting it, because a reading that did
        // not advance would be a loop over the same bytes.
        if remaining.len() >= rest.len() {
            break;
        }
        if record.hdr.record_type != ::tls_parser::TlsRecordType::Handshake {
            break;
        }
        header.get_or_insert(record.hdr);
        handshake.extend_from_slice(record.data);
        rest = remaining;
        if remaining.is_empty() {
            break;
        }
    }
    let mut header = header?;
    // The joined bytes are ONE handshake message, so the header the message parse is handed
    // describes THEM rather than the first record it came from: a hello fragmented across
    // records is longer than the record that opened it, and a parser that reads the header's
    // own length would otherwise see a truncated message.
    header.len = u16::try_from(handshake.len()).ok()?;
    let (_rest, messages) =
        ::tls_parser::parse_tls_record_with_header(&handshake, &header).ok()?;
    let contents = messages.iter().find_map(|message| match message {
        ::tls_parser::TlsMessage::Handshake(::tls_parser::TlsMessageHandshake::ClientHello(
            contents,
        )) => Some(contents),
        _ => None,
    })?;
    let mut offered = Offered {
        legacy_version: contents.version.0,
        ciphers: contents
            .ciphers
            .iter()
            .map(|cipher| cipher.0)
            .filter(|cipher| !is_grease(*cipher))
            .collect(),
        ..Offered::default()
    };
    let Some(extensions) = contents.ext else {
        return Some(offered);
    };
    let (_rest, parsed) = ::tls_parser::parse_tls_extensions(extensions).ok()?;
    for extension in &parsed {
        let kind = u16::from(::tls_parser::TlsExtensionType::from(extension));
        if is_grease(kind) {
            continue;
        }
        offered.extensions.push(kind);
        match extension {
            ::tls_parser::TlsExtension::SNI(names) => {
                offered.server_name = !names.is_empty();
            }
            ::tls_parser::TlsExtension::EllipticCurves(groups) => {
                offered.groups = groups
                    .iter()
                    .map(|group| group.0)
                    .filter(|group| !is_grease(*group))
                    .collect();
            }
            ::tls_parser::TlsExtension::EcPointFormats(formats) => {
                offered.point_formats = formats.to_vec();
            }
            ::tls_parser::TlsExtension::SignatureAlgorithms(algorithms) => {
                offered.signature_algorithms = algorithms
                    .iter()
                    .copied()
                    .filter(|algorithm| !is_grease(*algorithm))
                    .collect();
            }
            ::tls_parser::TlsExtension::SupportedVersions(versions) => {
                offered.supported_version = versions
                    .iter()
                    .map(|version| version.0)
                    .filter(|version| !is_grease(*version))
                    .max();
            }
            ::tls_parser::TlsExtension::ALPN(protocols) => {
                offered.alpn = protocols
                    .iter()
                    .map(|protocol| String::from_utf8_lossy(protocol).to_string())
                    .collect();
            }
            _ => {}
        }
    }
    Some(offered)
}

/// Whether `value` is one of the GREASE values a client offers to keep middleboxes honest
/// (RFC 8701: both bytes equal and of the form `0x?A`).
///
/// Such a value is deliberately random per connection, so neither fingerprint counts it:
/// including one would make every connection from the same client look different.
fn is_grease(value: u16) -> bool {
    let high = (value >> 8) as u8;
    let low = (value & 0xff) as u8;
    high == low && high & 0x0f == 0x0a
}

/// The JA3 FIELD STRING of a hello: the five comma-separated fields the fingerprint is the
/// digest of — the version, the cipher suites, the extension types, the named groups and
/// the point formats, each a `-`-separated list of decimal numbers in the order the client
/// wrote them, with GREASE left out.
fn ja3_string(offered: &Offered) -> String {
    let joined = |values: &[u16]| {
        values
            .iter()
            .map(u16::to_string)
            .collect::<Vec<String>>()
            .join("-")
    };
    format!(
        "{},{},{},{},{}",
        offered.legacy_version,
        joined(&offered.ciphers),
        joined(&offered.extensions),
        joined(&offered.groups),
        offered
            .point_formats
            .iter()
            .map(u8::to_string)
            .collect::<Vec<String>>()
            .join("-")
    )
}

/// The JA3 fingerprint: the MD5 digest of [`ja3_string`], in lowercase hexadecimal, which
/// is the "32-character hexadecimal string" `FieldToMatch$JA3Fingerprint` describes.
fn ja3_fingerprint(offered: &Offered) -> String {
    use ::md5::{Digest as _, Md5};

    let mut hasher = Md5::new();
    hasher.update(ja3_string(offered).as_bytes());
    ::hex::encode(hasher.finalize())
}

/// How many characters of a digest each hashed half of a JA4 fingerprint carries.
const JA4_DIGEST_LENGTH: usize = 12;

/// The JA4 fingerprint: `<a>_<b>_<c>`, where `a` states what the hello offers in plain
/// characters, `b` is the digest of its sorted cipher suites and `c` the digest of its
/// sorted extensions and its signature algorithms.
///
/// The halves are SORTED, which is what makes the fingerprint stable across a client that
/// shuffles its extension order per connection, and each is cut to
/// [`JA4_DIGEST_LENGTH`] characters.
fn ja4_fingerprint(offered: &Offered) -> String {
    format!(
        "{}_{}_{}",
        ja4_a(offered),
        ja4_b(offered),
        ja4_c(offered)
    )
}

/// The first part of a JA4 fingerprint: the transport, the highest version offered,
/// whether a server name was asked for, how many cipher suites and extensions are offered,
/// and the first and last character of the first application protocol.
fn ja4_a(offered: &Offered) -> String {
    let version = match offered.supported_version.unwrap_or(offered.legacy_version) {
        0x0304 => "13",
        0x0303 => "12",
        0x0302 => "11",
        0x0301 => "10",
        0x0300 => "s3",
        _ => "00",
    };
    let named = if offered.server_name { 'd' } else { 'i' };
    let alpn = offered
        .alpn
        .first()
        .filter(|protocol| !protocol.is_empty())
        .map(|protocol| {
            let first = protocol.chars().next().unwrap_or('0');
            let last = protocol.chars().next_back().unwrap_or('0');
            format!("{first}{last}")
        })
        .unwrap_or_else(|| "00".to_string());
    format!(
        "t{version}{named}{:02}{:02}{alpn}",
        offered.ciphers.len().min(99),
        offered.extensions.len().min(99)
    )
}

/// The second part: the digest of the hello's cipher suites, sorted and written as
/// four-digit lowercase hexadecimal. A hello offering none carries zeros instead of a
/// digest, because there is nothing to hash.
fn ja4_b(offered: &Offered) -> String {
    if offered.ciphers.is_empty() {
        return "0".repeat(JA4_DIGEST_LENGTH);
    }
    let mut ciphers = offered.ciphers.clone();
    ciphers.sort_unstable();
    truncated_digest(&hex_list(&ciphers))
}

/// The third part: the digest of the hello's extension types — sorted, and WITHOUT the two
/// the first part already reports (the server name and the application protocols) — and of
/// its signature algorithms in the order the client wrote them.
fn ja4_c(offered: &Offered) -> String {
    let mut extensions: Vec<u16> = offered
        .extensions
        .iter()
        .copied()
        .filter(|kind| *kind != SERVER_NAME_EXTENSION && *kind != ALPN_EXTENSION)
        .collect();
    extensions.sort_unstable();
    if extensions.is_empty() && offered.signature_algorithms.is_empty() {
        return "0".repeat(JA4_DIGEST_LENGTH);
    }
    let mut hashed = hex_list(&extensions);
    if !offered.signature_algorithms.is_empty() {
        let _ = write!(
            hashed,
            "_{}",
            hex_list(&offered.signature_algorithms)
        );
    }
    truncated_digest(&hashed)
}

/// The `server_name` extension (RFC 6066), which the first part of a JA4 fingerprint
/// already reports.
const SERVER_NAME_EXTENSION: u16 = 0;

/// The `application_layer_protocol_negotiation` extension (RFC 7301), likewise.
const ALPN_EXTENSION: u16 = 16;

/// `values` as the comma-separated four-digit lowercase hexadecimal list a JA4 half is
/// hashed over.
fn hex_list(values: &[u16]) -> String {
    values
        .iter()
        .map(|value| format!("{value:04x}"))
        .collect::<Vec<String>>()
        .join(",")
}

/// The first [`JA4_DIGEST_LENGTH`] characters of the SHA-256 digest of `value`, in
/// lowercase hexadecimal — the truncation a JA4 fingerprint's hashed halves carry.
fn truncated_digest(value: &str) -> String {
    use ::sha2::{Digest as _, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    ::hex::encode(hasher.finalize())
        .chars()
        .take(JA4_DIGEST_LENGTH)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One extension of a built hello: its type and the bytes of its body.
    type Extension = (u16, Vec<u8>);

    /// One row of the table below: the case, the cipher suites the hello offers and the
    /// extensions it carries.
    type OfferedRow = (&'static str, Vec<u16>, Vec<Extension>);

    /// One row of the JA4 table: the case, the extensions, the server-name character the
    /// fingerprint must carry and the two counts beside it.
    type NamedRow = (&'static str, Vec<Extension>, char, &'static str);

    /// One client hello record, built as a TLS client writes it: the record header, the
    /// handshake header, the legacy version, the random, an empty session id, the cipher
    /// suites, the null compression method and the extensions.
    fn hello(ciphers: &[u16], extensions: &[Extension]) -> Vec<u8> {
        let mut body: Vec<u8> = Vec::new();
        body.extend_from_slice(&[0x03, 0x03]);
        body.extend_from_slice(&[0x11; 32]);
        body.push(0);
        body.extend_from_slice(&u16::try_from(ciphers.len() * 2).unwrap().to_be_bytes());
        for cipher in ciphers {
            body.extend_from_slice(&cipher.to_be_bytes());
        }
        body.extend_from_slice(&[1, 0]);
        let mut written: Vec<u8> = Vec::new();
        for (kind, data) in extensions {
            written.extend_from_slice(&kind.to_be_bytes());
            written.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
            written.extend_from_slice(data);
        }
        body.extend_from_slice(&u16::try_from(written.len()).unwrap().to_be_bytes());
        body.extend_from_slice(&written);
        let mut handshake: Vec<u8> = vec![1];
        let length = u32::try_from(body.len()).unwrap().to_be_bytes();
        handshake.extend_from_slice(&length[1..]);
        handshake.extend_from_slice(&body);
        let mut record: Vec<u8> = vec![0x16, 0x03, 0x01];
        record.extend_from_slice(&u16::try_from(handshake.len()).unwrap().to_be_bytes());
        record.extend_from_slice(&handshake);
        record
    }

    /// The `server_name` extension asking for `name`.
    fn sni(name: &str) -> Extension {
        let mut data: Vec<u8> = Vec::new();
        let entry_length = u16::try_from(name.len() + 3).unwrap();
        data.extend_from_slice(&entry_length.to_be_bytes());
        data.push(0);
        data.extend_from_slice(&u16::try_from(name.len()).unwrap().to_be_bytes());
        data.extend_from_slice(name.as_bytes());
        (SERVER_NAME_EXTENSION, data)
    }

    /// RULE: the fingerprints are computed from the fields the client's own hello carries,
    /// so two clients offering different suites or extensions fingerprint differently and
    /// the same hello always fingerprints the same; the JA3 half is 32 hexadecimal
    /// characters and the JA4 half is the three-part string.
    ///
    /// The rows differ along what a client varies between stacks: the cipher suites it
    /// offers, whether it asks for a server name, and the extensions it carries.
    #[test]
    fn a_hello_fingerprints_by_what_it_offers() {
        let rows: &[OfferedRow] = &[
            ("one suite and no extension", vec![0x1301], Vec::new()),
            ("two suites and a server name", vec![0x1301, 0x1302], vec![sni("example.test")]),
            (
                "a suite and an address-only hello",
                vec![0x1303],
                vec![(11, vec![1, 0])],
            ),
        ];
        let mut seen: Vec<String> = Vec::new();
        for (case, ciphers, extensions) in rows {
            let bytes = hello(ciphers, extensions);
            let read = fingerprints(&bytes)
                .unwrap_or_else(|| panic!("case {case:?}: expected a readable hello"));
            assert!(
                read.ja3.len() == 32 && read.ja3.chars().all(|c| c.is_ascii_hexdigit()),
                "case {case:?}: expected 32 hexadecimal characters, got {:?}",
                read.ja3
            );
            assert_eq!(
                read.ja4.split('_').count(),
                3,
                "case {case:?}: expected the three-part JA4, got {:?}",
                read.ja4
            );
            // The same bytes fingerprint the same: a fingerprint identifies the stack, so
            // it cannot depend on anything but the hello.
            let again = fingerprints(&bytes).expect("the same hello reads again");
            assert_eq!(
                again, read,
                "case {case:?}: expected a stable fingerprint, got {again:?} after {read:?}"
            );
            assert!(
                !seen.contains(&read.ja3),
                "case {case:?}: expected a fingerprint of its own, got {:?} again",
                read.ja3
            );
            seen.push(read.ja3.clone());
        }
    }

    /// RULE: the server-name character of the JA4 fingerprint says whether the hello asked
    /// for a name — `d` when it did and `i` when it did not — and the counts it carries are
    /// the suites and extensions the hello offers.
    #[test]
    fn the_ja4_states_the_name_and_the_counts() {
        let rows: &[NamedRow] = &[
            ("a hello asking for a name", vec![sni("example.test")], 'd', "0201"),
            ("a hello asking for none", vec![(11, vec![1, 0])], 'i', "0201"),
            ("a hello carrying no extension", Vec::new(), 'i', "0200"),
        ];
        for (case, extensions, named, counts) in rows {
            let bytes = hello(&[0x1301, 0x1302], extensions);
            let read = fingerprints(&bytes)
                .unwrap_or_else(|| panic!("case {case:?}: expected a readable hello"));
            let expected = format!("t12{named}{counts}00");
            let part = read.ja4.split('_').next().unwrap_or_default().to_string();
            assert_eq!(
                part, expected,
                "case {case:?}: expected the first part {expected:?}, got {part:?}"
            );
        }
    }

    /// RULE: bytes that are no client hello carry no fingerprint at all — a connection
    /// opened in the clear, or one whose first bytes are anything else, is a request WAF
    /// has no TLS fingerprint for.
    #[test]
    fn bytes_that_are_no_hello_carry_no_fingerprint() {
        let rows: &[(&str, Vec<u8>)] = &[
            ("a request in the clear", b"GET / HTTP/1.1\r\n\r\n".to_vec()),
            ("nothing at all", Vec::new()),
            ("a truncated record", vec![0x16, 0x03, 0x01, 0x00]),
        ];
        for (case, bytes) in rows {
            let read = fingerprints(bytes);
            assert!(
                read.is_none(),
                "case {case:?}: expected no fingerprint, got {read:?}"
            );
        }
    }
}
