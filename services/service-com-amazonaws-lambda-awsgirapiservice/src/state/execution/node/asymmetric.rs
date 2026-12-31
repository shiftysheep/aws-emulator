// SPDX-License-Identifier: CC0-1.0

//! The ASYMMETRIC key pairs a run's `crypto` module generates, and the signatures it produces
//! and checks with them.
//!
//! A managed `nodejs*` runtime is a stock Node build, so `node:crypto` generates a key pair and
//! signs and verifies with it — which is what a handler doing token signing, token verification
//! or key generation stands on. None of that arithmetic is written here: a pair is drawn, a
//! signature produced and a signature checked by the cryptographic library this emulator
//! already links ([`::aws_lc_rs`]), exactly as the services that hold asymmetric keys do. This
//! module is the seam the engine reaches it through — a key as the PEM text the node interface
//! hands a caller, a message and a signature as hex — and nothing of the host is read for it.
//!
//! The scheme a call runs under is read from the KEY, not from anything the guest said: the
//! library is asked to parse the private or public half as each kind of key pair in turn, and
//! the one that parses decides the algorithm. So a key a handler generated here and one it
//! carried in its deployment package are signed with the same way.

use ::aws_lc_rs::encoding::AsDer;
use ::aws_lc_rs::signature::KeyPair as _;
use ::base64::Engine as _;

/// How long one line of a PEM document's body is, which is what PEM states.
const PEM_LINE: usize = 64;

/// The largest message one call of this seam may sign or verify.
///
/// The bytes are materialised in HOST memory, outside the engine's own allocation ceiling, so
/// the length is bounded here. It is the same ceiling one cipher call carries, because it
/// bounds the same thing: how much of this process a run can take by asking for a computation
/// over what it handed over.
const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;

/// The curves a key pair may be generated on, by every name the node interface accepts for
/// each: the OpenSSL name a `namedCurve` option states and the name the curve is published
/// under.
const CURVES: &[(&str, Curve)] = &[
    ("prime256v1", Curve::P256),
    ("p-256", Curve::P256),
    ("secp256r1", Curve::P256),
    ("secp384r1", Curve::P384),
    ("p-384", Curve::P384),
    ("secp521r1", Curve::P521),
    ("p-521", Curve::P521),
];

/// One curve an elliptic-curve pair is generated on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curve {
    /// NIST P-256, whose signatures are made over a SHA-256 digest.
    P256,
    /// NIST P-384, over SHA-384.
    P384,
    /// NIST P-521, over SHA-512.
    P521,
}

impl Curve {
    /// The signing algorithm of this curve, which pairs it with the digest its signatures are
    /// made over.
    fn signing(self) -> &'static ::aws_lc_rs::signature::EcdsaSigningAlgorithm {
        match self {
            Self::P256 => &::aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            Self::P384 => &::aws_lc_rs::signature::ECDSA_P384_SHA384_ASN1_SIGNING,
            Self::P521 => &::aws_lc_rs::signature::ECDSA_P521_SHA512_ASN1_SIGNING,
        }
    }

    /// The verification algorithm of the same pairing.
    fn verifying(self) -> &'static dyn ::aws_lc_rs::signature::VerificationAlgorithm {
        match self {
            Self::P256 => &::aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1,
            Self::P384 => &::aws_lc_rs::signature::ECDSA_P384_SHA384_ASN1,
            Self::P521 => &::aws_lc_rs::signature::ECDSA_P521_SHA512_ASN1,
        }
    }

    /// The name the node interface publishes this curve under, which is what a key object of a
    /// pair on it reports as its `asymmetricKeyDetails.namedCurve`.
    fn named(self) -> &'static str {
        match self {
            Self::P256 => "prime256v1",
            Self::P384 => "secp384r1",
            Self::P521 => "secp521r1",
        }
    }
}

/// The modulus sizes an RSA pair may be generated with, by the bits a `modulusLength` states.
///
/// Source: the sizes `aws_lc_rs::rsa::KeySize` names, which are the sizes the library draws a
/// pair of.
fn rsa_size(bits: u64) -> Option<::aws_lc_rs::rsa::KeySize> {
    match bits {
        2048 => Some(::aws_lc_rs::rsa::KeySize::Rsa2048),
        3072 => Some(::aws_lc_rs::rsa::KeySize::Rsa3072),
        4096 => Some(::aws_lc_rs::rsa::KeySize::Rsa4096),
        8192 => Some(::aws_lc_rs::rsa::KeySize::Rsa8192),
        _ => None,
    }
}

/// `der` as the PEM document `label` names it, which is the text form the node interface hands
/// a caller a key in.
fn pem(label: &str, der: &[u8]) -> String {
    let body = ::base64::engine::general_purpose::STANDARD.encode(der);
    let mut written = format!("-----BEGIN {label}-----\n");
    let mut at = 0;
    while at < body.len() {
        let end = (at + PEM_LINE).min(body.len());
        written.push_str(&body[at..end]);
        written.push('\n');
        at = end;
    }
    written.push_str(&format!("-----END {label}-----\n"));
    written
}

/// The DER a PEM document carries, or `None` for text that is no such document.
fn der_of_pem(text: &str) -> Option<Vec<u8>> {
    let begun = text.find("-----BEGIN")?;
    let opened = text[begun..].find('\n')? + begun + 1;
    let closed = text[opened..].find("-----END")? + opened;
    let body: String = text[opened..closed]
        .chars()
        .filter(|held| !held.is_whitespace())
        .collect();
    ::base64::engine::general_purpose::STANDARD.decode(body).ok()
}

/// The DER of a key the guest handed over, whether it wrote it as PEM text or as the hex of
/// the DER itself.
fn key_der(written: &str) -> Option<Vec<u8>> {
    if written.contains("-----BEGIN") {
        return der_of_pem(written);
    }
    ::hex::decode(written.trim()).ok()
}

/// WHICH kind of key pair a private half is, read by asking the library to parse it as each.
enum PrivateKey {
    /// An Ed25519 pair, whose signature is made over the message itself (RFC 8032).
    Ed25519(Box<::aws_lc_rs::signature::Ed25519KeyPair>),
    /// An elliptic-curve pair on one of the curves above.
    Ecdsa(Box<::aws_lc_rs::signature::EcdsaKeyPair>, Curve),
    /// An RSA pair, whose signature is made with the padding the call names.
    Rsa(Box<::aws_lc_rs::signature::RsaKeyPair>),
}

impl PrivateKey {
    /// The pair `pkcs8` holds, or `None` for bytes that are no private key of a pair this
    /// seam signs with.
    fn parsed(pkcs8: &[u8]) -> Option<Self> {
        if let Ok(pair) = ::aws_lc_rs::signature::Ed25519KeyPair::from_pkcs8(pkcs8) {
            return Some(Self::Ed25519(Box::new(pair)));
        }
        for (_, curve) in CURVES {
            if let Ok(pair) =
                ::aws_lc_rs::signature::EcdsaKeyPair::from_pkcs8(curve.signing(), pkcs8)
            {
                return Some(Self::Ecdsa(Box::new(pair), *curve));
            }
        }
        ::aws_lc_rs::signature::RsaKeyPair::from_pkcs8(pkcs8)
            .ok()
            .map(|pair| Self::Rsa(Box::new(pair)))
    }

    /// The name the node interface publishes this kind of pair under, which is what a key
    /// object of it reports as its `asymmetricKeyType`.
    fn named(&self) -> &'static str {
        match self {
            Self::Ed25519(_) => "ed25519",
            Self::Ecdsa(_, _) => "ec",
            Self::Rsa(_) => "rsa",
        }
    }
}

/// The RSA padding and digest a signature is made with, by the digest the call named.
///
/// A call naming `pss` is made with the probabilistic padding and one naming nothing with
/// PKCS#1 v1.5, which is the padding `crypto.sign` uses when the call states none.
fn rsa_encoding(
    digest: &str,
    probabilistic: bool,
) -> Option<&'static dyn ::aws_lc_rs::signature::RsaEncoding> {
    use ::aws_lc_rs::signature::{
        RSA_PKCS1_SHA256, RSA_PKCS1_SHA384, RSA_PKCS1_SHA512, RSA_PSS_SHA256, RSA_PSS_SHA384,
        RSA_PSS_SHA512,
    };

    Some(match (digest, probabilistic) {
        ("sha256", false) => &RSA_PKCS1_SHA256,
        ("sha384", false) => &RSA_PKCS1_SHA384,
        ("sha512", false) => &RSA_PKCS1_SHA512,
        ("sha256", true) => &RSA_PSS_SHA256,
        ("sha384", true) => &RSA_PSS_SHA384,
        ("sha512", true) => &RSA_PSS_SHA512,
        _ => return None,
    })
}

/// The RSA verification algorithm of the same pairing.
fn rsa_verifying(
    digest: &str,
    probabilistic: bool,
) -> Option<&'static dyn ::aws_lc_rs::signature::VerificationAlgorithm> {
    use ::aws_lc_rs::signature::{
        RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_2048_8192_SHA384, RSA_PKCS1_2048_8192_SHA512,
        RSA_PSS_2048_8192_SHA256, RSA_PSS_2048_8192_SHA384, RSA_PSS_2048_8192_SHA512,
    };

    Some(match (digest, probabilistic) {
        ("sha256", false) => &RSA_PKCS1_2048_8192_SHA256,
        ("sha384", false) => &RSA_PKCS1_2048_8192_SHA384,
        ("sha512", false) => &RSA_PKCS1_2048_8192_SHA512,
        ("sha256", true) => &RSA_PSS_2048_8192_SHA256,
        ("sha384", true) => &RSA_PSS_2048_8192_SHA384,
        ("sha512", true) => &RSA_PSS_2048_8192_SHA512,
        _ => return None,
    })
}

/// Generate ONE key pair of the kind `kind` names, with `parameters` as the options document
/// the call carried.
///
/// The answer is the document the `crypto` module builds its key objects from: the two halves
/// as PEM text — the private as a PKCS#8 `PrivateKeyInfo`, the public as an X.509
/// `SubjectPublicKeyInfo`, which are the encodings the node interface names `pkcs8` and `spki`
/// — with the hex of the same DER beside each and what the pair reports about itself. A kind
/// this seam draws no pair of, or a parameter it cannot draw one for, is answered by the
/// reason rather than by a pair.
#[must_use]
pub(super) fn generate_key_pair(kind: &str, parameters: &str) -> String {
    let options: ::serde_json::Value =
        ::serde_json::from_str(parameters).unwrap_or(::serde_json::Value::Null);
    let refused = |detail: &str| ::serde_json::json!({ "error": detail }).to_string();
    match kind.to_ascii_lowercase().as_str() {
        "ed25519" => {
            let Ok(pair) = ::aws_lc_rs::signature::Ed25519KeyPair::generate() else {
                return refused("the key pair could not be generated");
            };
            let (Ok(private), Ok(public)) = (pair.to_pkcs8v1(), pair.public_key().as_der())
            else {
                return refused("the key pair could not be encoded");
            };
            answered("ed25519", private.as_ref(), public.as_ref(), None, None)
        }
        "ec" => {
            let named = options
                .get("namedCurve")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let Some((_, curve)) = CURVES.iter().find(|(name, _)| *name == named) else {
                return refused(&format!("{named} is not a curve this runtime generates a key pair on"));
            };
            let Ok(pair) = ::aws_lc_rs::signature::EcdsaKeyPair::generate(curve.signing()) else {
                return refused("the key pair could not be generated");
            };
            let (Ok(private), Ok(public)) = (pair.to_pkcs8v1(), pair.public_key().as_der())
            else {
                return refused("the key pair could not be encoded");
            };
            answered(
                "ec",
                private.as_ref(),
                public.as_ref(),
                Some(curve.named()),
                None,
            )
        }
        "rsa" | "rsa-pss" => {
            let bits = options
                .get("modulusLength")
                .and_then(::serde_json::Value::as_u64)
                .unwrap_or(2048);
            let Some(size) = rsa_size(bits) else {
                return refused(&format!(
                    "{bits} is not a modulus length this runtime generates a key pair of"
                ));
            };
            let Ok(key) = ::aws_lc_rs::rsa::PrivateDecryptingKey::generate(size) else {
                return refused("the key pair could not be generated");
            };
            let (Ok(private), Ok(public)) = (key.as_der(), key.public_key().as_der()) else {
                return refused("the key pair could not be encoded");
            };
            answered(
                "rsa",
                private.as_ref(),
                public.as_ref(),
                None,
                Some(bits),
            )
        }
        other => refused(&format!(
            "{other} is not a key type this runtime generates a key pair of"
        )),
    }
}

/// One generated pair, as the document the guest reads it from.
fn answered(
    kind: &str,
    private: &[u8],
    public: &[u8],
    curve: Option<&str>,
    modulus: Option<u64>,
) -> String {
    ::serde_json::json!({
        "type": kind,
        "privatePem": pem("PRIVATE KEY", private),
        "publicPem": pem("PUBLIC KEY", public),
        "privateDer": ::hex::encode(private),
        "publicDer": ::hex::encode(public),
        "namedCurve": curve,
        "modulusLength": modulus,
    })
    .to_string()
}

/// What a key the handler BROUGHT reports about itself, for a half it did not generate here:
/// which kind of pair it belongs to, which half of one it is, and — for a PRIVATE half — its
/// public half, which the library computes from the private key, so the public half a caller
/// derives is the public half of that key.
///
/// A kind whose public half this seam does not encode reports the kind alone; bytes that are no
/// key of a pair this seam signs or verifies with report the reason.
#[must_use]
pub(super) fn private_key_details(key: &str) -> String {
    let Some(der) = key_der(key) else {
        return ::serde_json::json!({ "error": "the key is not a PEM document" }).to_string();
    };
    if let Some(pair) = PrivateKey::parsed(&der) {
        let (public, curve) = match &pair {
            PrivateKey::Ed25519(held) => (held.public_key().as_der().ok(), None),
            PrivateKey::Ecdsa(held, curve) => {
                (held.public_key().as_der().ok(), Some(curve.named()))
            }
            // The RSA pair's own public half is not published in this encoding by the library,
            // so the kind is reported without one rather than with bytes of another structure.
            PrivateKey::Rsa(_) => (None, None),
        };
        return ::serde_json::json!({
            "type": pair.named(),
            "half": "private",
            "namedCurve": curve,
            // The private half's own DER, which is what the key was read from: a caller
            // exporting an imported key in that encoding reads back the bytes it handed over.
            "privateDer": ::hex::encode(&der),
            "privatePem": pem("PRIVATE KEY", &der),
            "publicPem": public.as_ref().map(|held| pem("PUBLIC KEY", held.as_ref())),
            "publicDer": public.as_ref().map(|held| ::hex::encode(held.as_ref())),
        })
        .to_string();
    }
    // A PUBLIC half names its own algorithm in the structure it is written in, so the
    // algorithm the library parses it under is the pair's own.
    if let Some((named, curve)) = public_key_kind(&der) {
        return ::serde_json::json!({
            "type": named,
            "half": "public",
            "namedCurve": curve,
            "publicPem": pem("PUBLIC KEY", &der),
            "publicDer": ::hex::encode(&der),
        })
        .to_string();
    }
    ::serde_json::json!({
        "error": "the key is not a key of a pair this runtime signs with"
    })
    .to_string()
}

/// WHICH kind of pair the public half `spki` belongs to, and the curve it is on where it is on
/// one: the algorithm the library parses the structure under, since a public half carries its
/// own algorithm identifier.
fn public_key_kind(spki: &[u8]) -> Option<(&'static str, Option<&'static str>)> {
    if ::aws_lc_rs::signature::ParsedPublicKey::new(&::aws_lc_rs::signature::ED25519, spki).is_ok()
    {
        return Some(("ed25519", None));
    }
    for (_, curve) in CURVES {
        if ::aws_lc_rs::signature::ParsedPublicKey::new(curve.verifying(), spki).is_ok() {
            return Some(("ec", Some(curve.named())));
        }
    }
    ::aws_lc_rs::signature::ParsedPublicKey::new(
        &::aws_lc_rs::signature::RSA_PKCS1_2048_8192_SHA256,
        spki,
    )
    .is_ok()
    .then_some(("rsa", None))
}

/// SIGN `message` under `key` with `digest`, and answer the hex of the signature.
///
/// `digest` is the hash the signature is made over, empty for a scheme that hashes the message
/// within itself (Ed25519); `probabilistic` asks for the RSA probabilistic padding rather than
/// PKCS#1 v1.5. `None` is a call the library would not perform: a key that is no private key,
/// a digest no scheme of that key names, or a message past the ceiling.
#[must_use]
pub(super) fn sign(key: &str, digest: &str, message: &str, probabilistic: bool) -> Option<String> {
    let der = key_der(key)?;
    let payload = ::hex::decode(message).ok()?;
    if payload.len() > MAX_MESSAGE_BYTES {
        return None;
    }
    let random = ::aws_lc_rs::rand::SystemRandom::new();
    match PrivateKey::parsed(&der)? {
        // "Ed25519 ... hashes the message within the signature scheme itself": what is signed
        // is the message, so a digest named beside it is not the thing signed.
        PrivateKey::Ed25519(pair) => Some(::hex::encode(pair.sign(&payload).as_ref())),
        // An elliptic-curve signature is made over the digest its curve is paired with, which
        // the library applies to the message itself.
        PrivateKey::Ecdsa(pair, _curve) => Some(::hex::encode(
            pair.sign(&random, &payload).ok()?.as_ref(),
        )),
        PrivateKey::Rsa(pair) => {
            let encoding = rsa_encoding(&digest.to_ascii_lowercase(), probabilistic)?;
            let mut signature = vec![0u8; pair.public_modulus_len()];
            pair.sign(encoding, &random, &payload, &mut signature).ok()?;
            Some(::hex::encode(signature))
        }
    }
}

/// VERIFY `signature` over `message` under the PUBLIC half `key`, and answer whether it is the
/// signature of that message under that key.
///
/// A signature of another message, under another key, with another algorithm or of another
/// length does not verify: the check is the library's and nothing here compares bytes.
#[must_use]
pub(super) fn verify(
    key: &str,
    digest: &str,
    message: &str,
    signature: &str,
    probabilistic: bool,
) -> Option<bool> {
    let der = key_der(key)?;
    let payload = ::hex::decode(message).ok()?;
    if payload.len() > MAX_MESSAGE_BYTES {
        return None;
    }
    let Ok(held) = ::hex::decode(signature) else {
        return Some(false);
    };
    let named = digest.to_ascii_lowercase();
    // WHICH algorithm checks it is decided by the key: the library parses a public half only
    // under the algorithm whose own identifier that half carries, so the one that parses is
    // the pair's own.
    let mut candidates: Vec<&'static dyn ::aws_lc_rs::signature::VerificationAlgorithm> =
        vec![&::aws_lc_rs::signature::ED25519];
    for (_, curve) in CURVES {
        candidates.push(curve.verifying());
    }
    if let Some(algorithm) = rsa_verifying(&named, probabilistic) {
        candidates.push(algorithm);
    }
    for algorithm in candidates {
        if let Ok(parsed) = ::aws_lc_rs::signature::ParsedPublicKey::new(algorithm, &der) {
            return Some(parsed.verify_sig(&payload, &held).is_ok());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pair of each kind this seam draws signs and verifies: the signature is the
    /// library's, the message it was made over is the one verified, and a signature over
    /// another message does not verify. One row per kind of pair, which is what the rule
    /// generalises over.
    #[test]
    fn a_generated_pair_signs_and_verifies_its_own_message() {
        // Each row: the key type, the options the call carries, the digest a signature is
        // made over, and the kind the pair reports itself as.
        let cases: &[(&str, &str, &str, &str)] = &[
            ("ed25519", "{}", "", "ed25519"),
            ("ec", r#"{"namedCurve":"prime256v1"}"#, "sha256", "ec"),
            ("ec", r#"{"namedCurve":"P-384"}"#, "sha384", "ec"),
            ("ec", r#"{"namedCurve":"secp521r1"}"#, "sha512", "ec"),
        ];
        let message = ::hex::encode(b"the message this run signed");
        let other = ::hex::encode(b"another message entirely");
        for (kind, parameters, digest, named) in cases {
            let generated: ::serde_json::Value =
                ::serde_json::from_str(&generate_key_pair(kind, parameters))
                    .expect("the generated pair is a document");
            assert_eq!(
                generated.get("type").and_then(::serde_json::Value::as_str),
                Some(*named),
                "case {kind:?}/{parameters}: expected a {named:?} pair, got {generated}"
            );
            let private = generated["privatePem"].as_str().expect("a private half");
            let public = generated["publicPem"].as_str().expect("a public half");
            let signature =
                sign(private, digest, &message, false).unwrap_or_else(|| {
                    panic!("case {kind:?}/{parameters}: expected a signature, got none")
                });
            assert_eq!(
                verify(public, digest, &message, &signature, false),
                Some(true),
                "case {kind:?}/{parameters}: the signature of the message must verify"
            );
            assert_eq!(
                verify(public, digest, &other, &signature, false),
                Some(false),
                "case {kind:?}/{parameters}: a signature over another message must not verify"
            );
        }
    }

    /// A key type or a curve this seam draws no pair of is answered by the reason, so a
    /// caller is told what it asked for rather than handed another algorithm's pair.
    #[test]
    fn a_pair_this_seam_does_not_draw_is_answered_by_the_reason() {
        // Each row: the key type and the options, for a request no pair answers.
        let cases: &[(&str, &str)] = &[
            ("x25519", "{}"),
            ("dsa", r#"{"modulusLength":2048}"#),
            ("ec", r#"{"namedCurve":"brainpoolP256r1"}"#),
            ("ec", "{}"),
            ("rsa", r#"{"modulusLength":1024}"#),
        ];
        for (kind, parameters) in cases {
            let answered: ::serde_json::Value =
                ::serde_json::from_str(&generate_key_pair(kind, parameters))
                    .expect("the answer is a document");
            assert!(
                answered.get("error").and_then(::serde_json::Value::as_str).is_some(),
                "case {kind:?}/{parameters}: expected the reason no pair was drawn, got \
                 {answered}"
            );
        }
    }

    /// A PEM document round trips: what the encoder writes the decoder reads back, so a key
    /// handed to the guest as text is the key the library produced.
    #[test]
    fn a_pem_document_round_trips() {
        // Each row: how many bytes the document carries, which is what the line wrapping
        // generalises over.
        for length in [1_usize, 32, 48, 64, 65, 200, 1024] {
            let bytes: Vec<u8> = (0..length).map(|at| u8::try_from(at % 251).unwrap_or(0)).collect();
            let written = pem("PRIVATE KEY", &bytes);
            assert_eq!(
                der_of_pem(&written).as_deref(),
                Some(bytes.as_slice()),
                "case {length}: the document must read back as the bytes it was written from, \
                 got {written:?}"
            );
            for line in written.lines().filter(|held| !held.starts_with("-----")) {
                assert!(
                    line.len() <= PEM_LINE,
                    "case {length}: a body line is at most {PEM_LINE} characters, got {}",
                    line.len()
                );
            }
        }
    }
}
