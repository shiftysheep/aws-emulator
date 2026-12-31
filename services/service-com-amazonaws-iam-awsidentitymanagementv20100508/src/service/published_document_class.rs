// SPDX-License-Identifier: CC0-1.0

//! The CLASSES the service holds a value to, where the expression the model declares for it is
//! wider.
//!
//! ## The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value outside it is refused in the
//! input-validation plane — the constraint envelope naming the member and quoting the
//! expression — before anything the request names is read. One expression of this model
//! ([`DECLARED_PRINTABLE_TEXT_CLASS`]) states one collapsed printable range, while the classes
//! the validator in front of this service holds the values declaring it to SPLIT that range,
//! each leaving a different part of the band between the two printable halves out of it. A
//! value carrying a character of the part its own class leaves out is therefore one the
//! declared expression admits and the service refuses, so the request-boundary walk — which
//! takes the declared expression — cannot be what refuses it, and a value AWS answers as
//! invalid input would otherwise travel into a handler and be answered as a DECISION over the
//! documents in force, or be stored as a key the account then holds.
//!
//! ## Why a class and not a second expression
//!
//! Each class is stated as the pass over the value it is ([`AdmittedValues`]) and applied
//! through the shared entry point for exactly this gap
//! ([`::service_common::unapplied_patterns::violations_outside_the_applied_class`]): the
//! positions it reaches come from the operation's own INPUT SCHEMA rather than from a list of
//! members named here, and each violation is reported as the member's DECLARED expression, so
//! which expression a clause quotes stays with the layer that words one
//! ([`super::refusal_clauses`]) and a clause about one member cannot differ with which layer
//! found the value.
//!
//! ## Which operations apply which class
//!
//! A class is keyed by the expression's own text, and that text is the one several shapes of
//! this model declare — a password, an uploaded certificate, an SSH public key, a policy
//! document, a SAML provider's private key — whose recorded classes are not the same (a policy
//! document's refuses the whole `\u007F`-`\u00A0` band; a private key's refuses only `\u007F`).
//! So the expression alone cannot say which class a member is held to, and each class is
//! applied on the operations whose members declaring that expression are of its own kind:
//!
//! * the two SIMULATIONS, every member of whose input declaring it is a policy document
//!   (`PolicyInputList`, `PermissionsBoundaryPolicyInputList`, the
//!   `ServiceControlPolicyInputList` of each organization level, and `ResourcePolicy`) —
//!   [`applied_policy_document_class`];
//! * the two SAML PROVIDER writes, whose one member declaring it is the private key the
//!   provider decrypts assertions with (`AddPrivateKey`; the metadata document beside it
//!   declares no expression at all) — [`applied_private_key_class`].
//!
//! An operation whose recordings show a class at another of its members is wrapped the same way
//! when there is a recording for it.

use ::service_common::unapplied_patterns::{AdmittedValues, NestedBodyShapes};

/// The structures a simulation's body carries BELOW its top-level members, which no member
/// schema can name ([`NestedBodyShapes`]): the Organizations LEVEL a simulation carries its
/// service control policies in, named by the member it sits at
/// (`OrderedOrganizationPolicyInputList`, a list of `OrderedOrganizationPolicyType`). Every
/// other document a simulation takes is a member of the input itself, which the walk reaches
/// off the input schema alone.
pub(crate) const NESTED_DOCUMENT_SHAPES: NestedBodyShapes = &[(
    "OrderedOrganizationPolicyInputList",
    &crate::ops::types::OrderedOrganizationPolicyType::SCHEMA,
)];

/// The expression the model declares for the printable text a policy document, a private key, a
/// password and an uploaded certificate are written in: the key each class below is answered
/// for, read from the layer that owns that one spelling
/// ([`super::refusal_clauses::DECLARED_PRINTABLE_TEXT_CLASS`]).
const DECLARED_PRINTABLE_TEXT_CLASS: &str =
    super::refusal_clauses::DECLARED_PRINTABLE_TEXT_CLASS;

/// The structures BELOW an operation's top-level members that no member schema can name, for an
/// operation whose input nests none: the SAML provider writes carry their private key as a
/// member of the input itself.
pub(crate) const NO_NESTED_SHAPES: NestedBodyShapes = &[];

/// Which values the class this service's validator applies to a POLICY DOCUMENT admits, or
/// `None` for an expression it applies as the model publishes it.
///
/// Keyed by the expression's own text, so the class answered for a member is the one its model
/// declares; which OPERATIONS ask is the module docs' own subject, because this model declares
/// that one expression on members of several classes.
pub(crate) fn applied_policy_document_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        DECLARED_PRINTABLE_TEXT_CLASS => Some(admits_policy_document),
        _ => None,
    }
}

/// Which values the class this service's validator applies to a SAML provider's PRIVATE KEY
/// admits, or `None` for an expression it applies as the model publishes it.
///
/// The sibling of [`applied_policy_document_class`], keyed the same way and asked on the
/// operations whose member declaring that expression is a private key.
pub(crate) fn applied_private_key_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        DECLARED_PRINTABLE_TEXT_CLASS => Some(admits_private_key),
        _ => None,
    }
}

/// Whether the class the service holds a policy document to admits `document`: tab, line feed
/// and carriage return, the printable ASCII characters (`\u0020` through `\u007E`) and the
/// printable half of the Latin-1 Supplement (`\u00A1` through `\u00FF`) — and nothing of the
/// control band between the two printable ranges.
fn admits_policy_document(document: &str) -> bool {
    document.chars().all(|glyph| {
        matches!(
            glyph,
            '\u{0009}' | '\u{000A}' | '\u{000D}' | '\u{0020}'..='\u{007E}' | '\u{00A1}'..='\u{00FF}'
        )
    })
}

/// Whether the class the service holds a SAML provider's private key to admits `key`: tab, line
/// feed and carriage return, the printable ASCII characters (`\u0020` through `\u007E`) and
/// everything from the first C1 character upwards (`\u0080` through `\u00FF`) — so the one
/// character it leaves out of the declared range is the delete character, where a policy
/// document's class leaves out the whole band up to `\u00A0`.
fn admits_private_key(key: &str) -> bool {
    key.chars().all(|glyph| {
        matches!(
            glyph,
            '\u{0009}' | '\u{000A}' | '\u{000D}' | '\u{0020}'..='\u{007E}' | '\u{0080}'..='\u{00FF}'
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{
        applied_policy_document_class, applied_private_key_class, DECLARED_PRINTABLE_TEXT_CLASS,
    };

    /// RULE: the class answered for a POLICY DOCUMENT admits the printable ASCII characters, the
    /// printable half of Latin-1 and the three whitespace characters the shape names, and
    /// nothing of the control band between the two printable ranges.
    ///
    /// Source: the class itself — the rows are each published bound of each range, one
    /// character inside it and one past it.
    #[test]
    fn the_applied_class_is_the_two_printable_ranges_and_three_whitespace_characters() {
        let class = applied_policy_document_class(DECLARED_PRINTABLE_TEXT_CLASS)
            .expect("a policy document's expression must state a class");
        // (the case, the character a document carries, whether the class admits it)
        let rows = [
            ("tab", '\u{0009}', true),
            ("line feed", '\u{000A}', true),
            ("carriage return", '\u{000D}', true),
            ("the vertical tab beside them", '\u{000B}', false),
            ("the first printable ASCII character", '\u{0020}', true),
            ("the last printable ASCII character", '\u{007E}', true),
            ("the delete character past it", '\u{007F}', false),
            ("the middle of the control band", '\u{0090}', false),
            ("the last character of the control band", '\u{00A0}', false),
            ("the first printable Latin-1 character", '\u{00A1}', true),
            ("the last printable Latin-1 character", '\u{00FF}', true),
            ("a character past Latin-1", '\u{0100}', false),
        ];
        for (case, glyph, admitted) in rows {
            let document = format!("{{\"Statement\":[]}}{glyph}");
            assert_eq!(
                class(&document),
                admitted,
                "case {case:?}: expected the class to admit it: {admitted}, got {:?}",
                class(&document)
            );
        }
        // A document of nothing but the characters the class names is admitted whole.
        let whole = "{\"Statement\":[]}\t\r\n\u{00ff}";
        assert!(
            class(whole),
            "expected the class to admit a document carrying only characters it names"
        );
    }

    /// RULE: the class answered for a SAML provider's PRIVATE KEY admits the printable ASCII
    /// characters, everything from the first C1 character upwards and the three whitespace
    /// characters the shape names, so the one character of the declared range it leaves out is
    /// the delete character — where a policy document's class leaves out the whole band.
    ///
    /// Source: the class itself — the rows are each published bound of each range, one character
    /// inside it and one past it.
    #[test]
    fn the_private_key_class_leaves_out_the_delete_character_alone() {
        let class = applied_private_key_class(DECLARED_PRINTABLE_TEXT_CLASS)
            .expect("a private key's expression must state a class");
        // (the case, the character the key carries, whether the class admits it)
        let rows = [
            ("tab", '\u{0009}', true),
            ("line feed", '\u{000A}', true),
            ("carriage return", '\u{000D}', true),
            ("the vertical tab beside them", '\u{000B}', false),
            ("the first printable ASCII character", '\u{0020}', true),
            ("the last printable ASCII character", '\u{007E}', true),
            ("the delete character past it", '\u{007F}', false),
            ("the first C1 character", '\u{0080}', true),
            ("the middle of the C1 band", '\u{0090}', true),
            ("the last character of the C1 band", '\u{00A0}', true),
            ("the first printable Latin-1 character", '\u{00A1}', true),
            ("the last printable Latin-1 character", '\u{00FF}', true),
            ("a character past Latin-1", '\u{0100}', false),
        ];
        for (case, glyph, admitted) in rows {
            let key = format!("-----BEGIN PRIVATE KEY-----\n{glyph}");
            assert_eq!(
                class(&key),
                admitted,
                "case {case:?}: expected the class to admit it: {admitted}, got {:?}",
                class(&key)
            );
        }
    }

    /// RULE: a class is answered for the one expression this model declares on the shapes those
    /// two classes are about and for no other, so every other expression of this model stays
    /// with the engines that compile it.
    #[test]
    fn another_expression_states_no_class_of_this_services_own() {
        for declared in [
            // An entity name, a path, a pagination marker and a description: each names the
            // characters it admits, and none is a policy document's or a private key's.
            r"^[\w+=,.@-]+$",
            r"^(\u002F)|(\u002F[\u0021-\u007E]+\u002F)$",
            r"^[\u0020-\u00FF]+$",
            r"^[\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]*$",
        ] {
            assert!(
                applied_policy_document_class(declared).is_none(),
                "expression {declared:?}: expected no policy-document class of this service's own"
            );
            assert!(
                applied_private_key_class(declared).is_none(),
                "expression {declared:?}: expected no private-key class of this service's own"
            );
        }
    }
}
