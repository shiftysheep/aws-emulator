// SPDX-License-Identifier: CC0-1.0

//! The ONE verification of a SigV4 signature taken over the BYTES a request's signed headers
//! arrived with, for the one class of request whose canonical form two readers can build
//! differently.
//!
//! The emulator verifies every signature centrally and a service never checks one itself. That
//! verifier re-signs the request through the SDK's signer, which is handed each signed header's
//! value as TEXT, so a value carrying a byte outside ASCII — an ISO-8859-1 (latin-1) spelling,
//! or any UTF-8 spelling of a character outside it — cannot be presented to it at all and the
//! header drops out of the canonical request it rebuilds, while the sender signed that header
//! and named it in `SignedHeaders`. Two readers then build two different canonical requests, and
//! no correctly signed request carrying such a value can verify.
//!
//! The canonical request a signature is taken over states each signed header's value "trimmed
//! of excess white space before and after, with sequential spaces converted into a single
//! space" (AWS General Reference, *Create a canonical request*) — every interior run of the
//! white space a field value may carry folded into one space — and every OTHER byte of the
//! value as the request SENT it, a byte outside ASCII included: the rule is about the white
//! space around and inside a value, not about an encoding of it. A header field value is a byte
//! string ("words of \*TEXT MAY contain characters from character sets other than ISO-8859-1
//! only when encoded", RFC 2616, *Message Headers*), so the bytes are what a signature covers.
//!
//! So the rule and this reading of it live here once, for every endpoint whose callers send such
//! a header: an endpoint records what the request's headers CARRIED from the one seam it is
//! handed the request as it arrived ([`remember`], called from `Service::can_handle`), asks
//! [`verifies_the_bytes_it_sent`] about the request it is serving, and states for a request that
//! verifies that THIS endpoint authenticated it (the seam that says so is the endpoint's own,
//! because what it then admits is one of its own operations). Nothing here is a wrapper around a
//! handler: it answers one question about one request.
//!
//! The arithmetic is the maintained libraries' own — the signature's key schedule and
//! computation from the SDK signer (`aws-sigv4`), the digest from `sha2`, its hex from `hex`,
//! the percent-encoding from `percent-encoding` — so what is written out here is only the
//! canonical request's own layout, which no crate builds over bytes that are not text (that
//! inability is the defect this answers). It is the tree's ONE construction of that layout:
//! `service-com-amazonaws-s3-amazons3`, which had the first copy of it, now reads it from here
//! ([`canonical_value`], [`canonical_headers`], [`canonical_uri`], [`canonical_query`],
//! [`canonical_query_as_sent`], [`sha256_hex`], [`authorization_field`], [`published_secret`],
//! [`signature_over`] and the
//! note above), keeping only what is ITS endpoint's: which path encoding its endpoint rules
//! select ([`PathEncoding`]), the bounds its own refusal DIAGNOSTICS are cut to, where it reads
//! the host of a rewritten request from, which payload hash its family signs, and the documents
//! it states a refusal in. Nothing new writes the layout out again — call this.
//!
//! # What this verification declines to judge
//!
//! Everything it declines keeps EXACTLY the answer the signature boundary gives it, so an
//! endpoint reading this can never admit a caller that boundary would refuse for anything but
//! this reading:
//!
//! * a request presenting no SigV4 signature, or one whose credential scope names another
//!   service, which is not that endpoint's to verify;
//! * a credential whose secret this process cannot read — the only one it can is the key pair
//!   the process PUBLISHED, which is also the pair a client of this emulator signs with. A
//!   signature that cannot be reproduced cannot be established to be the sender's, and with
//!   request authentication OFF no pair is published at all, so the predicate is false for every
//!   request and nothing here demands a signature the rest of the emulator does not verify;
//! * a request whose every signed value is read ONE WAY (plain ASCII, already folded), which
//!   every reader canonicalises alike;
//! * a request signed at an instant it may not be served at — outside the window a
//!   header-signed request's stamp may sit in, or outside the validity a presigned URL states —
//!   which that layer also checks, so a time refusal is never turned into an admission;
//! * a signature that does not verify over this reading, which keeps that layer's refusal.
//!
//! Nothing here is stored, logged or answered: the secret is read for the computation and for
//! nothing else, and the verdict is a boolean.

use ::std::cell::RefCell;
use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use ::aws_smithy_runtime_api::http::Request as RtRequest;

use crate::sigv4_presentation::{
    presigned_signing_instant, presigned_window_holds, PRESIGNED_ALGORITHM, PRESIGNED_SIGNATURE,
    SIGV4_ALGORITHM,
};

/// The header a signing client states the instant it signed at in.
const X_AMZ_DATE: &str = "x-amz-date";

/// The header a request declares the digest of its payload — or the marker standing in for one
/// — in.
const X_AMZ_CONTENT_SHA256: &str = "x-amz-content-sha256";

/// The header naming the authority the request was addressed to, which every signature covers.
const HOST: &str = "host";

/// The terminator every SigV4 credential scope ends with.
const SCOPE_TERMINATOR: &str = "aws4_request";

/// How far a header-signed request's own stamp may be from this clock: the window the
/// emulator's own verifier accepts, as AWS allows (15 minutes).
const MAX_CLOCK_SKEW: Duration = Duration::from_secs(15 * 60);

/// The most header values one note holds, and the most bytes of one value it keeps.
///
/// Bounds, not fidelity choices: the headers are caller text, and a note that grew with them
/// would let one request choose the work the next one costs. Both are well past what a signing
/// client sends, and a value past either bound builds a canonical request that is not its
/// sender's, which the signature comparison declines.
const MAX_VALUES: usize = 64;
/// See [`MAX_VALUES`].
const MAX_VALUE_BYTES: usize = 8 * 1024;

/// The most signed headers one canonical request is built from.
const MAX_SIGNED_HEADERS: usize = 64;

thread_local! {
    /// What the headers of the request this thread is serving carried, by lower-case name.
    ///
    /// Not state: a request-scoped note, recorded for EVERY request an endpoint is offered, so
    /// it can never be read as a previous request's.
    static SENT: RefCell<BTreeMap<String, Vec<u8>>> = const { RefCell::new(BTreeMap::new()) };
}

/// Record what the headers of `parts` carried, as the request this thread is serving.
///
/// Called from the one seam an endpoint is handed the request AS IT ARRIVED
/// (`Service::can_handle`), because that is the only copy of it whose header values are still
/// bytes.
///
/// A name the request repeats keeps the FIRST value it sent, which is the value the runtime-API
/// copy of the request answers for that name too: a canonical request states a repeated header
/// as its values joined, and nothing here reads one.
pub fn remember(parts: &::http::request::Parts) {
    let mut sent: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (name, value) in parts.headers.iter().take(MAX_VALUES) {
        let bytes = value.as_bytes();
        let kept = &bytes[..bytes.len().min(MAX_VALUE_BYTES)];
        sent.entry(name.as_str().to_ascii_lowercase())
            .or_insert_with(|| kept.to_vec());
    }
    SENT.with(|note| *note.borrow_mut() = sent);
}

/// The bytes the lower-case header `name` arrived with, or `None` for a header this request did
/// not send (or one past [`MAX_VALUES`]).
#[must_use]
pub fn sent_header_value(name: &str) -> Option<Vec<u8>> {
    SENT.with(|note| note.borrow().get(name).cloned())
}

/// The lower-case names of the headers this request sent, which is how a surface asks what the
/// request carried that its own copy of it does not.
#[must_use]
pub fn sent_header_names() -> Vec<String> {
    SENT.with(|note| note.borrow().keys().cloned().collect())
}

/// Whether `req` carries the signature of the canonical request SigV4 fixes for it, taken over
/// the BYTES its signed headers arrived with — and is a request this verification judges at all
/// (the module docs list what it declines).
///
/// `signing_name` is the name the endpoint asking verifies a signature for, and `now` the clock
/// the request's signing instant is judged against.
#[must_use]
pub fn verifies_the_bytes_it_sent(req: &RtRequest, signing_name: &str, now: SystemTime) -> bool {
    let Some(signed) = Signed::of(req) else {
        return false;
    };
    let scope = signed.scope_fields();
    let [key_id, _date, region, service, terminator] = scope.as_slice() else {
        return false;
    };
    if *terminator != SCOPE_TERMINATOR || *service != signing_name {
        return false;
    }
    let Some(secret) = published_secret(key_id) else {
        return false;
    };
    // The class this verification answers: a request every reader canonicalises alike keeps the
    // answer the layer underneath gives it.
    if signed.values_are_read_one_way() {
        return false;
    }
    let Some(signed_at) = presigned_signing_instant(&signed.amz_date) else {
        return false;
    };
    if !signed.may_be_served_at(now, signed_at) {
        return false;
    }
    let string_to_sign = signed.string_to_sign(&signed.canonical_request());
    let computed = signature_over(&secret, region, service, signed_at, &string_to_sign);
    same_signature(&computed, signed.signature.trim())
}

/// What the request's signature was computed over, as the request carried it.
struct Signed {
    /// The request method, the canonical request's first line.
    method: String,
    /// The request's URI path, which the canonical URI is encoded from.
    path: String,
    /// Whether the credential travelled in the QUERY STRING, as a presigned URL carries it,
    /// rather than in the `Authorization` header.
    presigned: bool,
    /// The request's whole query string, which the canonical query string is built from and
    /// which a presigned presentation states its own validity window in.
    stated_query: String,
    /// The value of every header the request SIGNED, as the BYTES it sent them with — the
    /// unique, sorted set SigV4's canonical headers are.
    headers: Vec<(String, Vec<u8>)>,
    /// The signed-header list exactly as the request named it.
    signed_headers: String,
    /// The payload hash the signature covered, or the marker that stood in for one.
    payload_hash: String,
    /// The credential scope the request named, `<key id>/<date>/<region>/<name>/aws4_request`.
    scope: String,
    /// The signing instant the request named, in the stamp form SigV4 writes it in.
    amz_date: String,
    /// The signature the request PRESENTED, unchanged.
    signature: String,
}

impl Signed {
    /// What `req` presented, or `None` for a request presenting no complete SigV4 signature (and
    /// for one whose body is not in memory here, whose payload nothing could hash).
    fn of(req: &RtRequest) -> Option<Self> {
        let authorization = req
            .headers()
            .get(::http::header::AUTHORIZATION.as_str())
            .map(str::trim)
            .filter(|header| header.starts_with(SIGV4_ALGORITHM));
        let stated_query = crate::request_query(req.uri()).unwrap_or_default().to_string();
        // A SigV4 field travels in the `Authorization` header of a signed request and in the
        // `X-Amz-`-prefixed query parameter of a presigned one; one reader answers for either.
        let field = |name: &str| match authorization {
            Some(header) => authorization_field(header, name),
            None => query_field(&stated_query, &format!("X-Amz-{name}")),
        };
        let presigned = authorization.is_none()
            && query_field(&stated_query, PRESIGNED_ALGORITHM).as_deref() == Some(SIGV4_ALGORITHM);
        if authorization.is_none() && !presigned {
            return None;
        }
        let signed_headers = field("SignedHeaders")?;
        let headers = signed_header_values(req, &signed_headers);
        let amz_date = match authorization {
            Some(_) => header_text(req, X_AMZ_DATE)?,
            None => field("Date")?,
        };
        let scope = field("Credential")?;
        let signature = field("Signature")?;
        Some(Self {
            method: req.method().to_string(),
            path: crate::uri_path(req.uri()).to_string(),
            presigned,
            stated_query,
            headers,
            signed_headers,
            payload_hash: payload_hash(req)?,
            scope,
            amz_date,
            signature,
        })
    }

    /// The fields of the credential scope the request named.
    fn scope_fields(&self) -> Vec<&str> {
        self.scope.split('/').collect()
    }

    /// Whether every value this request SIGNED is read ONE WAY by every reader of it: it is
    /// already the canonical form of itself (so no fold of it changes anything) and it is plain
    /// ASCII, so the bytes it carried and the text they spell are the same string however they
    /// are read.
    ///
    /// `false` is the class of request whose canonical request two readers can build
    /// differently, and the only one this verification answers.
    fn values_are_read_one_way(&self) -> bool {
        self.headers
            .iter()
            .all(|(_, value)| value.is_ascii() && canonical_value(value) == *value)
    }

    /// Whether the instant this request signed is one it may be SERVED at — the condition the
    /// layer underneath also checks, asked here so a request admitted on this reading is never
    /// one that layer would have refused for its time.
    ///
    /// A presigned URL states its own validity window and is judged against that; a
    /// header-signed request's own stamp must sit inside the window accepted around this clock.
    fn may_be_served_at(&self, now: SystemTime, signed_at: SystemTime) -> bool {
        if self.presigned {
            return presigned_window_holds(&self.stated_query, now);
        }
        let skew = now
            .duration_since(signed_at)
            .or_else(|_| signed_at.duration_since(now));
        skew.is_ok_and(|skew| skew <= MAX_CLOCK_SKEW)
    }

    /// The canonical request SigV4 is computed over: the method, the canonical URI, the
    /// canonical query string, the canonical headers, the signed-header list and the payload
    /// hash, one per line — the form the specification fixes (AWS General Reference, *Create a
    /// canonical request*), with every signed header's value in the ONE form it states over the
    /// BYTES the request sent.
    ///
    /// Built as bytes, because a value outside UTF-8 is no text.
    fn canonical_request(&self) -> Vec<u8> {
        let mut request = Vec::new();
        request.extend_from_slice(self.method.as_bytes());
        request.push(b'\n');
        request.extend_from_slice(canonical_uri(&self.path, PathEncoding::EncodedTwice).as_bytes());
        request.push(b'\n');
        request.extend_from_slice(canonical_query(&self.stated_query).as_bytes());
        request.push(b'\n');
        request.extend_from_slice(&canonical_headers(&self.headers));
        request.push(b'\n');
        request.extend_from_slice(self.signed_headers.as_bytes());
        request.push(b'\n');
        request.extend_from_slice(self.payload_hash.as_bytes());
        request
    }

    /// The string the signature is taken of: the algorithm, the signing instant, the credential
    /// scope the request named with its key id dropped, and the hash of `canonical_request`
    /// (AWS General Reference, *Create a string to sign*).
    fn string_to_sign(&self, canonical_request: &[u8]) -> String {
        let scope: Vec<&str> = self.scope.split('/').skip(1).collect();
        format!(
            "{SIGV4_ALGORITHM}\n{}\n{}\n{}",
            self.amz_date,
            scope.join("/"),
            sha256_hex(canonical_request)
        )
    }
}

/// One field of a SigV4 `Authorization` header: `Credential=…`, `SignedHeaders=…`,
/// `Signature=…`.
#[must_use]
pub fn authorization_field(header: &str, name: &str) -> Option<String> {
    let fields = header.strip_prefix(SIGV4_ALGORITHM)?.trim_start();
    let mut fields = fields.split(',');
    let value = fields.find_map(|field| field.trim().strip_prefix(name)?.strip_prefix('='));
    value.map(str::to_string)
}

/// One field of a presigned request's query, percent-decoded: a credential scope travels with
/// its separators encoded.
fn query_field(query: &str, name: &str) -> Option<String> {
    crate::query_parameter(query, name).map(percent_decoded)
}

/// The text of the header `name` — the bytes it arrived with where they spell text, else the
/// runtime-API copy's own value.
fn header_text(req: &RtRequest, name: &str) -> Option<String> {
    match sent_header_value(name) {
        Some(sent) => String::from_utf8(sent).ok(),
        None => req.headers().get(name).map(str::to_string),
    }
}

/// The value of each header the request SIGNED, as the UNIQUE, SORTED set SigV4's canonical
/// headers are.
///
/// Every value is the one the request SENT ([`sent_header_value`]), because that is what a
/// signature covers: the runtime-API copy of the request carries its headers as text, so a value
/// outside UTF-8 is not there at all. `host` is answered from the authority the request was
/// addressed to where the request sent no such header, because an in-process request carries it
/// in its URI instead.
fn signed_header_values(req: &RtRequest, signed_headers: &str) -> Vec<(String, Vec<u8>)> {
    let mut names: Vec<String> = signed_headers
        .split(';')
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .take(MAX_SIGNED_HEADERS)
        .collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|name| {
            let value = sent_header_value(&name)
                .or_else(|| req.headers().get(&name).map(|text| text.as_bytes().to_vec()))
                .or_else(|| (name == HOST).then(|| uri_authority(req.uri()).as_bytes().to_vec()))
                .unwrap_or_default();
            let kept = value.len().min(MAX_VALUE_BYTES);
            (name, value[..kept].to_vec())
        })
        .collect()
}

/// The payload hash the request's signature covered, or `None` for a request whose body is not
/// in memory here.
///
/// A request that declares a MARKER standing in for a digest (`UNSIGNED-PAYLOAD`,
/// `STREAMING-…`) signs the marker as written, which is also what the layer underneath signs;
/// every other request signs the hash of the body that arrived.
fn payload_hash(req: &RtRequest) -> Option<String> {
    match req.headers().get(X_AMZ_CONTENT_SHA256) {
        Some(declared) if declared.contains('-') => Some(declared.to_string()),
        _ => Some(sha256_hex(req.body().bytes()?)),
    }
}

/// The canonical form of one signed header's value: trimmed, with every interior run of the
/// white space a field value may carry folded into ONE space, and every other byte as sent.
///
/// "Trimmed of excess white space before and after, with sequential spaces converted into a
/// single space" (AWS General Reference, *Create a canonical request*). The white space the
/// sentence is about is every whitespace byte a field value may carry — SPACE and the
/// horizontal tab — so an interior run of them is one space, and a value that is nothing but
/// white space trims to nothing at all. Every OTHER byte stands as the request sent it.
#[must_use]
pub fn canonical_value(value: &[u8]) -> Vec<u8> {
    let start = value
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(start, |last| last + 1);
    let mut folded: Vec<u8> = Vec::with_capacity(end - start);
    for byte in value[start..end].iter().copied() {
        match byte.is_ascii_whitespace() {
            true if folded.last() == Some(&b' ') => continue,
            true => folded.push(b' '),
            false => folded.push(byte),
        }
    }
    folded
}

/// The canonical headers of a canonical request: `<lower-case name>:<canonical value>` per
/// line, sorted.
///
/// Built as BYTES, because a header value is a byte string and a signature covers what that
/// string spells: a value outside UTF-8 is written into the block as it arrived rather than
/// re-encoded or dropped.
#[must_use]
pub fn canonical_headers(headers: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut lines: Vec<Vec<u8>> = headers
        .iter()
        .map(|(name, value)| {
            let mut line = name.clone().into_bytes();
            line.push(b':');
            line.extend_from_slice(&canonical_value(value));
            line.push(b'\n');
            line
        })
        .collect();
    lines.sort();
    lines.concat()
}

/// SigV4's `UriEncode` keeps only the unreserved characters, plus `/` in a path.
const PATH_ENCODE_SET: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The same set for a query parameter's name and value, where `/` is encoded like any other
/// reserved character.
const QUERY_ENCODE_SET: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// HOW a signing name's canonical URI encodes the request's path, which its endpoint rules
/// decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathEncoding {
    /// The path decoded and then encoded ONCE: the reading of a signing name whose endpoint
    /// rules set `disableDoubleEncoding` (the S3 and S3 Control models), where a path arrives
    /// already encoded and is not encoded again, so a key whose name carries an encoded
    /// separator canonicalises as the path it names.
    EncodedOnce,
    /// The path AS SENT encoded once more — the double encoding every other signing name uses.
    EncodedTwice,
}

/// The canonical form of a request's URI path, encoded as `encoding` says over the unreserved
/// characters with `/` left as a separator.
///
/// A path this reading encodes differently from the sender's builds a canonical request that is
/// not the sender's, which the signature comparison declines; it is never an admission.
#[must_use]
pub fn canonical_uri(path: &str, encoding: PathEncoding) -> String {
    if path.is_empty() {
        return "/".to_string();
    }
    match encoding {
        PathEncoding::EncodedOnce => {
            let decoded: Vec<u8> = ::percent_encoding::percent_decode_str(path).collect();
            ::percent_encoding::percent_encode(&decoded, PATH_ENCODE_SET).to_string()
        }
        PathEncoding::EncodedTwice => {
            ::percent_encoding::utf8_percent_encode(path, PATH_ENCODE_SET).to_string()
        }
    }
}

/// The canonical form of a request's query string: every parameter's name and value
/// percent-decoded and encoded once over the unreserved characters, sorted by name and then by
/// value, and joined with `&` — a parameter with no value keeping its `=` (AWS General
/// Reference, *Create a canonical request*).
///
/// The SIGNATURE parameter of a presigned presentation is left out: a signer adds that field
/// after signing, so it is in no canonical request.
#[must_use]
pub fn canonical_query(query: &str) -> String {
    let mut pairs: Vec<(String, String)> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decoded(name), percent_decoded(value))
        })
        .filter(|(name, _)| name != PRESIGNED_SIGNATURE)
        .map(|(name, value)| (query_encoded(&name), query_encoded(&value)))
        .collect();
    pairs.sort();
    pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<String>>()
        .join("&")
}

/// `text` percent-decoded, as the bytes it stands for read as text — a signed query carries
/// encoded separators inside its values.
#[must_use]
pub fn percent_decoded(text: &str) -> String {
    ::percent_encoding::percent_decode_str(text)
        .decode_utf8_lossy()
        .into_owned()
}

/// The canonical form of a request's query string over the parameters exactly AS SENT: each
/// name and value kept as the request spelled it, sorted by name and then by value, and joined
/// with `&` — a parameter with no value keeping its `=`, an EMPTY parameter keeping the `=`
/// that is all it is, and the SIGNATURE parameter of a presigned presentation left out for the
/// reason [`canonical_query`] leaves it out.
///
/// ONE of the two readings a signer takes of the query it sends: this one is a sender that
/// splits the query it is about to put in the URI on `&`, splits each item at its first `=` and
/// writes the two back with one between them, so the string it signs is the string it sends;
/// [`canonical_query`] is the other, a sender that decodes each parameter and encodes it again.
/// The two agree for every query whose parameters are already written the way SigV4 encodes one
/// — which is every query a client builds from values needing no escape — and differ for a
/// query carrying a character it left unencoded (a `+`, a `*`, a `/` inside a value), an escape
/// written in another spelling (lower-case hexadecimal), an escape of a character that needs
/// none, or an empty item (a `&` beside another, at the start or at the end). For those, each
/// reading is a canonicalisation of the same request and the signature is its sender's over one
/// of them, so a verifier that compares against a single reading refuses requests whose
/// signature is sound.
#[must_use]
pub fn canonical_query_as_sent(query: &str) -> String {
    if query.is_empty() {
        return String::new();
    }
    let mut pairs: Vec<(&str, &str)> = query
        .split('&')
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
        .filter(|(name, _)| *name != PRESIGNED_SIGNATURE)
        .collect();
    pairs.sort_unstable();
    pairs
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<String>>()
        .join("&")
}

/// `text` percent-encoded the way SigV4 encodes a query parameter.
#[must_use]
pub fn query_encoded(text: &str) -> String {
    ::percent_encoding::utf8_percent_encode(text, QUERY_ENCODE_SET).to_string()
}

/// The authority of a request target that states one, which is the host a request signs when it
/// carries no `Host` header of its own.
///
/// WHICH `://` delimits an authority is asked of the one statement of that in this crate
/// (`crate::data_plane_addressing::absolute_form_authority`, which [`crate::uri_path`] reads the
/// path with), so the host this request signed and the path it signed are read off the same
/// understanding of the target: an origin-form target states no authority, whatever `://` its
/// query string carries.
fn uri_authority(uri: &str) -> &str {
    crate::data_plane_addressing::absolute_form_authority(uri).unwrap_or_default()
}

/// The SECRET of `access_key_id`, or `None` for a key id whose secret this process cannot read.
///
/// The one credential whose secret is readable here is the key pair this process PUBLISHED,
/// which is also the pair a client of this emulator signs with; the secrets of the credentials an
/// operation created live in the framework's store, which hands none of them back. This is also
/// the predicate that keeps every judgement above from reaching a request this reading cannot
/// stand behind (see the module docs).
#[must_use]
pub fn published_secret(access_key_id: &str) -> Option<String> {
    let published =
        ::emulator_server::request_authentication::SigV4Authenticator::minted_credentials()?;
    (published.access_key_id == access_key_id).then(|| published.secret_access_key.clone())
}

/// The signature `string_to_sign` has under `secret` for `region` and `service` at `signed_at`:
/// the SDK signer's own key schedule and signature, so what is recomputed here is what a client's
/// signer computed rather than a second derivation of it.
#[must_use]
pub fn signature_over(
    secret: &str,
    region: &str,
    service: &str,
    signed_at: SystemTime,
    string_to_sign: &str,
) -> String {
    let key = ::aws_sigv4::sign::v4::generate_signing_key(secret, signed_at, region, service);
    ::aws_sigv4::sign::v4::calculate_signature(key, string_to_sign.as_bytes())
}

/// Whether the computed signature and the presented one are the same value, compared in a time
/// that does not depend on how far they agree.
#[must_use]
pub fn same_signature(computed: &str, presented: &str) -> bool {
    let presented = presented.to_ascii_lowercase();
    ::aws_lc_rs::constant_time::verify_slices_are_equal(
        computed.to_ascii_lowercase().as_bytes(),
        presented.as_bytes(),
    )
    .is_ok()
}

/// The hex SHA-256 of `bytes`, which is how SigV4 writes every digest it carries.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    use ::sha2::Digest;
    ::hex::encode(::sha2::Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::{
        canonical_query, canonical_query_as_sent, canonical_uri, canonical_value, remember,
        sent_header_value,
        uri_authority, PathEncoding,
    };

    /// A request whose headers are `headers`.
    fn parts(headers: &[(&str, &[u8])]) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("GET").uri("/resource");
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

    /// RULE: the note holds what each header of the request carried, as the bytes it arrived
    /// with, under the header's lower-case name.
    ///
    /// The rows differ along what the rule generalises over: what the value carries (plain text,
    /// a byte outside UTF-8 in the middle of text, a value that is only such bytes, non-ASCII
    /// bytes that ARE valid UTF-8, interior white space) and how the name is spelled.
    #[test]
    fn the_note_holds_the_bytes_each_header_arrived_with() {
        /// One row: the case, the headers the request sends with the bytes each carries, and the
        /// lower-case name the row reads back.
        type Row<'a> = (&'a str, &'a [(&'a str, &'a [u8])], &'a str);
        let rows: [Row<'_>; 5] = [
            ("one header of text", &[("content-type", b"application/xml")], "content-type"),
            ("a value written in iso-8859-1", &[("x-sim-note", b"caf\xe9 cr\xe8me")], "x-sim-note"),
            ("a value of bytes outside utf-8", &[("x-sim-note", b"\xff\xfe")], "x-sim-note"),
            (
                "non-ASCII bytes that are valid utf-8",
                &[("x-sim-note", "café".as_bytes())],
                "x-sim-note",
            ),
            (
                "a name spelled in upper case, beside others",
                &[
                    ("X-Sim-Note", b"left\tright"),
                    ("host", b"route53.amazonaws.com"),
                    ("content-type", b"application/xml"),
                ],
                "x-sim-note",
            ),
        ];
        for (case, headers, read_back) in rows {
            remember(&parts(headers));
            let expected = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(read_back))
                .map(|(_, value)| value.to_vec());
            let actual = sent_header_value(read_back);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {read_back:?} as the bytes it arrived with, got \
                 {actual:?}"
            );
        }
        // And one request's note is never read as another's: a request that sends a header the
        // last one did not leaves nothing of that one behind.
        remember(&parts(&[("content-type", b"application/xml")]));
        let left_behind = sent_header_value("x-sim-note");
        assert_eq!(
            left_behind, None,
            "the note must hold only this request's headers, got {left_behind:?}"
        );
    }

    /// RULE: a signed header's value canonicalises to itself trimmed, with every interior run of
    /// white space folded into one space and every other byte — a byte outside ASCII included —
    /// left as the request sent it.
    ///
    /// The rows differ along what the rule generalises over: which white space the value carries
    /// and where (none, leading, trailing, an interior run of spaces, an interior tab, a mixed
    /// run), and what its other bytes are (ASCII, ISO-8859-1 octets, bytes outside UTF-8, UTF-8
    /// of a character outside ASCII).
    #[test]
    fn a_signed_value_canonicalises_to_its_bytes_with_its_white_space_folded() {
        // (case, the value as sent, its canonical form)
        let rows: [(&str, &[u8], &[u8]); 9] = [
            ("plain text", b"application/xml", b"application/xml"),
            ("leading and trailing spaces", b"  text  ", b"text"),
            ("an interior run of spaces", b"left   right", b"left right"),
            ("an interior tab", b"left\tright", b"left right"),
            ("a mixed interior run", b"left \t  right", b"left right"),
            ("iso-8859-1 octets", b"caf\xe9 cr\xe8me", b"caf\xe9 cr\xe8me"),
            ("iso-8859-1 octets around a folded run", b" caf\xe9   noir ", b"caf\xe9 noir"),
            ("bytes outside utf-8", b"\xff\xfe", b"\xff\xfe"),
            ("utf-8 of a character outside ascii", "café".as_bytes(), "café".as_bytes()),
        ];
        for (case, sent, expected) in rows {
            let actual = canonical_value(sent);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The canonical URI and query string of a request, which the canonical request states
    /// beside its headers.
    ///
    /// The rows differ along what the rule generalises over: a plain path, an empty one, a path
    /// of unreserved characters, one carrying a character the encoding does not keep and one
    /// carrying an encoded separator — each under BOTH path encodings a signing name's endpoint
    /// rules select; and for the query, no parameter, one, several out of order, a parameter
    /// with no value, a value whose separator travels encoded, and the signature field a
    /// canonical query leaves out.
    #[test]
    fn the_address_canonicalises_as_sigv4_states_it() {
        // (case, the path as sent, its canonical form encoded once, encoded twice)
        let paths: [(&str, &str, &str, &str); 5] = [
            (
                "a resource read",
                "/2013-04-01/hostedzone/Z0EXAMPLE",
                "/2013-04-01/hostedzone/Z0EXAMPLE",
                "/2013-04-01/hostedzone/Z0EXAMPLE",
            ),
            ("no path at all", "", "/", "/"),
            ("a path of unreserved characters", "/a-b_c.d~e", "/a-b_c.d~e", "/a-b_c.d~e"),
            ("a path carrying a space", "/a b", "/a%20b", "/a%20b"),
            (
                // The one case the two encodings differ at: a path that already carries an
                // escape is decoded and encoded once by the S3-family reading — so it
                // canonicalises as the path it NAMES — and encoded a second time by every
                // other, which signs the path as it travels.
                "a path carrying an encoded separator",
                "/a%2Fb",
                "/a/b",
                "/a%252Fb",
            ),
        ];
        for (case, sent, once, twice) in paths {
            let actual = canonical_uri(sent, PathEncoding::EncodedOnce);
            assert_eq!(
                actual, once,
                "case {case:?} encoded once: expected {once:?}, got {actual:?}"
            );
            let actual = canonical_uri(sent, PathEncoding::EncodedTwice);
            assert_eq!(
                actual, twice,
                "case {case:?} encoded twice: expected {twice:?}, got {actual:?}"
            );
        }
        // (case, the query as sent, its canonical form)
        let queries: [(&str, &str, &str); 6] = [
            ("no query", "", ""),
            ("one parameter", "maxitems=1", "maxitems=1"),
            ("two parameters out of order", "name=b&dnsname=a", "dnsname=a&name=b"),
            ("a parameter with no value", "delegationsetid", "delegationsetid="),
            (
                "a value whose separator travels encoded",
                "id=%2Fhostedzone%2FZ1",
                "id=%2Fhostedzone%2FZ1",
            ),
            (
                "the signature field, which no canonical query states",
                "X-Amz-Date=20260101T000000Z&X-Amz-Signature=deadbeef",
                "X-Amz-Date=20260101T000000Z",
            ),
        ];
        for (case, sent, expected) in queries {
            let actual = canonical_query(sent);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The canonical query over the parameters AS SENT, which is the string a SENDER signs.
    ///
    /// The rows differ along what the rule generalises over: a query whose parameters are
    /// already written the way SigV4 encodes one (where the two readings are one string), and
    /// each way a query can differ from its decoded-and-re-encoded form — a character its
    /// sender left unencoded, an escape written in lower case, an escape of a character that
    /// needs none, and an empty item. Each row states both readings, so what the test pins is
    /// WHERE they part and not merely one of them.
    #[test]
    fn a_query_canonicalises_as_the_request_sent_it() {
        // (case, the query as sent, its canonical form as sent, its decoded-and-re-encoded one)
        let rows: [(&str, &str, &str, &str); 8] = [
            ("no query", "", "", ""),
            ("one parameter", "max-keys=1", "max-keys=1", "max-keys=1"),
            (
                "two parameters out of order",
                "max-keys=1&list-type=2",
                "list-type=2&max-keys=1",
                "list-type=2&max-keys=1",
            ),
            ("a parameter with no value", "max-keys", "max-keys=", "max-keys="),
            // The four the two readings part on.
            ("a raw plus", "max-keys=1+1", "max-keys=1+1", "max-keys=1%2B1"),
            (
                "an escape in lower case",
                "max-keys=%2f1",
                "max-keys=%2f1",
                "max-keys=%2F1",
            ),
            (
                "an escape of an unreserved character",
                "max-keys=%311",
                "max-keys=%311",
                "max-keys=11",
            ),
            ("an empty item", "list-type=2&&max-keys=1", "=&list-type=2&max-keys=1", "list-type=2&max-keys=1"),
        ];
        for (case, sent, as_sent, reencoded) in rows {
            let actual = canonical_query_as_sent(sent);
            assert_eq!(
                actual, as_sent,
                "case {case:?} as sent: expected {as_sent:?}, got {actual:?}"
            );
            let actual = canonical_query(sent);
            assert_eq!(
                actual, reencoded,
                "case {case:?} re-encoded: expected {reencoded:?}, got {actual:?}"
            );
        }
    }

    /// The authority a request signs as its host when it carries no `Host` header of its own.
    #[test]
    fn the_signed_host_falls_back_to_the_authority_the_request_was_addressed_to() {
        // (case, the request target, the authority it states)
        let rows: [(&str, &str, &str); 4] = [
            (
                "an absolute target",
                "https://route53.amazonaws.com/2013-04-01/hostedzone",
                "route53.amazonaws.com",
            ),
            ("an authority with a port", "https://127.0.0.1:9297/resource", "127.0.0.1:9297"),
            ("an authority alone", "https://route53.amazonaws.com", "route53.amazonaws.com"),
            ("a path-only target", "/2013-04-01/hostedzone", ""),
        ];
        for (case, uri, expected) in rows {
            let actual = uri_authority(uri);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
