// SPDX-License-Identifier: CC0-1.0

//! The form an `APIKey` VALUE takes and what it decrypts back to.
//!
//! The CAPTCHA application integration a key is copied INTO — the URL a client loads it
//! from, and the integration this emulator serves there — is
//! [`super::captcha_integration`]'s.
//!
//! An API key is "the generated, encrypted API key" a client "can copy for use in
//! its JavaScript CAPTCHA integration" (`APIKeySummary$APIKey`); the key "contains a
//! set of token domains" (`CreateAPIKey`'s own doc), and `GetDecryptedAPIKey`
//! "returns your API key in decrypted form" so a caller "can check the token domains
//! that you have defined for the key". So the value is an ENCRYPTED BLOB over the key's
//! own record: the key's definition — the scope it was minted in, the set of token domains
//! it was minted over, the version WAF manages it by and the instant it was minted at — is
//! written as a record, the record is sealed, and the sealed blob IS the key value.
//! Decrypting a key therefore recovers the record from the value itself, which is what "in
//! decrypted form" names and what lets a caller check the token domains defined for a key by
//! holding the key.
//!
//! # The form the blob is published in
//!
//! The key's data is sealed by the KEY SERVICE, which is what WAF's own recorded refusal
//! says when a definition carries more of it than one key may: the resource limit it names
//! is that service's data-length bound ([`API_KEY_DATA_BYTES_QUOTA`]). So a published key
//! is the CIPHERTEXT BLOB of that sealing, and the blob is published the way a ciphertext
//! blob is published anywhere: base64 over its standard alphabet, written out in whole
//! four-character groups with the last one padded ([`api_key_coder`]) — the value a client
//! copies verbatim into its JavaScript CAPTCHA integration and hands straight back.
//!
//! Three consequences this module keeps:
//!
//! * a key's WIDTH is the SAME for every key ([`API_KEY_RENDERED_LEN`]). The blob is the
//!   fixed head of the sealing — the format signature, the handles naming what sealed the
//!   key, and the sealing randomness ([`API_KEY_HEADER_LEN`]) — then the sealed data region
//!   and its authentication tag. The data region is the whole byte budget one key's data is
//!   bounded by ([`MAX_API_KEY_DATA_BYTES`]), with the record written into it and the rest
//!   of it filled, so the width a client is handed is far wider than the definition it
//!   carries and tells a holder of a key NOTHING about that definition — not how many token
//!   domains it names, nor how long they are. A definition whose data does not fit that
//!   budget is no key at all: the mint answers the modelled limits exception naming the
//!   quota ([`api_key_data_bytes`] is what measures one against it);
//! * a key is UNPREDICTABLE and unforgeable: every record carries the key's own fresh
//!   identifier and every blob its own fresh sealing randomness, so two mints over one
//!   definition are two different values, and the authentication tag over the whole
//!   header and the sealed region is what says a value handed back is one this service
//!   sealed rather than one a client wrote itself;
//! * the rendering is both the WRITER and the READER of a key, so the form a key is
//!   accepted in ([`is_api_key_shaped`], [`api_key_envelope`]) is the one it is handed out
//!   in — a key handed back to `DeleteAPIKey` or `GetDecryptedAPIKey` is read exactly as it
//!   was minted, a value of any other width or rendering is no blob this service reads, and
//!   a key renders well inside `APIKey`'s own `@length` ceiling.
//!
//! The key's record beside it ([`ApiKeyEntry`]) holds the same definition as stored
//! state, which is what `ListAPIKeys` enumerates and what says which scope HOLDS a
//! key; the value is what carries the definition to whoever holds the key.

use super::*;

/// The bytes every published key opens with: the format version of the sealing, the kind
/// of ciphertext it is, and the length of the handle region behind them (big-endian,
/// [`API_KEY_HANDLE_REGION_LEN`]).
///
/// They are the signature of a sealed blob — the same leading bytes on every one — which
/// is what lets a holder of a key recognise the value as one before handing it back.
const API_KEY_BLOB_SIGNATURE: [u8; 5] = [0x01, 0x02, 0x02, 0x00, 0x78];

/// How long one HANDLE in the blob's header is: SHA-256's output, which is what
/// [`api_key_handle`] produces.
const API_KEY_HANDLE_LEN: usize = 32;

/// How long the region behind [`API_KEY_BLOB_SIGNATURE`] is, which is the length that
/// signature's own last two bytes state: the three handles and the sealing randomness.
const API_KEY_HANDLE_REGION_LEN: usize = 120;

/// How many handles the region carries: the key that sealed the blob, the material it
/// sealed (the key's own identifier) and the namespace it was sealed in.
const API_KEY_HANDLES: usize = 3;

/// The sealing randomness every blob carries, drawn per mint: its first
/// [`API_KEY_NONCE_LEN`] bytes are the AEAD nonce, and the whole of it is authenticated
/// with the sealed region, so no two sealings of one definition produce the same header.
const API_KEY_SEAL_RANDOM_LEN: usize =
    API_KEY_HANDLE_REGION_LEN - API_KEY_HANDLES * API_KEY_HANDLE_LEN;

/// The nonce an API key's sealing carries, in bytes: the width AES-GCM is specified at.
const API_KEY_NONCE_LEN: usize = 12;

/// The authentication tag AES-GCM appends to the sealed region, in bytes.
const API_KEY_TAG_LEN: usize = 16;

/// How long the whole header is: the signature and the region it states the length of.
pub const API_KEY_HEADER_LEN: usize = API_KEY_BLOB_SIGNATURE.len() + API_KEY_HANDLE_REGION_LEN;

/// Everything a blob carries BESIDES the sealed data region: the header in front of it and
/// the authentication tag behind it.
pub const API_KEY_ENVELOPE_OVERHEAD_LEN: usize = API_KEY_HEADER_LEN + API_KEY_TAG_LEN;

/// The GENERATION of the sealed record this build writes and reads, so a value sealed
/// under a layout this build does not know is not read as though it were this one.
const API_KEY_RECORD_GENERATION: u8 = 7;

/// How many bytes of the record [`API_KEY_RECORD_GENERATION`] takes.
const API_KEY_GENERATION_LEN: usize = 1;

/// How many bytes of the record the `Scope` the key was minted in takes: one of the two
/// namespaces the model has (`smithy_query(query="shape",shape="Scope")` →
/// `CLOUDFRONT | REGIONAL`), written as the byte that names it
/// ([`api_key_scope_byte`]).
const API_KEY_SCOPE_LEN: usize = 1;

/// How many bytes of the record the version WAF manages the key by takes
/// (`APIKeySummary$Version`, an `APIKeyVersion`: "internal value used by WAF to manage
/// the key", `range(min 0)` over a 32-bit integer — [`MINTED_API_KEY_VERSION`]).
///
/// Part of the key's record, so it travels INSIDE the value like the rest of it: a
/// value whose version is not the one the record beside it carries is not that key,
/// which is what lets a read check the key it was handed against the key it holds
/// rather than only against its own store.
const API_KEY_VERSION_LEN: usize = (i32::BITS / u8::BITS) as usize;

/// How many bytes of the record the instant the key was minted at takes
/// (`APIKeySummary$CreationTimestamp`), in the milliseconds since the Unix epoch a
/// modelled timestamp is compared at (see [`date_time_millis`]).
const API_KEY_CREATION_TIMESTAMP_LEN: usize = (i64::BITS / u8::BITS) as usize;

/// How many bytes of [`fresh_entropy`] the key's own identifier is drawn from, carried
/// in the record as those bytes themselves.
///
/// The identifier is what makes a key UNPREDICTABLE: everything else the record
/// carries is the definition the request named, so without it a key would be a
/// function of the request and two mints over one definition would be one value.
const API_KEY_IDENTIFIER_BYTES: usize = 16;

/// The identifier is drawn from a digest that HAS that many bytes, so the slice
/// [`api_key_record`] carries is always there.
const _: () = assert!(API_KEY_IDENTIFIER_BYTES <= 32);

/// The byte the record writes BETWEEN the token domains it carries.
///
/// A token domain is text over `TokenDomain`'s own pattern
/// (`smithy_query(query="shape",shape="TokenDomain")` → `^[\w\.\-/]+$`), which admits no
/// control character, so this separates the domains of a set unambiguously and costs one
/// byte per FURTHER domain and nothing per key.
const API_KEY_DOMAIN_SEPARATOR: u8 = b'\n';

/// Everything the sealed record carries BESIDES the token domains themselves: the
/// generation it is written under, the scope, the version, the creation instant and the
/// key's own identifier.
pub const API_KEY_RECORD_OVERHEAD_LEN: usize = API_KEY_GENERATION_LEN
    + API_KEY_SCOPE_LEN
    + API_KEY_VERSION_LEN
    + API_KEY_CREATION_TIMESTAMP_LEN
    + API_KEY_IDENTIFIER_BYTES;

/// How many bytes of the sealed data region state HOW FAR the record written into it
/// reaches, big-endian, so the rest of the region is filler rather than part of the
/// record.
///
/// The region is one fixed width whatever the definition is ([`MAX_API_KEY_DATA_BYTES`]),
/// so something in it has to say where the record ends; this is it, and it is part of the
/// key's own data like the record it measures.
const API_KEY_DATA_LENGTH_LEN: usize = (u16::BITS / u8::BITS) as usize;

/// How many characters a blob of `bytes` bytes renders as: base64 carries four
/// characters per three bytes and pads the last group out ([`api_key_coder`]), so every
/// rendering is a whole number of four-character groups.
const fn api_key_rendered_len(bytes: usize) -> usize {
    bytes.div_ceil(3) * BASE64_GROUP_CHARACTERS
}

/// The longest value `APIKey` allows
/// (`smithy_query(query="shape",shape="APIKey")` → `@length(1..2048)`).
const MAX_API_KEY_LENGTH: usize = 2048;

/// The byte budget one API key's DATA has: the whole region the sealing carries, into
/// which the key's record is written ([`api_key_data_region`]).
///
/// A key is its definition ENCRYPTED, so how much a single key can be defined over is
/// bounded by how much data its sealing carries, and WAF holds that bound as a quota of
/// its own ([`API_KEY_DATA_BYTES_QUOTA`]): a definition whose key data is wider is no key
/// WAF issues, so `CreateAPIKey` answers the modelled limits exception naming that quota
/// rather than a key ([`api_key_data_bytes`] measures a definition against it).
///
/// No published figure states the byte count, so the figure itself is this service's
/// own — like [`MAX_API_KEYS_PER_SCOPE`] — but what it has to be is bounded on both sides
/// by what IS known. The recorded refusal of this quota is for a definition WELL INSIDE
/// what the members' own constraints admit (`APIKeyTokenDomains` is `@length(min 1)` over
/// a `TokenDomain` of up to 253 characters, and one key may be used for
/// [`MAX_TOKEN_DOMAINS_PER_API_KEY`] of them), so the bound sits below that ceiling rather
/// than at it; and it is well above every definition a client application's CAPTCHA
/// integration is registered for — the documented five domains of an ordinary host name
/// each — so what the quota bounds is a definition no client writes. The round byte count
/// between the two is this one.
pub const MAX_API_KEY_DATA_BYTES: usize = 256;

/// The token WAF names [`MAX_API_KEY_DATA_BYTES`] by in its resource-limit sentence, as
/// the recorded refusal of that quota carries it.
///
/// WAF names the quota a request hit rather than describing it (see
/// [`NUM_TOKEN_DOMAINS_IN_API_KEY_QUOTA`]), so a client reads WHICH limit to split the
/// definition under from the message.
pub const API_KEY_DATA_BYTES_QUOTA: &str = "API_KEY_KMS_DATA_BYTES_LENGTH";

/// How many bytes of key data a definition over `token_domains` takes up in the sealed
/// region: the record [`api_key_record`] writes for it — its fixed fields
/// ([`API_KEY_RECORD_OVERHEAD_LEN`]), the domains' own bytes, and one separator between
/// each pair of them — beside the field stating how far that record reaches
/// ([`API_KEY_DATA_LENGTH_LEN`]).
///
/// Measured over the domain SET a key is minted with ([`normalized_token_domains`]),
/// because that set is what the record carries: a domain a request names twice is one
/// domain of the definition and costs the key's data once.
///
/// What this measures is how much of the key's data budget a definition OCCUPIES, not how
/// wide the key it mints is: every key is published at one width
/// ([`API_KEY_RENDERED_LEN`]), so a definition occupying more of the budget mints a key of
/// exactly the same width — until it does not fit the budget at all, which is the quota
/// refusal.
pub fn api_key_data_bytes(token_domains: &[String]) -> usize {
    let domains = normalized_token_domains(token_domains);
    let defined: usize = domains.iter().map(String::len).sum();
    API_KEY_DATA_LENGTH_LEN
        + API_KEY_RECORD_OVERHEAD_LEN
        + defined
        + domains.len().saturating_sub(1)
}

/// The width of EVERY published key's blob, in bytes: the sealing's own fixed parts
/// ([`API_KEY_ENVELOPE_OVERHEAD_LEN`]) over the whole data region one key carries
/// ([`MAX_API_KEY_DATA_BYTES`]).
///
/// One width rather than a band, because the data region is the budget itself and not the
/// definition written into it: a value of any other width is no blob this service reads,
/// which is what tells a value that is no key apart from a blob whose sealed bytes were
/// altered ([`is_api_key_shaped`]), and the two are refused with different reasons
/// ([`invalid_api_key_exception`]).
pub const API_KEY_ENVELOPE_LEN: usize = API_KEY_ENVELOPE_OVERHEAD_LEN + MAX_API_KEY_DATA_BYTES;

/// How many characters a published key is: the rendering of [`API_KEY_ENVELOPE_LEN`]
/// bytes, which every key renders at.
pub const API_KEY_RENDERED_LEN: usize = api_key_rendered_len(API_KEY_ENVELOPE_LEN);

/// Every key renders inside the model's ceiling, the data region has room for a record
/// above its own fixed fields, and the sealing randomness carries the nonce.
const _: () = assert!(
    API_KEY_RENDERED_LEN <= MAX_API_KEY_LENGTH
        && API_KEY_DATA_LENGTH_LEN + API_KEY_RECORD_OVERHEAD_LEN < MAX_API_KEY_DATA_BYTES
        && API_KEY_NONCE_LEN <= API_KEY_SEAL_RANDOM_LEN
);

/// The key an API key's data is sealed under, drawn once for the lifetime of the process.
///
/// The 256-bit secret is drawn from [`fresh_entropy`] and never leaves this module: it is
/// not a caller's credential and is in no response, no log and no file — it exists so that
/// the token a client is handed is genuinely encrypted, and so that a key handed back is a
/// key this service sealed rather than one the client wrote itself. The AEAD is the
/// maintained `aes-gcm` implementation; nothing here hand-rolls one.
///
/// The `id` beside it is what the blob NAMES the sealing key by, through a one-way handle
/// ([`api_key_sealing_handle`]): a published key says which key sealed it without carrying
/// anything the secret can be recovered from.
struct ApiKeySealing {
    /// The AEAD the data region is sealed with.
    cipher: ::aes_gcm::Aes256Gcm,
    /// The bytes the sealing key is named by, behind a digest.
    id: [u8; API_KEY_IDENTIFIER_BYTES],
}

/// The process's own sealing ([`ApiKeySealing`]).
fn api_key_sealing() -> &'static ApiKeySealing {
    use ::aes_gcm::KeyInit;

    static SEALING: ::std::sync::OnceLock<ApiKeySealing> = ::std::sync::OnceLock::new();
    SEALING.get_or_init(|| {
        let secret = fresh_entropy();
        let mut id = [0_u8; API_KEY_IDENTIFIER_BYTES];
        id.copy_from_slice(&fresh_entropy()[..API_KEY_IDENTIFIER_BYTES]);
        ApiKeySealing {
            cipher: ::aes_gcm::Aes256Gcm::new(::aes_gcm::Key::<::aes_gcm::Aes256Gcm>::from_slice(
                &secret,
            )),
            id,
        }
    })
}

/// The coder a published key is written with: base64 over its STANDARD alphabet
/// (`A-Za-z0-9+/`), padded out to whole four-character groups — the encoding a ciphertext
/// blob is published in.
///
/// Every character of it is non-whitespace, which is `APIKey`'s own `pattern(\S)`. The
/// alphabet is the published one rather than a recoding of it: a key is an OPAQUE token
/// that a client copies verbatim into its JavaScript CAPTCHA integration and hands back to
/// this service unchanged, so what a holder of a key sees has to be what WAF publishes a
/// key as — anything that carries such a value into a URI escapes it as it escapes any
/// other opaque value, and a reader that decodes a key before using it reads this alphabet.
///
/// The one coder for both directions: a key is MINTED with it ([`new_api_key`]) and a key
/// handed back is READ with it ([`api_key_envelope`]), so the form this service accepts is
/// the form it hands out.
fn api_key_coder() -> &'static ::base64::engine::general_purpose::GeneralPurpose {
    &::base64::engine::general_purpose::STANDARD
}

/// The SHA-256 of `parts`, which is the one digest a blob's handles are built with.
fn api_key_handle(parts: &[&[u8]]) -> [u8; API_KEY_HANDLE_LEN] {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// The one-way handle of the key that sealed a blob, so the blob names it without
/// carrying anything a reader could recover it from. A blob whose handle is not this one
/// was not sealed here and is not opened here.
fn api_key_sealing_handle() -> [u8; API_KEY_HANDLE_LEN] {
    api_key_handle(&[b"api-key-sealing\0", &api_key_sealing().id])
}

/// The one-way handle of the MATERIAL a blob sealed: the key's own fresh identifier, the
/// one thing that differs between two mints over one definition.
fn api_key_material_handle(identifier: &[u8]) -> [u8; API_KEY_HANDLE_LEN] {
    api_key_handle(&[b"api-key-material\0", identifier])
}

/// The one-way handle of the NAMESPACE a blob was sealed in: the scope the key lives in,
/// bound to the key's own identifier so the handle names the scope to a reader holding the
/// record and to nobody else.
fn api_key_namespace_handle(scope: &str, identifier: &[u8]) -> [u8; API_KEY_HANDLE_LEN] {
    api_key_handle(&[b"api-key-namespace\0", scope.as_bytes(), identifier])
}

/// The byte the record names `scope` by, or `None` for a value that names no scope at
/// all — a key is minted in one of the two namespaces the model has, and a value
/// outside them names none.
fn api_key_scope_byte(scope: &str) -> Option<u8> {
    API_KEY_SCOPE_BYTES
        .iter()
        .find(|(word, _)| *word == scope)
        .map(|(_, byte)| *byte)
}

/// The `Scope` word `byte` names, the inverse of [`api_key_scope_byte`], or `None` for a
/// byte naming no namespace.
fn api_key_scope_word(byte: u8) -> Option<&'static str> {
    API_KEY_SCOPE_BYTES
        .iter()
        .find(|(_, named)| *named == byte)
        .map(|(word, _)| *word)
}

/// The byte each `Scope` word is written as inside a key's record, stated once so the
/// writer and the reader of a key cannot disagree on it.
const API_KEY_SCOPE_BYTES: &[(&str, u8)] = &[(SCOPE_CLOUDFRONT, 1), (SCOPE_REGIONAL, 2)];

/// The record an API key's blob seals: the key's own RECORD — the scope it was
/// minted in, the token domains it "contains" as the set they are
/// ([`normalized_token_domains`]), the version WAF manages it by and the instant it was
/// minted — beside the generation it is written under and the key's own `identifier`.
///
/// `None` when there is no key to seal at all: a scope that names neither namespace, a
/// definition naming no token domain (`TokenDomains` is `length(min 1)`), or a domain
/// carrying the byte the record separates domains with, which no `TokenDomain` does.
fn api_key_record(
    scope: &str,
    token_domains: &[String],
    created_at_millis: i64,
    identifier: &[u8],
) -> Option<Vec<u8>> {
    let domains = normalized_token_domains(token_domains);
    if domains.is_empty()
        || domains
            .iter()
            .any(|domain| domain.is_empty() || domain.as_bytes().contains(&API_KEY_DOMAIN_SEPARATOR))
    {
        return None;
    }
    let mut record: Vec<u8> = Vec::with_capacity(API_KEY_RECORD_OVERHEAD_LEN);
    record.push(API_KEY_RECORD_GENERATION);
    record.push(api_key_scope_byte(scope)?);
    // The version a key WAF minted carries, which is the version its record is written
    // with: nothing here re-versions a stored key, so the value and the record agree on
    // it for the key's whole life.
    record.extend_from_slice(&MINTED_API_KEY_VERSION.to_be_bytes());
    record.extend_from_slice(&created_at_millis.to_be_bytes());
    record.extend_from_slice(identifier);
    for (index, domain) in domains.iter().enumerate() {
        if index > 0 {
            record.push(API_KEY_DOMAIN_SEPARATOR);
        }
        record.extend_from_slice(domain.as_bytes());
    }
    Some(record)
}

/// The DATA REGION a key's blob seals: the whole budget one key's data has
/// ([`MAX_API_KEY_DATA_BYTES`]), carrying how far the record reaches, the record itself
/// ([`api_key_record`]) and filler for the rest of the budget.
///
/// `None` when there is no record to seal, or when the record does not fit the budget —
/// the definition the quota refuses.
///
/// The region is the budget rather than the record, which is what makes every published
/// key one width: the value a client is handed is as wide for a key over one short domain
/// as for a key over five long ones, so it discloses nothing about the definition sealed
/// inside it.
fn api_key_data_region(
    scope: &str,
    token_domains: &[String],
    created_at_millis: i64,
    identifier: &[u8],
) -> Option<Vec<u8>> {
    let record = api_key_record(scope, token_domains, created_at_millis, identifier)?;
    let stated = u16::try_from(record.len()).ok()?;
    if API_KEY_DATA_LENGTH_LEN + record.len() > MAX_API_KEY_DATA_BYTES {
        return None;
    }
    let mut region: Vec<u8> = Vec::with_capacity(MAX_API_KEY_DATA_BYTES);
    region.extend_from_slice(&stated.to_be_bytes());
    region.extend_from_slice(&record);
    region.resize(MAX_API_KEY_DATA_BYTES, 0);
    Some(region)
}

/// The HEADER of a key's blob: the signature every published key opens with, the handle
/// naming the key that sealed it, the handle naming the material it sealed, the handle
/// naming the namespace it was sealed in, and the sealing randomness.
///
/// The whole of it is authenticated with the sealed region, so altering any byte of it is
/// a value that does not open.
fn api_key_blob_header(
    scope: &str,
    identifier: &[u8],
    sealing_random: &[u8],
) -> Option<Vec<u8>> {
    let mut header: Vec<u8> = Vec::with_capacity(API_KEY_HEADER_LEN);
    header.extend_from_slice(&API_KEY_BLOB_SIGNATURE);
    header.extend_from_slice(&api_key_sealing_handle());
    header.extend_from_slice(&api_key_material_handle(identifier));
    header.extend_from_slice(&api_key_namespace_handle(scope, identifier));
    header.extend_from_slice(sealing_random.get(..API_KEY_SEAL_RANDOM_LEN)?);
    (header.len() == API_KEY_HEADER_LEN).then_some(header)
}

/// A fresh API key value for a key defined in `scope` over `token_domains` at
/// `created_at_millis`, or `None` when there is no key to hand back: a scope that
/// names no namespace, or a definition whose data does not fit one key's budget.
///
/// `CreateAPIKey` answers "the generated, encrypted API key", an `APIKey`
/// (`@length(1..2048)`, `@pattern(\S)` —
/// `smithy_query(query="shape",shape="APIKey")`), and the key "contains a set of token
/// domains" a caller can "check" by decrypting it. So the value is the key's own
/// definition, sealed and published as the ciphertext blob it is: the blob's header
/// ([`api_key_blob_header`]), then the sealed data region ([`api_key_data_region`]) and its
/// authentication tag, rendered with [`api_key_coder`].
///
/// Every key is therefore published at ONE width ([`API_KEY_RENDERED_LEN`]), well inside
/// `APIKey`'s own ceiling, whatever definition it carries.
///
/// Each key carries its own identifier ([`API_KEY_IDENTIFIER_BYTES`]) and its own sealing
/// randomness, so two mints over one definition are two different values and no key can be
/// predicted from the definition it was asked for. A key is nevertheless MINTED only for a
/// definition the scope does not already hold one for
/// ([`ComAmazonawsWafv2Awswaf20190729State::api_key_for_token_domains`]), so a scope
/// holds one key per token-domain set however often a mint is called for it.
pub fn new_api_key(
    scope: &str,
    token_domains: &[String],
    created_at_millis: i64,
) -> Option<String> {
    use ::aes_gcm::aead::{Aead, Payload};
    use ::base64::Engine as _;

    let entropy = fresh_entropy();
    let identifier = entropy.get(..API_KEY_IDENTIFIER_BYTES)?;
    let region = api_key_data_region(scope, token_domains, created_at_millis, identifier)?;
    let drawn = fresh_entropy();
    let header = api_key_blob_header(scope, identifier, &drawn)?;
    let nonce = header.get(API_KEY_HEADER_LEN - API_KEY_SEAL_RANDOM_LEN..)?;
    let sealed = api_key_sealing()
        .cipher
        .encrypt(
            ::aes_gcm::Nonce::from_slice(nonce.get(..API_KEY_NONCE_LEN)?),
            Payload {
                msg: region.as_slice(),
                aad: header.as_slice(),
            },
        )
        .ok()?;
    let mut blob = header;
    blob.extend_from_slice(&sealed);
    // A blob of any other width is not one this service reads back, so it is no key to
    // hand out either: the mint reports that rather than answering a value no reader of a
    // key accepts.
    (blob.len() == API_KEY_ENVELOPE_LEN).then(|| api_key_coder().encode(blob))
}

/// What an API key's blob carries: the RECORD the key was minted with, read
/// back out of the key value itself.
///
/// This is what `GetDecryptedAPIKey` reports — "your API key in decrypted form", so a
/// caller can "check the token domains that you have defined for the key" — and it
/// comes from the value, not from a record beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecryptedApiKey {
    /// The `Scope` the key was defined in.
    pub scope: String,
    /// `APIKeySummary$TokenDomains`: the token domains the key was defined over, as
    /// the set they are ([`normalized_token_domains`]).
    pub token_domains: Vec<String>,
    /// `APIKeySummary$CreationTimestamp` as milliseconds since the Unix epoch.
    pub created_at_millis: i64,
    /// `APIKeySummary$Version`: the version WAF manages the key by, as the value
    /// itself carries it (see [`MINTED_API_KEY_VERSION`]).
    pub version: i32,
}

/// The blob `value` decodes to, or `None` when it is not one at all: not padded base64
/// over the key alphabet ([`api_key_coder`]), or not the width every key is published at
/// ([`API_KEY_RENDERED_LEN`]).
///
/// The rendered width is read first, so a value no key is published at — including one the
/// model's own `APIKey` bounds would admit — is answered without decoding it.
fn api_key_envelope(value: &str) -> Option<Vec<u8>> {
    use ::base64::Engine as _;

    if value.len() != API_KEY_RENDERED_LEN {
        return None;
    }
    let decoded = api_key_coder().decode(value).ok()?;
    (decoded.len() == API_KEY_ENVELOPE_LEN).then_some(decoded)
}

/// How many characters base64 writes one whole group of three bytes as.
const BASE64_GROUP_CHARACTERS: usize = 4;

/// `true` when `value` has the form this service publishes an API key in: a padded
/// standard-base64 blob of the one width a key is published at, as [`new_api_key`] renders
/// it.
///
/// The FORM only, which is the first thing a value must have to be a blob at
/// all: whether the blob is one this service actually sealed is
/// [`decrypt_api_key`]'s answer, and that is what an operation taking a key judges a
/// value by, because a well-rendered blob nothing sealed is no key WAF holds
/// anything for either.
pub fn is_api_key_shaped(value: &str) -> bool {
    api_key_envelope(value).is_some()
}

/// What `value` decrypts to, or `None` when it is not a key this service sealed — a
/// value of another form, one sealed under another record generation or by another
/// sealing key, or one whose authentication tag does not hold.
pub fn decrypt_api_key(value: &str) -> Option<DecryptedApiKey> {
    use ::aes_gcm::aead::{Aead, Payload};

    let blob = api_key_envelope(value)?;
    let header = blob.get(..API_KEY_HEADER_LEN)?;
    let sealed = blob.get(API_KEY_HEADER_LEN..)?;
    if !header.starts_with(&API_KEY_BLOB_SIGNATURE) {
        return None;
    }
    let handles = header.get(API_KEY_BLOB_SIGNATURE.len()..)?;
    if handles.get(..API_KEY_HANDLE_LEN)? != api_key_sealing_handle() {
        return None;
    }
    let material = handles.get(API_KEY_HANDLE_LEN..2 * API_KEY_HANDLE_LEN)?;
    let namespace = handles.get(2 * API_KEY_HANDLE_LEN..API_KEY_HANDLES * API_KEY_HANDLE_LEN)?;
    let nonce = handles.get(API_KEY_HANDLES * API_KEY_HANDLE_LEN..)?;
    let region = api_key_sealing()
        .cipher
        .decrypt(
            ::aes_gcm::Nonce::from_slice(nonce.get(..API_KEY_NONCE_LEN)?),
            Payload {
                msg: sealed,
                aad: header,
            },
        )
        .ok()?;
    let (decrypted, identifier) = decrypted_definition(&region)?;
    // The handles name the record the blob carries, so a blob whose header names another
    // record than the one it sealed is no key of this service's either.
    (material == api_key_material_handle(&identifier)
        && namespace == api_key_namespace_handle(&decrypted.scope, &identifier))
    .then_some(decrypted)
}

/// The definition the sealed data `region` spells and the key identifier its record
/// carries, or `None` for a region this build does not read as one: a record reaching
/// past the region, another generation, a scope naming no namespace, a record too short to
/// carry its fixed fields, or a definition naming no token domain.
///
/// The inverse of [`api_key_data_region`], field for field, so what a key is MINTED with
/// is what a key READS back.
fn decrypted_definition(region: &[u8]) -> Option<(DecryptedApiKey, Vec<u8>)> {
    let stated = u16::from_be_bytes(region.get(..API_KEY_DATA_LENGTH_LEN)?.try_into().ok()?);
    let reach = API_KEY_DATA_LENGTH_LEN + usize::from(stated);
    let record = region.get(API_KEY_DATA_LENGTH_LEN..reach)?;
    if *record.first()? != API_KEY_RECORD_GENERATION {
        return None;
    }
    let scope = api_key_scope_word(*record.get(API_KEY_GENERATION_LEN)?)?.to_string();
    let version_at = API_KEY_GENERATION_LEN + API_KEY_SCOPE_LEN;
    let version = i32::from_be_bytes(
        record
            .get(version_at..version_at + API_KEY_VERSION_LEN)?
            .try_into()
            .ok()?,
    );
    let minted_at = version_at + API_KEY_VERSION_LEN;
    let created_at_millis = i64::from_be_bytes(
        record
            .get(minted_at..minted_at + API_KEY_CREATION_TIMESTAMP_LEN)?
            .try_into()
            .ok()?,
    );
    let identifier = record
        .get(minted_at + API_KEY_CREATION_TIMESTAMP_LEN..API_KEY_RECORD_OVERHEAD_LEN)?
        .to_vec();
    let mut token_domains: Vec<String> = Vec::new();
    for domain in record
        .get(API_KEY_RECORD_OVERHEAD_LEN..)?
        .split(|byte| *byte == API_KEY_DOMAIN_SEPARATOR)
    {
        let domain = ::std::str::from_utf8(domain).ok()?;
        if domain.is_empty() {
            return None;
        }
        token_domains.push(domain.to_string());
    }
    Some((
        DecryptedApiKey {
            scope,
            token_domains,
            created_at_millis,
            version,
        },
        identifier,
    ))
}
