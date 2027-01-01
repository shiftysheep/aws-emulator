// SPDX-License-Identifier: CC0-1.0

//! The base64 DER form an `ImportKeyPair` takes, and the LENGTH the material is capped at —
//! driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=ImportKeyPair`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! Two rules, one parameter:
//!
//! RULE 1 — "Imports the public key from an RSA or ED25519 key pair that you created using a
//! third-party tool" (`ImportKeyPair`), and the import requirements it points a caller at name
//! the base64-encoded DER `SubjectPublicKeyInfo` beside the two OpenSSH forms: for an RSA key —
//! the structure `openssl rsa -pubout -outform DER` writes, which is what most crypto libraries
//! export — that material IMPORTS, and the pair reports the same `KeyFingerprint` as the same
//! key imported in the OpenSSH line form, the MD5 digest of that very DER. A key of any OTHER
//! algorithm in that form is refused `InvalidKey.Format` with the sentence that names the form
//! EC2 does read for it, which is what keeps the OpenSSH-only rule for everything but RSA.
//!
//! RULE 2 — the material is capped at 2048 characters ONCE BASE64 ENCODED, which is the form
//! this `Blob` parameter travels in. Material at the cap imports; material past it is refused
//! `InvalidParameterValue` with the sentence naming the parameter and the limit, and leaves no
//! key pair behind — a following `DescribeKeyPairs` for that name answers
//! `InvalidKeyPair.NotFound`.
//!
//! The rows span what each rule generalises over: the algorithm (RSA and ED25519), the modulus
//! length (the published bounds and one below them), how the base64 is laid out (one line and
//! wrapped at a column), and where the material sits relative to the cap (under it, exactly at
//! it, and one encoded group past it). The keys are built here from their own components, so
//! the fingerprint each row expects is computed from the standard rather than from the
//! handler's own encoder — the sibling suite [`super::import_key_pair`] is where those builders
//! live.

use ::base64::Engine as _;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::import_key_pair::{
    ed25519_blob, ed25519_public_bytes, expected_rsa_fingerprint, import_params, openssh_line,
    rsa_blob, rsa_modulus, rsa_subject_public_key_info, RSA_PUBLIC_EXPONENT,
};
use super::wire::param;

/// The Region every call here is signed for: a key pair carries no Region member, so the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// The code EC2 answers for material it cannot read as a key, and the one sentence it words
/// that class with. Spelled out here rather than read from the service's own constants: a suite
/// importing those would pass by agreeing with itself.
const INVALID_KEY_FORMAT: &str = "InvalidKey.Format";
const UNREADABLE_PUBLIC_KEY: &str = "Key is not in valid OpenSSH public key format";

/// The class material past the published length cap falls in, and the whole sentence EC2
/// states for it — fixed text naming the parameter and the limit.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const MATERIAL_TOO_LONG: &str =
    "Value for parameter PublicKeyMaterial is invalid. Length exceeds maximum of 2048.";

/// The cap itself, in base64 characters of the encoded material.
const MAX_ENCODED_CHARS: usize = 2048;

/// The code `DescribeKeyPairs` answers for a name the account holds no key pair under.
const KEY_PAIR_NOT_FOUND: &str = "InvalidKeyPair.NotFound";

/// The DER prefix of an Ed25519 `SubjectPublicKeyInfo`: the SEQUENCE, the `id-Ed25519`
/// algorithm identifier (1.3.101.112, RFC 8410 §3) with no parameters, and the BIT STRING
/// header its 32 raw key bytes follow.
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// The emulator the tests drive.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One import, as its HTTP status and XML body.
async fn import(router: &MultiServiceRouter, key_name: &str, material: &str) -> (u16, String) {
    call(
        router,
        REGION,
        "ImportKeyPair",
        &import_params(key_name, material, &[]),
    )
    .await
}

/// The base64 text of `der`, the material an import carries the DER form in.
fn base64_text(der: &[u8]) -> String {
    ::base64::engine::general_purpose::STANDARD.encode(der)
}

/// The same text wrapped at `columns` characters, as a tool that armours its base64 writes it.
fn wrapped(text: &str, columns: usize) -> String {
    text.as_bytes()
        .chunks(columns)
        .map(|chunk| String::from_utf8_lossy(chunk).to_string())
        .collect::<Vec<String>>()
        .join("\n")
}

/// The DER `SubjectPublicKeyInfo` of the RSA key of `bits` bits that `seed` names.
fn rsa_der(bits: usize, seed: u8) -> Vec<u8> {
    rsa_subject_public_key_info(&rsa_modulus(bits, seed), &RSA_PUBLIC_EXPONENT)
}

/// RULE 1: an RSA public key in base64 DER imports, and reports the fingerprint of that DER —
/// the same fingerprint the same key imported as an OpenSSH line reports.
#[tokio::test]
async fn an_rsa_public_key_imports_in_its_base64_der_form() {
    let router = emulator();

    /// One row: the material's layout, the key's length and seed, and the name it imports
    /// under.
    struct Row {
        case: &'static str,
        key_name: &'static str,
        bits: usize,
        seed: u8,
        wrap: Option<usize>,
    }
    let rows = [
        Row {
            case: "a 2048-bit key in one line of base64 DER",
            key_name: "der-rsa-2048",
            bits: 2048,
            seed: 11,
            wrap: None,
        },
        Row {
            case: "the shortest published length",
            key_name: "der-rsa-1024",
            bits: 1024,
            seed: 12,
            wrap: None,
        },
        Row {
            case: "the longest published length",
            key_name: "der-rsa-4096",
            bits: 4096,
            seed: 13,
            wrap: None,
        },
        Row {
            case: "base64 DER wrapped at a column, as a tool that armours it writes",
            key_name: "der-rsa-wrapped",
            bits: 2048,
            seed: 14,
            wrap: Some(64),
        },
    ];

    for row in rows {
        let Row {
            case,
            key_name,
            bits,
            seed,
            wrap,
        } = row;
        let text = base64_text(&rsa_der(bits, seed));
        let material = match wrap {
            Some(columns) => wrapped(&text, columns),
            None => text,
        };
        let (status, body) = import(&router, key_name, &material).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the DER form must import, got {status} with body {body}"
        );
        assert_eq!(
            element(&body, "keyFingerprint").as_deref(),
            Some(expected_rsa_fingerprint(bits, seed).as_str()),
            "case {case:?}: expected the MD5 of the key's own DER, got {body}"
        );
        assert_eq!(
            element(&body, "keyName").as_deref(),
            Some(key_name),
            "case {case:?}: the import reports the name it was given, got {body}"
        );
    }

    // The two forms of ONE key are one key pair: the DER import and the OpenSSH line import
    // of the same components report the same fingerprint, so the form the material arrived in
    // decides nothing about what was stored.
    let (bits, seed) = (2048, 21);
    let der = import(&router, "two-forms-der", &base64_text(&rsa_der(bits, seed))).await;
    let line = import(
        &router,
        "two-forms-line",
        &openssh_line("ssh-rsa", &rsa_blob(bits, seed), "fixture@example.com"),
    )
    .await;
    assert_eq!(
        (der.0, line.0),
        (200, 200),
        "case 'one key in two forms': both forms must import, got {der:?} and {line:?}"
    );
    assert_eq!(
        element(&der.1, "keyFingerprint"),
        element(&line.1, "keyFingerprint"),
        "case 'one key in two forms': expected one fingerprint, got {:?} and {:?}",
        element(&der.1, "keyFingerprint"),
        element(&line.1, "keyFingerprint")
    );
}

/// RULE 1, the other half: the DER form carries an RSA key and nothing else — a key of another
/// algorithm in it, and an RSA key outside the published lengths, are refused as material EC2
/// cannot read, while the same ED25519 key in the OpenSSH line form imports.
#[tokio::test]
async fn only_an_rsa_key_of_a_published_length_is_read_in_the_der_form() {
    let router = emulator();

    let mut ed25519_der = ED25519_SPKI_PREFIX.to_vec();
    ed25519_der.extend_from_slice(&ed25519_public_bytes(31));

    // (case, the key pair's name, the material)
    let refused: [(&str, &str, String); 3] = [
        (
            "an ED25519 key in the DER form",
            "der-ed25519",
            base64_text(&ed25519_der),
        ),
        (
            "an RSA key below the shortest published length",
            "der-rsa-512",
            base64_text(&rsa_der(512, 32)),
        ),
        (
            "base64 that decodes to no key structure at all",
            "der-not-a-key",
            base64_text(&[0u8; 64]),
        ),
    ];
    for (case, key_name, material) in refused {
        let (status, body) = import(&router, key_name, &material).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_KEY_FORMAT),
            "case {case:?}: expected 400 {INVALID_KEY_FORMAT}, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            UNREADABLE_PUBLIC_KEY,
            "case {case:?}: expected the one sentence EC2 words this class with, got {:?}",
            error_message(&body)
        );
    }

    // The contrast: that same ED25519 key in the form its algorithm IS read in.
    let line = openssh_line("ssh-ed25519", &ed25519_blob(31), "fixture@example.com");
    let (status, body) = import(&router, "line-ed25519", &line).await;
    assert_eq!(
        status, 200,
        "case 'the same ED25519 key as an OpenSSH line': must import, got {status} with {body}"
    );
}

/// RULE 2: the material is capped at [`MAX_ENCODED_CHARS`] characters once encoded — material
/// at the cap imports, material one encoded group past it is refused and leaves nothing behind.
#[tokio::test]
async fn the_material_is_capped_at_its_encoded_length() {
    let router = emulator();
    // Every row carries the SAME key, padded in its comment to the length the row is about:
    // "the material" an import takes is the whole public key line, comment and all, so the
    // length under test is the material's and not the key's.
    let key = openssh_line("ssh-rsa", &rsa_blob(2048, 41), "fixture");
    let padded = |characters: usize| -> String {
        let padding = characters
            .checked_sub(key.len())
            .expect("the padded rows are longer than the key line itself");
        // The padding extends the line's own COMMENT rather than adding a word to it, so every
        // row carries one key with one comment and differs in nothing but its length.
        format!("{key}{}", "p".repeat(padding))
    };
    // base64 carries four characters per three bytes, so the material at the cap is the longest
    // one whose encoding is exactly the cap, and the next encoded group past it is one byte
    // further on.
    let at_the_cap = MAX_ENCODED_CHARS / 4 * 3;

    // (case, the key pair's name, the material, whether it imports)
    let rows: [(&str, &str, String, bool); 4] = [
        (
            "material well under the cap",
            "length-under",
            key.clone(),
            true,
        ),
        (
            "material whose encoding is exactly the cap",
            "length-at-the-cap",
            padded(at_the_cap),
            true,
        ),
        (
            "material one byte past the cap, which encodes one group longer",
            "length-past-the-cap",
            padded(at_the_cap + 1),
            false,
        ),
        (
            "material far past the cap",
            "length-far-past-the-cap",
            padded(at_the_cap * 2),
            false,
        ),
    ];

    for (case, key_name, material, imports) in rows {
        let encoded = ::base64::engine::general_purpose::STANDARD
            .encode(&material)
            .len();
        assert_eq!(
            encoded <= MAX_ENCODED_CHARS,
            imports,
            "case {case:?}: the row must sit on the side of the cap it claims, got {encoded} \
             encoded characters"
        );
        let (status, body) = import(&router, key_name, &material).await;
        if imports {
            assert_eq!(
                status, 200,
                "case {case:?}: material at or under the cap must import, got {status} with \
                 body {body}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_PARAMETER_VALUE),
            "case {case:?}: expected 400 {INVALID_PARAMETER_VALUE}, got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            MATERIAL_TOO_LONG,
            "case {case:?}: expected the whole sentence, got {:?}",
            error_message(&body)
        );
        // And nothing was stored for it: the name the refused import named holds no key pair.
        let (status, described) = call(
            &router,
            REGION,
            "DescribeKeyPairs",
            &[param("KeyName.1", key_name)],
        )
        .await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, KEY_PAIR_NOT_FOUND),
            "case {case:?}: a refused import must leave no key pair behind, got {status} with \
             body {described}"
        );
    }
}
