// SPDX-License-Identifier: CC0-1.0

//! The `fingerprint` an account publishes for a key pair whose public half a
//! caller BROUGHT — `ImportKeyPair` followed by the reads that report the record,
//! `GetKeyPair` and `GetKeyPairs` — driven over the wire the service speaks:
//! `POST /` with `X-Amz-Target: Lightsail_20161128.<Operation>` and an
//! `awsJson1_1` body, dispatched by the multi-service router.
//!
//! RULE: for a key pair the caller imported the public half of, the published
//! `fingerprint` ("The RSA fingerprint of the key pair", `KeyPair$fingerprint`;
//! `smithy_query(query="shape",shape="KeyPair")`) is the MD5 digest of that key's
//! DER-encoded public half — the `SubjectPublicKeyInfo` `openssl rsa -pubout
//! -outform DER` writes — rendered as colon-separated lowercase hex octets, and
//! so SIXTEEN octets wide. It is the value a client computes for the same `.pub`
//! file with `ssh-keygen -l -E md5` (dropping that tool's `MD5:` prefix) or by
//! piping the DER into `openssl md5 -c`, which is the comparison the member
//! exists for.
//!
//! The expected value here is computed from the key material the row submitted,
//! by DER and MD5 code written out in this file rather than by calling the
//! encoders the handler uses, so the assertions state the rule instead of
//! repeating the implementation.
//!
//! The rows differ along everything the rule generalises over: the key's modulus
//! LENGTH (the length most tools write, one byte above it, and the two longer
//! lengths `ssh-keygen -b` offers), its public EXPONENT (65537 and 3), which
//! published rendering of the key's `ssh-rsa` encoding the value carries (the
//! base64 body alone, the body with whitespace around it, the whole OpenSSH line,
//! that line with a comment, and that line as a `.pub` file holds it), the name
//! the pair is held under, and the Region the call is made in. A real key this
//! service minted itself is imported too, so the rule is checked on key material
//! the suite did not write.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::instance_lifecycle::Emulator;

/// How many bytes an MD5 digest is, and so how many colon-separated octets an
/// imported key pair's published fingerprint carries.
///
/// `pub(crate)` so the sibling suite that drives `ImportKeyPair` end to end
/// ([`crate::key_pair_create`]) checks the published form the same way.
pub(crate) const MD5_DIGEST_BYTES: usize = 16;

/// Whether `value` is the form an imported key pair's fingerprint is published
/// in: one lowercase-hex octet per byte of an MD5 digest, the octets joined by
/// colons.
///
/// `pub(crate)` so a sibling suite checks a published fingerprint the same way.
pub(crate) fn is_md5_colon_hex(value: &str) -> bool {
    let octets: Vec<&str> = value.split(':').collect();
    octets.len() == MD5_DIGEST_BYTES
        && octets.iter().all(|octet| {
            octet.len() == 2
                && octet
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        })
}

/// The fingerprint an account publishes for the IMPORTED key whose DER-encoded
/// public half is `der`: its MD5 digest in colon-separated lowercase hex.
///
/// `pub(crate)` so a sibling suite that already holds a key's DER
/// ([`crate::key_pair_create::public_key_der`]) expects the same value for it.
pub(crate) fn imported_fingerprint(der: &[u8]) -> String {
    use ::md5::Digest;

    colon_hex(&::md5::Md5::digest(der))
}

/// `bytes` as the colon-separated lowercase hex a hex key fingerprint is
/// published in.
fn colon_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<String>>()
        .join(":")
}

// ---------------------------------------------------------------------------
// The key material a row submits, built from its own bytes
// ---------------------------------------------------------------------------

/// The algorithm name the modelled input fixes for the key an import brings: "A
/// base64-encoded public key of the ssh-rsa type"
/// (`ImportKeyPairRequest$publicKeyBase64`):
/// `smithy_query(query="operation",operation="ImportKeyPair")`.
const SSH_RSA: &str = "ssh-rsa";

/// One length-prefixed field of an SSH wire encoding (RFC 4253 section 6.6): the
/// four-byte big-endian length and the bytes.
fn ssh_field(bytes: &[u8]) -> Vec<u8> {
    let mut field = (bytes.len() as u32).to_be_bytes().to_vec();
    field.extend_from_slice(bytes);
    field
}

/// `value`, a big-endian unsigned integer, as an SSH `mpint`: signed, so a value
/// whose top bit is set carries a leading zero byte.
fn ssh_mpint(value: &[u8]) -> Vec<u8> {
    let trimmed = &value[value.iter().position(|byte| *byte != 0).unwrap_or(value.len())..];
    let mut mpint = Vec::with_capacity(trimmed.len() + 1);
    if trimmed.first().is_some_and(|byte| byte & 0x80 != 0) {
        mpint.push(0);
    }
    mpint.extend_from_slice(trimmed);
    ssh_field(&mpint)
}

/// An RSA modulus of `bits` bits whose bytes depend on `seed`, so two rows asking
/// for different seeds carry different keys. The top bit is set, so the value
/// really is `bits` bits wide, and the low bit is set, as the product of two odd
/// primes is.
fn rsa_modulus(bits: usize, seed: u8) -> Vec<u8> {
    let mut modulus: Vec<u8> = (0..bits / 8)
        .map(|index| seed.wrapping_mul(31).wrapping_add(index as u8) | 0x01)
        .collect();
    if let Some(first) = modulus.first_mut() {
        *first |= 0x80;
    }
    if let Some(last) = modulus.last_mut() {
        *last |= 0x01;
    }
    modulus
}

/// The `ssh-rsa` public key blob of the key `modulus`/`exponent`: the key's own
/// RFC 4253 encoding, which is what the base64 of `publicKeyBase64` carries.
fn rsa_blob(modulus: &[u8], exponent: &[u8]) -> Vec<u8> {
    let mut blob = ssh_field(SSH_RSA.as_bytes());
    blob.extend(ssh_mpint(exponent));
    blob.extend(ssh_mpint(modulus));
    blob
}

// ---------------------------------------------------------------------------
// The DER the published digest is taken over, written out here
// ---------------------------------------------------------------------------

/// One DER type-length-value: the tag, the length in DER's definite form, and the
/// body.
fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut encoded = vec![tag];
    if body.len() < 0x80 {
        encoded.push(body.len() as u8);
    } else {
        let length = body.len().to_be_bytes();
        let significant = &length[length.iter().position(|byte| *byte != 0).unwrap_or(0)..];
        encoded.push(0x80 | significant.len() as u8);
        encoded.extend_from_slice(significant);
    }
    encoded.extend_from_slice(body);
    encoded
}

/// `value`, a big-endian unsigned integer, as a DER `INTEGER` — signed, so a
/// value whose top bit is set carries a leading zero byte.
fn der_integer(value: &[u8]) -> Vec<u8> {
    let trimmed = &value[value.iter().position(|byte| *byte != 0).unwrap_or(value.len())..];
    let mut body = Vec::with_capacity(trimmed.len() + 1);
    if trimmed.first().is_some_and(|byte| byte & 0x80 != 0) {
        body.push(0);
    }
    body.extend_from_slice(trimmed);
    der_tlv(0x02, &body)
}

/// The DER body of the `rsaEncryption` object identifier, 1.2.840.113549.1.1.1
/// (RFC 8017 appendix C), which the `SubjectPublicKeyInfo` of an RSA key names.
const RSA_ENCRYPTION_OID: [u8; 9] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];

/// The DER `SubjectPublicKeyInfo` (RFC 5280 section 4.1) of the RSA key
/// `modulus`/`exponent` — the bytes `openssl rsa -pubout -outform DER` writes,
/// which an imported RSA key pair's published fingerprint is the MD5 digest of.
fn rsa_subject_public_key_info(modulus: &[u8], exponent: &[u8]) -> Vec<u8> {
    let mut pkcs1 = der_integer(modulus);
    pkcs1.extend(der_integer(exponent));
    let pkcs1 = der_tlv(0x30, &pkcs1);

    let mut algorithm = der_tlv(0x06, &RSA_ENCRYPTION_OID);
    algorithm.extend(der_tlv(0x05, &[]));
    let mut info = der_tlv(0x30, &algorithm);

    let mut bit_string = vec![0u8];
    bit_string.extend_from_slice(&pkcs1);
    info.extend(der_tlv(0x03, &bit_string));
    der_tlv(0x30, &info)
}

// ---------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------

/// Which published rendering of the key's `ssh-rsa` encoding a row submits as
/// `publicKeyBase64`.
#[derive(Clone, Copy, Debug)]
enum Rendering {
    /// The base64 body alone — the key material without the key-type token the
    /// reporting members publish it behind.
    Body,
    /// The body with whitespace around it, as a value read out of a file
    /// arrives.
    PaddedBody,
    /// The whole OpenSSH public key line, `<algorithm> <body>`.
    OpensshLine,
    /// The whole OpenSSH line with the comment such a line may carry.
    OpensshLineWithComment,
    /// The whole OpenSSH line as a `.pub` file holds it, with its newline.
    OpensshLineWithNewline,
}

impl Rendering {
    /// The `publicKeyBase64` value this rendering of the key `blob` is submitted
    /// as.
    fn value(self, blob: &[u8]) -> String {
        use ::base64::Engine;

        let body = ::base64::engine::general_purpose::STANDARD.encode(blob);
        match self {
            Self::Body => body,
            Self::PaddedBody => format!("  {body}\n"),
            Self::OpensshLine => format!("{SSH_RSA} {body}"),
            Self::OpensshLineWithComment => format!("{SSH_RSA} {body} caller@workstation"),
            Self::OpensshLineWithNewline => format!("{SSH_RSA} {body} caller@workstation\n"),
        }
    }
}

/// The public exponent `ssh-keygen` writes, 65537.
const EXPONENT_65537: &[u8] = &[0x01, 0x00, 0x01];

/// The smallest public exponent an RSA key is published with, 3 — a second
/// exponent, so the digest is shown to cover the whole key and not its modulus
/// alone.
const EXPONENT_3: &[u8] = &[0x03];

/// One import: the key the request carries, how it is rendered, the name it is
/// held under and the Region the call is made in.
struct ImportRow {
    case: &'static str,
    /// The key's modulus length in bits.
    bits: usize,
    /// What makes this row's modulus its own.
    seed: u8,
    exponent: &'static [u8],
    rendering: Rendering,
    key_pair_name: &'static str,
    /// The Region of the call's credential scope, or `None` for a request that
    /// carries none.
    region: Option<&'static str>,
}

const IMPORT_ROWS: &[ImportRow] = &[
    ImportRow {
        case: "the length most tools write, exponent 65537, the body alone, no credential scope",
        bits: 2048,
        seed: 7,
        exponent: EXPONENT_65537,
        rendering: Rendering::Body,
        key_pair_name: "kp-imported-2048",
        region: None,
    },
    ImportRow {
        case: "one byte of modulus longer, exponent 65537, a whole OpenSSH line, us-west-2",
        bits: 2056,
        seed: 19,
        exponent: EXPONENT_65537,
        rendering: Rendering::OpensshLine,
        key_pair_name: "kp_imported_2056",
        region: Some("us-west-2"),
    },
    ImportRow {
        case: "a 3072-bit key, exponent 3, an OpenSSH line with a comment, eu-central-1",
        bits: 3072,
        seed: 43,
        exponent: EXPONENT_3,
        rendering: Rendering::OpensshLineWithComment,
        key_pair_name: "K9",
        region: Some("eu-central-1"),
    },
    ImportRow {
        case: "a 4096-bit key, exponent 65537, the body with whitespace, ap-southeast-1",
        bits: 4096,
        seed: 61,
        exponent: EXPONENT_65537,
        rendering: Rendering::PaddedBody,
        key_pair_name: "sim-LS-kp-imported-4096",
        region: Some("ap-southeast-1"),
    },
    ImportRow {
        case: "a 2048-bit key with exponent 3, a `.pub` file's line, ap-northeast-1",
        bits: 2048,
        seed: 97,
        exponent: EXPONENT_3,
        rendering: Rendering::OpensshLineWithNewline,
        key_pair_name: "kp2048e3",
        region: Some("ap-northeast-1"),
    },
];

impl ImportRow {
    /// This row's key as the `publicKeyBase64` value it submits.
    fn submitted(&self) -> String {
        self.rendering
            .value(&rsa_blob(&rsa_modulus(self.bits, self.seed), self.exponent))
    }

    /// The fingerprint the account must publish for this row's key: the MD5 of
    /// its DER public half, in colon-separated hex.
    fn expected_fingerprint(&self) -> String {
        imported_fingerprint(&rsa_subject_public_key_info(
            &rsa_modulus(self.bits, self.seed),
            self.exponent,
        ))
    }
}

/// Import `public_key` under `name` in `region`, answering the status and parsed
/// body.
async fn import(
    emulator: &Emulator,
    region: Option<&str>,
    name: &str,
    public_key: &str,
) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "ImportKeyPair",
            json!({"keyPairName": name, "publicKeyBase64": public_key}),
        )
        .await
}

/// The `fingerprint` `GetKeyPair` reports for `name`.
async fn read_fingerprint(
    emulator: &Emulator,
    case: &str,
    region: Option<&str>,
    name: &str,
) -> String {
    let (status, body) = emulator
        .call_in(region, "GetKeyPair", json!({"keyPairName": name}))
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected the imported pair {name} to be read back, got {status} {body:?}"
    );
    body["keyPair"]["fingerprint"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a fingerprint, got {body:?}"))
        .to_string()
}

/// The `fingerprint` `GetKeyPairs` reports for `name`, walking every page.
async fn listed_fingerprint(
    emulator: &Emulator,
    case: &str,
    region: Option<&str>,
    name: &str,
) -> Option<String> {
    let mut token: Option<String> = None;
    loop {
        let request = match &token {
            Some(token) => json!({"pageToken": token}),
            None => json!({}),
        };
        let (status, body) = emulator.call_in(region, "GetKeyPairs", request).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the listing to be served, got {status} {body:?}"
        );
        for pair in body["keyPairs"].as_array().cloned().unwrap_or_default() {
            if pair["name"].as_str() == Some(name) {
                return pair["fingerprint"].as_str().map(str::to_string);
            }
        }
        match body["nextPageToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return None,
        }
    }
}

/// RULE: an imported key pair is published with the MD5 digest of the key's DER
/// public half, as sixteen colon-separated lowercase hex octets — by the single
/// read and by the listing alike, whichever rendering the value carried, whatever
/// the key's modulus length and public exponent are.
#[tokio::test]
async fn an_imported_key_pair_publishes_the_md5_of_its_der_public_key() {
    for row in IMPORT_ROWS {
        let case = row.case;
        // One account per row, so the reads below are about this import alone.
        let emulator = Emulator::new();

        let (status, body) = import(&emulator, row.region, row.key_pair_name, &row.submitted()).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the import to be served, got {status} {body:?}"
        );

        let expected = row.expected_fingerprint();
        assert!(
            is_md5_colon_hex(&expected),
            "case {case}: the expected value must be {MD5_DIGEST_BYTES} colon-separated hex \
             octets, got {expected:?}"
        );

        let reported = read_fingerprint(&emulator, case, row.region, row.key_pair_name).await;
        assert!(
            is_md5_colon_hex(&reported),
            "case {case}: expected {MD5_DIGEST_BYTES} colon-separated hex octets, got \
             {reported:?}"
        );
        assert_eq!(
            reported, expected,
            "case {case}: expected the MD5 of the imported key's DER public half, got \
             {reported:?}"
        );

        let listed = listed_fingerprint(&emulator, case, row.region, row.key_pair_name).await;
        assert_eq!(
            listed.as_deref(),
            Some(expected.as_str()),
            "case {case}: expected the listing to report the same fingerprint, got {listed:?}"
        );
    }
}

/// RULE: the published fingerprint is the KEY's — taken over the key material and
/// nothing else — so one key imported twice, in two renderings, under two names
/// and from two Regions publishes one value, and two different keys publish two.
#[tokio::test]
async fn the_published_fingerprint_is_the_imported_keys_alone() {
    let emulator = Emulator::new();
    let mut fingerprints: BTreeSet<String> = BTreeSet::new();

    for row in IMPORT_ROWS {
        let case = row.case;
        let expected = row.expected_fingerprint();

        // The row's own rendering, in its own Region.
        let (status, body) = import(&emulator, row.region, row.key_pair_name, &row.submitted()).await;
        assert_eq!(
            status, 200,
            "case {case}: expected the import to be served, got {status} {body:?}"
        );

        // The SAME key, rendered as the whole OpenSSH line a `.pub` file holds,
        // under another name and imported from another Region's endpoint.
        let twin = format!("{}-twin", row.key_pair_name);
        let twin_value = Rendering::OpensshLineWithComment
            .value(&rsa_blob(&rsa_modulus(row.bits, row.seed), row.exponent));
        let (twin_status, twin_body) = import(&emulator, Some("eu-west-3"), &twin, &twin_value).await;
        assert_eq!(
            twin_status, 200,
            "case {case}: expected the same key under another name to be served, got \
             {twin_status} {twin_body:?}"
        );

        let first = read_fingerprint(&emulator, case, row.region, row.key_pair_name).await;
        let second = read_fingerprint(&emulator, case, Some("eu-west-3"), &twin).await;
        assert_eq!(
            first, expected,
            "case {case}: expected the MD5 of the key's DER public half, got {first:?}"
        );
        assert_eq!(
            second, first,
            "case {case}: expected one key to publish one fingerprint however it was rendered, \
             named and imported, got {second:?}"
        );
        fingerprints.insert(first);
    }

    assert_eq!(
        fingerprints.len(),
        IMPORT_ROWS.len(),
        "expected each row's own key to publish its own fingerprint, got {fingerprints:?} for {} \
         rows",
        IMPORT_ROWS.len()
    );
}

/// RULE: the rule is the key pair's PROVENANCE and not the suite's key material,
/// so a real `ssh-rsa` public key this service minted itself — reported by
/// `CreateKeyPair` as the key's base64 — is published, once IMPORTED, with the
/// MD5 of that key's DER public half too.
#[tokio::test]
async fn a_minted_key_imported_back_publishes_the_imported_rule() {
    const REGION: Option<&str> = Some("us-east-1");
    let case = "a key this service minted, imported back";
    let emulator = Emulator::new();

    let (status, created) = emulator
        .call_in(REGION, "CreateKeyPair", json!({"keyPairName": "kp-minted"}))
        .await;
    assert_eq!(
        status, 200,
        "case {case}: the source key pair must be created, got {status} {created:?}"
    );
    let reported = created["publicKeyBase64"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected publicKeyBase64, got {created:?}"));

    // The key is read back with the crate that implements the OpenSSH formats,
    // under the algorithm label a consumer puts in front of the reported base64,
    // so the DER below is built from the key the value really carries.
    let key = ::ssh_key::PublicKey::from_openssh(&format!("{SSH_RSA} {reported}"))
        .unwrap_or_else(|error| panic!("case {case}: expected an SSH public key: {error}"));
    let rsa = key
        .key_data()
        .rsa()
        .unwrap_or_else(|| panic!("case {case}: expected an RSA public key, got {reported:?}"));
    let expected = imported_fingerprint(&rsa_subject_public_key_info(
        rsa.n()
            .as_positive_bytes()
            .unwrap_or_else(|| panic!("case {case}: expected a positive modulus")),
        rsa.e()
            .as_positive_bytes()
            .unwrap_or_else(|| panic!("case {case}: expected a positive exponent")),
    ));

    let (import_status, imported) =
        import(&emulator, REGION, "kp-minted-imported", reported).await;
    assert_eq!(
        import_status, 200,
        "case {case}: expected the reported key to import as it stands, got {import_status} \
         {imported:?}"
    );
    let reported_fingerprint =
        read_fingerprint(&emulator, case, REGION, "kp-minted-imported").await;
    assert!(
        is_md5_colon_hex(&reported_fingerprint),
        "case {case}: expected {MD5_DIGEST_BYTES} colon-separated hex octets, got \
         {reported_fingerprint:?}"
    );
    assert_eq!(
        reported_fingerprint, expected,
        "case {case}: expected the MD5 of the imported key's DER public half, got \
         {reported_fingerprint:?}"
    );
}
