// SPDX-License-Identifier: CC0-1.0

//! The rules the template FORMAT fixes for how a SECTION is spelled: the `Description`'s own
//! length, and how the `Mappings` section names and nests its entries.
//!
//! Each is decided from the document alone, with nothing resolved and nothing deployed, so
//! every operation that reads a body — the ones that submit it, the one that validates it and
//! the ones that only report on it — gives the same verdict ([`format_refusal`]).

use super::*;

/// How the service refuses a `Mappings` member that is not a map: "Mappings: a mapping of keys
/// and associated values", so each member of the section is a mapping of its top-level keys to
/// the mappings that hold their values, and the refusal names the KEY that is not one —
/// whichever of the two levels it sits at.
pub(super) fn mappings_member_not_a_map(name: &str) -> String {
    format!("Template format error: Every Mappings member {name} must be a map")
}

/// How the service refuses a `Mappings` member whose NAME is not one a mapping may be given:
/// a mapping is named by its own section key, and those names are the alphanumeric ones, as a
/// parameter's are ([`super::super::template_validation`] holds that one).
pub(super) fn mappings_name_not_alphanumeric(name: &str) -> String {
    format!("Template format error: Mappings name '{name}' is non alphanumeric.")
}

/// How the service refuses a `Mappings` entry whose value is no literal: "the keys and values
/// in mappings must be literal strings" and "you can't use parameters, pseudo parameters, or
/// intrinsic functions in the Mappings section", so a value stated as an expression is no
/// mapping value at all.
///
/// FIXED text, naming the two spellings a value may have: nothing of the template reaches it.
pub(super) const MAPPINGS_ATTRIBUTE_NOT_LITERAL: &str =
    "Template format error: Every Mappings attribute must be a String or a List.";

/// Whether one member of the `Mappings` section states a VALUE the section may not carry:
/// anything but a literal — a scalar, or a list of scalars — under one of its second-level
/// keys.
///
/// `Fn::Transform` is the one function the section admits ("you can use the AWS::Include
/// transform … anywhere within the Mappings section"), and a key that is a language-extensions
/// DIRECTIVE ([`FOR_EACH_PREFIX`]) is a loop over entries rather than one of them: both are
/// answered by the rules about transforms, so neither is read as a value here.
pub(super) fn holds_a_non_literal_value(stated: &Value) -> bool {
    let Some(declared) = stated.as_object() else {
        return false;
    };
    declared.iter().any(|(key, entries)| {
        !section_directive(key)
            && entries.as_object().is_some_and(|entries| {
                entries
                    .iter()
                    .any(|(key, value)| !section_directive(key) && !is_a_literal(value))
            })
    })
}

/// Whether a key inside the `Mappings` section names a directive the transforms own rather
/// than an entry of the section ([`holds_a_non_literal_value`]).
pub(super) fn section_directive(key: &str) -> bool {
    key.starts_with(FOR_EACH_PREFIX) || key == FN_TRANSFORM
}

/// Whether a value a `Mappings` entry states is a literal: a scalar, or a list of scalars.
///
/// A key stated with NOTHING under it states no value rather than a wrong one, exactly as an
/// empty top-level key does ([`a_key_holding_no_map`]).
pub(super) fn is_a_literal(value: &Value) -> bool {
    match value {
        Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => true,
        Value::Array(items) => items.iter().all(|item| {
            matches!(
                item,
                Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null
            )
        }),
        Value::Object(_) => false,
    }
}

/// Whether one top-level key of a `Mappings` member holds no MAPPING.
///
/// The section nests `Mappings` → map name → top-level key → second-level key → value, so a
/// top-level key is itself a mapping of the second-level keys a lookup reads, and a key holding
/// anything else holds no mapping at all.
///
/// A key whose value is EMPTY (a YAML key with nothing under it) states no entry rather than a
/// wrong structure, exactly as an empty SECTION does ([`section_map`]), and a key that is a
/// language-extensions DIRECTIVE ([`FOR_EACH_PREFIX`]) is a loop over entries rather than one
/// of them — answered by the rules about that directive.
fn holds_no_map(key: &str, value: &Value) -> bool {
    !value.is_object() && !value.is_null() && !key.starts_with(FOR_EACH_PREFIX)
}

/// The first top-level key of one `Mappings` member that holds no mapping, in the order `body`
/// declares that member's keys in ([`holds_no_map`] is the question asked of each).
///
/// Asked only of a member a cheaper scan has already found such a key in, so one body is walked
/// for the order at most once per request however many members the section declares.
fn a_key_holding_no_map<'a>(
    body: &str,
    member: &str,
    keys: &[(&'a String, &'a Value)],
) -> Option<&'a String> {
    let declared_order = super::super::declaration_order::as_declared_in(
        body,
        &[super::super::declaration_order::MAPPINGS, member],
        keys,
        |(key, _)| key.as_str(),
    );
    declared_order
        .into_iter()
        .find(|(key, value)| holds_no_map(key, value))
        .map(|(key, _)| *key)
}

/// `Some(message)` for a template document whose SECTIONS are spelled in a way the template
/// format does not admit, or `None` for one whose spelling it does.
///
/// These are template-FORMAT rules: each is decided from the document alone, with nothing
/// resolved and nothing deployed, which is why every operation that READS a body — the ones
/// that submit it, the one that validates it and the ones that only report on it — gives the
/// same verdict, worded once here.
///
/// * `Description` "must be a literal string that's between 0 and 1024 bytes in length"
///   ([`MAX_DESCRIPTION_BYTES`]);
/// * a mapping is named by its own section key, and a name that is not alphanumeric is no name
///   a mapping may be given ([`mappings_name_not_alphanumeric`]);
/// * each member of `Mappings` is "a mapping of keys and associated values", and so is each of
///   its own top-level keys, which hold the mappings a lookup's second key reads: the refusal
///   names the KEY that holds no map, at whichever of the two levels it sits
///   ([`a_key_holding_no_map`]), since that is the key whose spelling its author has to
///   correct. A member whose name is a language-extensions DIRECTIVE ([`FOR_EACH_PREFIX`])
///   declares no mapping either way and is answered by the rules about that directive.
/// * the VALUE a mapping's entry holds is a literal: "the keys and values in mappings must be
///   literal strings", and "you can't use parameters, pseudo parameters, or intrinsic
///   functions in the Mappings section" — so a value stated as an expression is refused
///   ([`holds_a_non_literal_value`]), whatever that expression would have resolved to.
///
/// The sections are checked in the order a template states them, and within the `Mappings`
/// section each rule is asked of the members in the order the body declares them
/// ([`super::super::declaration_order`]), which is where their author reads them.
pub fn format_refusal(body: &str, declared: &Template) -> Option<String> {
    if declared
        .description
        .as_deref()
        .is_some_and(|description| description.len() > MAX_DESCRIPTION_BYTES)
    {
        return Some(description_too_long());
    }
    let members: Vec<(&String, &Value)> = declared.mappings.as_object()?.iter().collect();
    let declared_order = super::super::declaration_order::as_declared(
        body,
        super::super::declaration_order::MAPPINGS,
        &members,
        |(name, _)| name.as_str(),
    );
    // The NAME a mapping is declared under first: what the member holds is a question about a
    // mapping the section names at all.
    if let Some((name, _)) = declared_order.iter().find(|(name, _)| {
        !section_directive(name)
            && !name.chars().all(|character| character.is_ascii_alphanumeric())
    }) {
        return Some(mappings_name_not_alphanumeric(name));
    }
    // Then the structure, depth first in declared order: a member that is no mapping at all is
    // reported for its own name, and one whose top-level key holds no mapping for THAT key.
    for (name, stated) in &declared_order {
        if section_directive(name) {
            continue;
        }
        let Some(keys) = stated.as_object() else {
            return Some(mappings_member_not_a_map(name));
        };
        // The member's own keys, scanned before the body is walked for their declared order:
        // the order decides WHICH key is named, and only a member that has such a key needs it.
        let keys: Vec<(&String, &Value)> = keys.iter().collect();
        if keys.iter().any(|(key, value)| holds_no_map(key, value)) {
            let named = a_key_holding_no_map(body, name, &keys);
            return Some(mappings_member_not_a_map(
                named.map_or(name.as_str(), String::as_str),
            ));
        }
    }
    declared_order
        .iter()
        .find(|(name, stated)| !section_directive(name) && holds_a_non_literal_value(stated))
        .map(|_| MAPPINGS_ATTRIBUTE_NOT_LITERAL.to_string())
}
