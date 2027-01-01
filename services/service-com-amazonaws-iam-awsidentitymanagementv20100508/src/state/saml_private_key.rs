// SPDX-License-Identifier: CC0-1.0

//! What a SAML provider's PRIVATE KEY has to BE, and the sentence IAM refuses a value that is
//! not one with.
//!
//! "The private key generated from your external identity provider. The private key must be a
//! .pem file that uses AES-GCM or AES-CBC encryption algorithm to decrypt SAML assertions"
//! (`CreateSAMLProvider$AddPrivateKey`, the same member on `UpdateSAMLProvider`) is read in two
//! layers, and this module is the second of them:
//!
//! * the CHARACTERS the value may carry are the class this service's own validator holds the
//!   member to, which the expression `privateKeyType` declares is wider than. That is a rule
//!   about the request, applied in the input-validation plane
//!   (`crate::service::published_document_class`, which owns the class and the layer that
//!   applies it), so a value outside it never reaches an operation at all;
//! * the FORM the value as a whole takes — a PEM document framing an unencrypted private key —
//!   is read HERE ([`invalid_private_key_refusal`]), because no `@pattern` states it, and both
//!   writes of a provider ask it before anything is written.
//!
//! Nothing here keeps the key MATERIAL: the model marks the member `@sensitive`, the value is
//! read for whether it is a key at all and dropped, and what the account holds afterwards is the
//! key's identity and the instant it was uploaded, which is all `SAMLPrivateKey` reports.

#[allow(unused_imports)]
use super::*;

/// The message IAM refuses a SAML provider write whose `AddPrivateKey` is not a private key
/// it can decrypt assertions with.
///
/// Recorded behaviour, and entirely fixed text: the sentence names the member's SUBJECT and
/// quotes nothing of what the request carried, which is the only form a refusal of a
/// `@sensitive` member can take — echoing the value would put key material in a response.
pub const INVALID_PRIVATE_KEY: &str = "Invalid private key.";

/// The PEM labels RFC 7468 frames an unencrypted private key with (sections 10, 11 and 13),
/// which are the labels this crate already reads an uploaded private key under
/// (`crate::ops::upload_server_certificate`).
///
/// A key framed under any other label — `ENCRYPTED PRIVATE KEY` above all — is not a key the
/// provider could decrypt an assertion with: its structure cannot be read without the
/// passphrase it was sealed with, which no request carries.
const UNENCRYPTED_PRIVATE_KEY_LABELS: &[&str] =
    &["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"];

/// The refusal of a value supplied in `AddPrivateKey` that is not a private key, and `None`
/// for one that is.
///
/// "The private key must be a .pem file that uses AES-GCM or AES-CBC encryption algorithm to
/// decrypt SAML assertions" (`CreateSAMLProvider$AddPrivateKey`): what the member takes is a
/// PEM document framing an unencrypted private key, so the value is READ as one — the PEM
/// framing and its base64 body through the same decoder this crate reads an uploaded server
/// certificate's key with, and the structure the label names through that label's own type.
/// A value the decoder cannot read is "an invalid … value … for an input parameter"
/// (`InvalidInputException`), refused before anything is written so a refused call leaves the
/// account as it was.
///
/// Nothing here derives, stores or reports any key material: the value is read for whether it
/// is a key at all and dropped.
///
/// The rule belongs to the MEMBER rather than to one operation, so the create of a provider
/// and the update that adds a key to one both ask it.
///
/// Args:
///     add_private_key: the value the request supplied in `AddPrivateKey`, if any.
///
/// Returns:
///     [`INVALID_PRIVATE_KEY`] for a value that is not a readable private key, or `None`.
pub fn invalid_private_key_refusal(add_private_key: Option<&str>) -> Option<&'static str> {
    let key = add_private_key?;
    let Ok((label, document)) = ::pkcs8::SecretDocument::from_pem(key) else {
        return Some(INVALID_PRIVATE_KEY);
    };
    if !UNENCRYPTED_PRIVATE_KEY_LABELS.contains(&label) {
        return Some(INVALID_PRIVATE_KEY);
    }
    // The one label whose structure this crate names a type for: a PKCS#8 `PrivateKeyInfo`
    // (RFC 5958). The other two frame the algorithm-specific structures the label itself
    // names, which the decoder above already read as one ASN.1 document.
    if label == "PRIVATE KEY" && ::pkcs8::PrivateKeyInfo::try_from(document.as_bytes()).is_err() {
        return Some(INVALID_PRIVATE_KEY);
    }
    None
}
