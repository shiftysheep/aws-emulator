// SPDX-License-Identifier: CC0-1.0

//! The character classes the front door holds a custom key store's NAME, a custom key
//! store's ID and a KEY IDENTIFIER to, which this service's model does not declare.
//!
//! # The rule
//!
//! The validator in front of this service measures a member against a character class the
//! model states nothing about, so a value the model's own constraints admit is still refused
//! as invalid input. Such a value is refused before any state is looked at, with the
//! `@pattern` requirement of the refusal envelope quoting the class as the front door
//! PUBLISHES it, counted together with every other clause the same request earns — a value
//! that breaks the class AND the member's declared `@length` is ONE refusal of two clauses —
//! and the clause about the class is stated on the same side of that member's bound clauses
//! as a clause about a `@pattern` the model DOES declare would be, which is the member's own
//! order and not the class's ([`super::stated_clause_order`]).
//!
//! A class belongs to the SHAPE a member targets, so it holds for every member of every
//! operation that names a value of that shape, and the CHECK is a linear read of the value
//! rather than a match: each class is a character class, and the expression beside it is what
//! a clause QUOTES for it. The quoted text is the front door's own, not the model's, so it is
//! stated exactly as it stands here and no `@pattern` rendering is applied to it
//! ([`quoted_as_published`]).
//!
//! # Which classes, at which members
//!
//! * a custom key store's NAME must be a non-empty run of PRINTABLE ASCII, quoted `[ -~]+`,
//!   at the two members that target `com.amazonaws.kms#CustomKeyStoreNameType`
//!   (`smithy_query(query="operation",operation="CreateCustomKeyStore,UpdateCustomKeyStore")`:
//!   `CreateCustomKeyStore$CustomKeyStoreName` and `UpdateCustomKeyStore$NewCustomKeyStoreName`,
//!   both `@length(1..256)` and neither carrying a `@pattern`);
//! * a custom key store's ID must be a non-empty run of ASCII, quoted `^\p{ASCII}+$`, at
//!   every member that targets `com.amazonaws.kms#CustomKeyStoreIdType`
//!   (`smithy_query(query="operation",operation="ConnectCustomKeyStore,DisconnectCustomKeyStore,\
//!   DeleteCustomKeyStore,DescribeCustomKeyStores,UpdateCustomKeyStore,CreateKey")`: all six
//!   spell the member `CustomKeyStoreId`, `@length(1..64)` and no `@pattern`);
//! * a KEY IDENTIFIER must be a non-empty run of ASCII, quoted `^\p{ASCII}+$` as well, at
//!   every member that targets `com.amazonaws.kms#KeyIdType` — which this model declares
//!   `@length(1..2048)` and no `@pattern`
//!   (`smithy_query(query="shape",shape="KeyIdType")`). Those members are spelled `KeyId` in
//!   every operation that names a key, `TargetKeyId` on the two alias operations and
//!   `SourceKeyId` / `DestinationKeyId` on a re-encryption
//!   (`smithy_query(query="operation",operation="CreateAlias,UpdateAlias,ReEncrypt,DescribeKey")`).
//!
//! Each member path is spelled as the validating walk spells one.
//!
//! # Evidence
//!
//! The recorded refusal of an alias created against an EMPTY `TargetKeyId`
//! (`create-alias-target-key-id-length-limit#task#6` of the `simparity-wire-aws-v1` corpus)
//! carries two clauses about that one member: the declared minimum length, then the class a
//! key identifier is held to, quoted `^\p{ASCII}+$`. The recorded refusal of an update
//! carrying an EMPTY new name for a custom key store
//! (`update-custom-key-store-cluster-id-length-limit#task#1`) carries the same pair about
//! that member, with the name's class quoted `[ -~]+`. The model declares only the length
//! clause of each, so without the class a caller is told its value broke one rule where AWS
//! says it broke two — and a value that is long enough but outside the class is not refused
//! at all.
//!
//! # Where it is applied
//!
//! The per-operation layer ([`super::submitted_collections`]), which is the only place that
//! has the REQUEST: a class the model does not declare reaches no validating walk, so the
//! value has to be read from the request itself, and a request that breaks a class while
//! satisfying every modelled constraint is refused there rather than served.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::path;
use smithy_server_runtime::{Violation, ViolationKind};

/// One class the front door holds a member to: the expression a clause quotes for it, the
/// member paths it is applied at, and whether a submitted value is what it admits.
struct PublishedClass {
    /// The expression a clause quotes, as the front door publishes it — stated here exactly
    /// as it is quoted, because it is no `@pattern` of this model.
    expression: &'static str,
    /// The member paths the class holds at, as the validating walk spells a path.
    members: &'static [&'static str],
    /// Whether a value is what the class admits. A linear read of the value and no match at
    /// all, so a caller's value buys one pass.
    admits: fn(&str) -> bool,
}

/// The classes this front door applies, and the members each holds at (see the module docs).
const CLASSES: [PublishedClass; 3] = [
    PublishedClass {
        // Printable ASCII, one character or more — the text the recorded refusal of a store
        // NAME carries, which is not anchored.
        expression: "[ -~]+",
        members: &["customKeyStoreName", "newCustomKeyStoreName"],
        admits: printable_ascii,
    },
    PublishedClass {
        // ASCII, one character or more — the text the recorded refusal of a store ID
        // carries, which keeps the whole-value pair the front door publishes it with.
        expression: r"^\p{ASCII}+$",
        members: &["customKeyStoreId"],
        admits: any_ascii,
    },
    PublishedClass {
        // The same class, published the same way, at the members that name a KEY: a key
        // identifier is held to ASCII too, and the recorded refusal of an empty one carries
        // that expression beside the member's declared minimum.
        expression: r"^\p{ASCII}+$",
        members: &[
            "keyId",
            "targetKeyId",
            "sourceKeyId",
            "destinationKeyId",
        ],
        admits: any_ascii,
    },
];

/// Whether `value` is what the printable-ASCII class admits: at least one character, and
/// every character the space through the tilde, which is what its expression states.
fn printable_ascii(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|held| (' '..='~').contains(&held))
}

/// Whether `value` is what the ASCII class admits: at least one character, and every
/// character inside ASCII, which is what the class its expression names states.
fn any_ascii(value: &str) -> bool {
    !value.is_empty() && value.is_ascii()
}

/// Whether `schema` declares a member one of these classes is applied at — read before a
/// request is opened, so an operation that names no such member costs nothing.
pub(super) fn declared_by(schema: &'static Schema) -> bool {
    schema.members().iter().any(|member| {
        member.member_name().is_some_and(|name| {
            let at = path::member(name);
            CLASSES
                .iter()
                .any(|class| class.members.contains(&at.as_str()))
        })
    })
}

/// Whether `expression` is a class stated here, whose text is therefore already what the
/// front door publishes and takes no `@pattern` rendering (see the module docs).
pub(super) fn quoted_as_published(expression: &str) -> bool {
    CLASSES.iter().any(|class| class.expression == expression)
}

/// Every violation the values `leaves` carries earn from the classes above: one per member a
/// class is applied at whose submitted value that class does not admit.
///
/// `leaves` are the scalar values the request carried, keyed by the member path the
/// validating walk reports a member at
/// (`service_common::validation::submitted_request_leaves`), so the path a clause names is
/// the same path every other clause of the same refusal is named by. The clause quotes the
/// value the caller submitted, exactly as the walk's own clauses do.
pub(super) fn violations_in(leaves: &[(String, String)]) -> Vec<Violation> {
    leaves
        .iter()
        .filter_map(|(at, value)| {
            let class = CLASSES
                .iter()
                .find(|class| class.members.contains(&at.as_str()))?;
            (!(class.admits)(value)).then(|| Violation {
                path: at.clone(),
                kind: ViolationKind::Pattern(class.expression.to_string()),
                value: Some(value.clone()),
                sensitive: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The expression the clause of a member quotes, for a member one class holds at.
    fn quoted_at(member: &str) -> &'static str {
        CLASSES
            .iter()
            .find(|class| class.members.contains(&member))
            .map(|class| class.expression)
            .unwrap_or_else(|| panic!("no class is applied at {member:?}"))
    }

    /// Every value a class refuses earns one clause naming the member, quoting the value and
    /// stating the published expression; every value it admits earns none.
    #[test]
    fn a_value_outside_a_class_earns_one_clause_quoting_the_expression() {
        // (case, the member the value was submitted at, the value, whether it is admitted)
        let cases: [(&str, &str, &str, bool); 24] = [
            // The name class: printable ASCII only.
            (
                "the empty name the recording carries",
                "newCustomKeyStoreName",
                "",
                false,
            ),
            (
                "a name of printable ASCII",
                "newCustomKeyStoreName",
                "a key store",
                true,
            ),
            ("one printable character", "customKeyStoreName", "x", true),
            ("the class's own boundaries", "customKeyStoreName", " ~", true),
            (
                "a name holding a tab",
                "newCustomKeyStoreName",
                "a\tstore",
                false,
            ),
            (
                "a name holding a newline",
                "newCustomKeyStoreName",
                "a\nstore",
                false,
            ),
            (
                "a name holding a character past ASCII",
                "customKeyStoreName",
                "störe",
                false,
            ),
            (
                "a name holding a control character",
                "customKeyStoreName",
                "store\u{7f}",
                false,
            ),
            // The id class: any ASCII, control characters included.
            (
                "the empty id the recording carries",
                "customKeyStoreId",
                "",
                false,
            ),
            (
                "an id of the form this service mints",
                "customKeyStoreId",
                "cks-1234567890abcdef0",
                true,
            ),
            ("one ASCII character", "customKeyStoreId", "x", true),
            (
                "an id holding a tab, which ASCII admits",
                "customKeyStoreId",
                "cks-\t",
                true,
            ),
            (
                "an id at the top of ASCII",
                "customKeyStoreId",
                "cks-\u{7f}",
                true,
            ),
            (
                "an id one character past ASCII",
                "customKeyStoreId",
                "cks-\u{80}",
                false,
            ),
            (
                "an id holding a letter past ASCII",
                "customKeyStoreId",
                "cks-störe",
                false,
            ),
            (
                "an id holding an emoji",
                "customKeyStoreId",
                "cks-\u{1f600}",
                false,
            ),
            // The key-identifier class: any ASCII, at every member that names a key.
            (
                "the empty target key id the recording carries",
                "targetKeyId",
                "",
                false,
            ),
            (
                "a key id of the form this service mints",
                "keyId",
                "1234abcd-12ab-34cd-56ef-1234567890ab",
                true,
            ),
            (
                "a key named by its ARN",
                "keyId",
                "arn:aws:kms:us-east-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab",
                true,
            ),
            ("a key named by an alias", "targetKeyId", "alias/a-key", true),
            (
                "a re-encryption's source key past ASCII",
                "sourceKeyId",
                "k\u{e9}y",
                false,
            ),
            (
                "a re-encryption's destination key holding an emoji",
                "destinationKeyId",
                "key-\u{1f600}",
                false,
            ),
            (
                "an empty key id at the member every operation names a key by",
                "keyId",
                "",
                false,
            ),
            (
                "a key id holding a tab, which ASCII admits",
                "keyId",
                "a\tkey",
                true,
            ),
        ];

        for (case, member, value, admitted) in cases {
            let found = violations_in(&[(member.to_string(), value.to_string())]);
            assert_eq!(
                found.is_empty(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {found:?}"
            );
            if let Some(violation) = found.first() {
                let expression = quoted_at(member);
                assert_eq!(
                    violation.message(),
                    format!(
                        "Value '{value}' at '{member}' failed to satisfy constraint: Member \
                         must satisfy regular expression pattern: {expression}"
                    ),
                    "case {case:?}: expected the published expression, got {violation:?}"
                );
            }
        }
    }

    /// A class is applied at every member that targets its shape, and at no other member: a
    /// value of some other member is left to the constraints the model declares.
    #[test]
    fn a_class_is_applied_at_every_member_that_targets_its_shape() {
        for class in &CLASSES {
            for member in class.members {
                let found = violations_in(&[((*member).to_string(), String::new())]);
                assert_eq!(
                    found.len(),
                    1,
                    "case {member:?}: expected one clause, got {found:?}"
                );
            }
        }

        for member in ["cloudHsmClusterId", "policyName", "description", "aliasName"] {
            let found = violations_in(&[(member.to_string(), "\u{1f600}".to_string())]);
            assert!(
                found.is_empty(),
                "case {member:?}: expected no clause from these classes, got {found:?}"
            );
        }
    }

    /// Each class's expression is quoted as it stands, and an expression of this model's own
    /// is not: a `@pattern` keeps the rendering its shape is published with.
    #[test]
    fn a_classs_expression_is_quoted_as_published() {
        for class in &CLASSES {
            assert!(
                quoted_as_published(class.expression),
                "case {:?}: a class's own expression is published as it stands",
                class.expression
            );
        }

        for modelled in ["^cluster-[2-7a-zA-Z]{11,16}$", "^[a-zA-Z0-9:/_-]+$", "[ -~]*"] {
            assert!(
                !quoted_as_published(modelled),
                "case {modelled:?}: expected no class to claim this expression"
            );
        }
    }

    /// The operations whose input declares one of those members are recognised from the
    /// schema, and no other operation's input is.
    #[test]
    fn only_the_operations_declaring_such_a_member_are_read() {
        assert!(
            declared_by(crate::ops::types::UPDATE_CUSTOM_KEY_STORE_INPUT_SCHEMA),
            "an update's input declares the new-name member and the id member"
        );
        assert!(
            declared_by(crate::ops::types::CREATE_CUSTOM_KEY_STORE_INPUT_SCHEMA),
            "a create's input declares the name member"
        );
        assert!(
            declared_by(crate::ops::types::CONNECT_CUSTOM_KEY_STORE_INPUT_SCHEMA),
            "a connect names a key store by id"
        );
        assert!(
            declared_by(crate::ops::types::CREATE_KEY_INPUT_SCHEMA),
            "a key create may name the store it is created in by id"
        );
        assert!(
            declared_by(crate::ops::types::DECRYPT_INPUT_SCHEMA),
            "a decrypt may name the key by identifier"
        );
        assert!(
            declared_by(crate::ops::types::CREATE_ALIAS_INPUT_SCHEMA),
            "an alias names the key it points at by identifier"
        );
        assert!(
            !declared_by(crate::ops::types::LIST_KEYS_INPUT_SCHEMA),
            "a key listing names no key and no store, so it declares none of these members"
        );
    }
}
