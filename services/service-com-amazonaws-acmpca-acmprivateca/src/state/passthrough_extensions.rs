// SPDX-License-Identifier: CC0-1.0

//! What an `ApiPassthrough` may ask an issued certificate to carry, judged before anything
//! is signed.
//!
//! A certificate states each extension AT MOST ONCE (RFC 5280 section 4.2: "A certificate
//! MUST NOT include more than one instance of a particular extension"), so an extension set
//! that names one object identifier twice does not describe one certificate: which of the two
//! values would be carried is unanswerable. The `Extensions` shape lets a caller name an
//! extension two ways — through the member the shape declares for it, and through a
//! `CustomExtension` carrying its object identifier — so both collisions are refused here,
//! each in its own words.

use super::*;

use crate::ops::types::{CustomExtension, Extensions};

/// Why the extensions an `ApiPassthrough` asks for are not an extension set, or `None` when
/// they are.
///
/// Both faults are about what the set ITSELF states rather than about what the CA would then
/// do with it, so a caller lifts either into the refusal of the request-validation stage.
pub fn passthrough_extensions_fault(passthrough: Option<&ApiPassthrough>) -> Option<&'static str> {
    let extensions = passthrough.and_then(|passthrough| passthrough.extensions.as_ref())?;
    let custom = extensions.custom_extensions.as_deref().unwrap_or_default();
    if repeats_an_object_identifier(custom) {
        return Some(DUPLICATE_CUSTOM_EXTENSION_MESSAGE);
    }
    if custom
        .iter()
        .any(|extension| standard_extension_identifiers(extensions).contains(&extension_oid(extension)))
    {
        return Some(DUPLICATE_STANDARD_EXTENSION_MESSAGE);
    }
    None
}

/// Whether two of `custom` name the same extension.
///
/// Compared as the object identifier each names rather than as the text it spells it with, so
/// two spellings of one identifier are the one extension they are.
fn repeats_an_object_identifier(custom: &[CustomExtension]) -> bool {
    let mut named: Vec<Option<ObjectIdentifier>> = Vec::with_capacity(custom.len());
    for extension in custom {
        let identifier = extension_oid(extension);
        if named.contains(&identifier) {
            return true;
        }
        named.push(identifier);
    }
    false
}

/// The object identifier one `CustomExtension` names, or `None` for a value that is not one.
///
/// A value that is not an object identifier names no extension to collide with; it is refused
/// (or dropped) where the certificate is built, not here.
fn extension_oid(extension: &CustomExtension) -> Option<ObjectIdentifier> {
    parse_object_identifier(&extension.object_identifier)
}

/// The object identifiers the STANDARD members of `extensions` set, in the order the shape
/// declares them.
///
/// One per member the shape declares beside `CustomExtensions`, each the extension that
/// member publishes: `certificatePolicies` (RFC 5280 section 4.2.1.4), `extendedKeyUsage`
/// (4.2.1.12), `keyUsage` (4.2.1.3) and `subjectAltName` (4.2.1.6). A member the request left
/// out sets no extension, so it collides with nothing.
fn standard_extension_identifiers(extensions: &Extensions) -> Vec<Option<ObjectIdentifier>> {
    [
        (
            oid::CERTIFICATE_POLICIES,
            extensions.certificate_policies.is_some(),
        ),
        (
            oid::EXTENDED_KEY_USAGE,
            extensions.extended_key_usage.is_some(),
        ),
        (oid::KEY_USAGE, extensions.key_usage.is_some()),
        (
            oid::SUBJECT_ALT_NAME,
            extensions.subject_alternative_names.is_some(),
        ),
    ]
    .into_iter()
    .filter(|(_, stated)| *stated)
    .map(|(identifier, _)| Some(identifier))
    .collect()
}

/// What this service answers a custom extension repeating one the same request already gave
/// as a standard extension. Fixed text for the class, with no variable part.
pub const DUPLICATE_STANDARD_EXTENSION_MESSAGE: &str =
    "Duplicate extension. An extension cannot be set in CustomExtensions if already set as a \
     standard extension.";

/// What it answers a custom extension list naming one object identifier twice. Fixed text for
/// the class, with no variable part.
pub const DUPLICATE_CUSTOM_EXTENSION_MESSAGE: &str = "Duplicate custom extensions are not allowed.";
