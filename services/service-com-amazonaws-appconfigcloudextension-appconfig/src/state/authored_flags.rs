// SPDX-License-Identifier: CC0-1.0

//! The AUTHORING DOCUMENT of a feature flag configuration profile, read into the flags the
//! Extension caches.
//!
//! # Why the authoring document and not the served one
//!
//! AWS AppConfig stores a feature flag profile's content as the AUTHORING document — the flag
//! DEFINITIONS beside the VALUES configured for them (the AppConfig User Guide's "Type reference
//! for AWS.AppConfig.FeatureFlags", which
//! `service_com_amazonaws_appconfig_amazonappconfig::state::feature_flags` holds this emulator's
//! reading of) — and a consumer of the configuration receives a PROJECTION of it: the flag
//! values alone.
//!
//! The Extension needs more than that projection. `GetFlag` is "For a profile with variants, the
//! flag's rules are evaluated locally against the request context", and a variant's RULE is part
//! of the flag's definition rather than of its values: an Extension reading only the projection
//! could answer no variant at all. So what the cache holds for a feature flag profile is read
//! from the deployed version's own document ([`authored_flags`]), and the document
//! `GetConfiguration` serves is rendered back out of those flags — which is what makes the two
//! reads two views of ONE cached profile.
//!
//! # What one flag is read as
//!
//! A flag's own answer is its `values` entry: `enabled`, which the schema defaults to `false`,
//! and the attribute values beside it. Its VARIANTS are the entries of the `variants` list the
//! document carries for it, in the order the document writes them, each naming itself and
//! carrying the rule that selects it and what it answers when it is selected. A variant that
//! carries NO rule matches every context, which is what makes it the default a read with no
//! context at all is served.
//!
//! A rule this reader cannot read selects NOTHING — the same way nesting past
//! [`super::MAX_RULE_DEPTH`] does — so an expression outside the forms below never widens what
//! a flag answers.

use ::serde_json::{Map, Value};

use super::{CachedFlag, CachedVariant, VariantRule};
use crate::ops::types::FlagAttributeValue;

/// The document's map of flag DEFINITIONS, and its map of flag VALUES, as the Type reference
/// names them.
const FLAGS_PROPERTY: &str = "flags";
const VALUES_PROPERTY: &str = "values";

/// The member of a flag's values entry that carries the flag's own switch.
const ENABLED_MEMBER: &str = "enabled";

/// The members a flag's variants are carried in, on either half of the document: the one the
/// Type reference names them under, and the one a stored document carries metadata of its own
/// under.
const VARIANT_MEMBERS: &[&str] = &["variants", "_variants"];

/// The members a variant of a LIST names itself by.
const NAME_MEMBERS: &[&str] = &["name", "variantName"];

/// The member a variant carries its own attribute values in.
const ATTRIBUTE_VALUES_MEMBER: &str = "attributeValues";

/// The member a variant carries the rule that selects it in.
const RULE_MEMBER: &str = "rule";

/// Whether a variant STATES a rule at all: one that does not matches every context, which is
/// what makes it the flag's default ([`rule`]).
fn states_a_rule(stated: Option<&Value>) -> bool {
    match stated {
        None | Some(Value::Null) => false,
        Some(Value::Bool(true)) => false,
        Some(Value::String(stated)) => {
            let stated = stated.trim();
            !(stated.is_empty() || stated.eq_ignore_ascii_case("true"))
        }
        Some(_) => true,
    }
}

/// The members of a flag's entry that are NOT attribute values: its own switch, its variants,
/// and the stamps AppConfig's feature-flag helper writes over a stored document
/// (`…appconfig…::state::feature_flags`).
const RESERVED_MEMBERS: &[&str] = &[
    ENABLED_MEMBER,
    "variants",
    "_variants",
    "name",
    "variantName",
    "rule",
    "attributeValues",
    "description",
    "attributes",
    "_createdAt",
    "_updatedAt",
];

/// The flags `content` configures, or `None` for content that is not a feature flag authoring
/// document at all — which is a profile whose bytes are cached as they are.
///
/// Flags are read in the order the document declares them, so the document rendered back out of
/// them is keyed the same way whichever half declared a flag.
pub fn authored_flags(content: &[u8]) -> Option<Vec<CachedFlag>> {
    let document: Value = ::serde_json::from_slice(content).ok()?;
    let document = document.as_object()?;
    let definitions = document.get(FLAGS_PROPERTY).and_then(Value::as_object);
    let values = document.get(VALUES_PROPERTY).and_then(Value::as_object);
    // A document that carries neither half is not one of these documents.
    if definitions.is_none() && values.is_none() {
        return None;
    }
    let keys: Vec<&String> = definitions
        .into_iter()
        .flat_map(Map::keys)
        .chain(
            values
                .into_iter()
                .flat_map(Map::keys)
                .filter(|key| definitions.is_none_or(|flags| !flags.contains_key(*key))),
        )
        .collect();
    Some(
        keys.into_iter()
            .map(|key| {
                let definition = definitions.and_then(|flags| flags.get(key)?.as_object());
                let configured = values.and_then(|values| values.get(key)?.as_object());
                flag(key, definition, configured)
            })
            .collect(),
    )
}

/// One flag: its own switch and attribute values, and the variants declared for it.
fn flag(key: &str, definition: Option<&Map<String, Value>>, configured: Option<&Map<String, Value>>) -> CachedFlag {
    let enabled = configured
        .and_then(|entry| entry.get(ENABLED_MEMBER))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut flag = CachedFlag::new(key).enabled(enabled);
    for (attribute, value) in attribute_values(configured) {
        flag = flag.with_attribute(attribute, value);
    }
    for variant in variants(definition, configured, enabled) {
        flag = flag.with_variant(variant);
    }
    flag
}

/// The attribute VALUES an entry carries: every member of it that is not one the schema gives
/// another meaning ([`RESERVED_MEMBERS`]), as the modelled union member its JSON is.
fn attribute_values(entry: Option<&Map<String, Value>>) -> Vec<(String, FlagAttributeValue)> {
    entry
        .into_iter()
        .flatten()
        .filter(|(member, _)| !RESERVED_MEMBERS.contains(&member.as_str()))
        .filter_map(|(member, value)| Some((member.clone(), attribute_value(value)?)))
        .collect()
}

/// The variants declared for one flag, EVERY ONE THAT STATES A RULE FIRST, in the order the
/// document declares them, and the ones that state none after them.
///
/// A variant may be declared on either half of the document — its RULE belongs to the flag's
/// definition and what it ANSWERS to the flag's values — so the two are merged by the NAME each
/// entry carries: one variant, whichever half declared which part of it. A variant that carries
/// no `enabled` of its own answers the flag's own switch.
///
/// A variant that states no rule matches EVERY context ([`rule`]), so it is the flag's default:
/// it is evaluated after every variant that states one, whichever order the document lists them
/// in. Listing a default first would otherwise shadow every rule behind it, so the one thing a
/// reader cannot do is take list position for precedence over a rule.
fn variants(
    definition: Option<&Map<String, Value>>,
    configured: Option<&Map<String, Value>>,
    enabled: bool,
) -> Vec<CachedVariant> {
    let defined = declared(definition);
    let valued = declared(configured);
    let mut merged: Vec<(String, Map<String, Value>)> = Vec::new();
    for (name, entry) in defined.into_iter().chain(valued) {
        match merged.iter_mut().find(|(held, _)| *held == name) {
            Some((_, held)) => {
                for (member, value) in entry {
                    held.entry(member).or_insert(value);
                }
            }
            None => merged.push((name, entry)),
        }
    }
    // The variants that state a rule, then the ones that state none: a default is what a
    // context no rule matched is served.
    let (ruled, defaults): (Vec<_>, Vec<_>) = merged
        .into_iter()
        .partition(|(_, entry)| states_a_rule(entry.get(RULE_MEMBER)));
    ruled
        .into_iter()
        .chain(defaults)
        .map(|(name, entry)| {
            let mut variant = CachedVariant::new(name, rule(entry.get(RULE_MEMBER))).enabled(
                entry
                    .get(ENABLED_MEMBER)
                    .and_then(Value::as_bool)
                    .unwrap_or(enabled),
            );
            // A variant's own attribute values: the ones it carries under the member the
            // document holds them in, and any it carries beside the members the schema names.
            let carried = entry
                .get(ATTRIBUTE_VALUES_MEMBER)
                .and_then(Value::as_object)
                .cloned();
            for (attribute, value) in attribute_values(carried.as_ref())
                .into_iter()
                .chain(attribute_values(Some(&entry)))
            {
                variant = variant.with_attribute(attribute, value);
            }
            variant
        })
        .collect()
}

/// The variants one half of the document declares for a flag, each with the name it is known
/// by.
///
/// A document declares them either as a LIST of entries that name themselves, or as a MAP keyed
/// by variant name — both of which name the same variants — so both are read, and an entry that
/// names itself nowhere declares no variant at all.
fn declared(entry: Option<&Map<String, Value>>) -> Vec<(String, Map<String, Value>)> {
    let stated = VARIANT_MEMBERS
        .iter()
        .find_map(|member| entry.and_then(|entry| entry.get(*member)));
    match stated {
        Some(Value::Array(entries)) => entries
            .iter()
            .filter_map(|variant| {
                let variant = variant.as_object()?;
                let name = NAME_MEMBERS
                    .iter()
                    .find_map(|member| variant.get(*member)?.as_str())?;
                Some((name.to_string(), variant.clone()))
            })
            .collect(),
        Some(Value::Object(entries)) => entries
            .iter()
            .filter_map(|(name, variant)| Some((name.clone(), variant.as_object()?.clone())))
            .collect(),
        _ => Vec::new(),
    }
}

/// The rule a variant is selected by.
///
/// A variant that carries NO rule — the member absent, null, empty, or the condition that is
/// always true — matches every context, which is the DEFAULT variant of a flag. Anything else is
/// read as an expression ([`expression`]), and one this reader cannot read selects nothing.
fn rule(stated: Option<&Value>) -> VariantRule {
    match stated {
        None | Some(Value::Null) => VariantRule::Always,
        Some(Value::Bool(true)) => VariantRule::Always,
        Some(Value::Bool(false)) => VariantRule::negate(VariantRule::Always),
        Some(Value::String(stated)) => {
            let stated = stated.trim();
            if stated.is_empty() || stated.eq_ignore_ascii_case("true") {
                return VariantRule::Always;
            }
            expression(stated).unwrap_or_else(|| VariantRule::negate(VariantRule::Always))
        }
        // A rule of any other JSON type states no condition this reader can read.
        Some(_) => VariantRule::negate(VariantRule::Always),
    }
}

/// How many tokens one rule expression may be written in, how many CHARACTERS the expression
/// itself may be, and how deep its composites may nest.
///
/// A rule is a value a caller deployed, so the work of reading one is bounded here rather than
/// by whatever a document carries: an expression longer than this is not read at all, the
/// tokenizer stops at the token ceiling, and the nesting bound is the one an evaluation is held
/// to ([`super::MAX_RULE_DEPTH`]) — so a rule this reader accepts is one that evaluation walks,
/// and the recursion below spends a level of that bound per composite rather than following a
/// depth the document chose.
const MAX_RULE_CHARACTERS: usize = 4_096;
/// See [`MAX_RULE_CHARACTERS`].
const MAX_RULE_TOKENS: usize = 512;

/// `stated` as the rule it expresses, or `None` for text outside the forms this reader reads.
///
/// A rule is written as a PARENTHESISED expression naming its operator first, the form the
/// deployed documents of this feature carry (`(eq $tier "gold")`,
/// `(begins_with $note "mark")`): a context value is named by its key with a `$` in front of
/// it, a literal is written as JSON writes one, and the composite operators take further
/// expressions.
///
/// ```text
/// (eq $tier "gold")                      (ne $tier "ga")
/// (begins_with $note "mark")             (ends_with $note "-end")
/// (contains $note "mark")                (in $region ["eu-west-1", "eu-central-1"])
/// (exists $user_id)                      (gt $age 21)
/// (and (eq $tier "beta") (eq $team "search"))
/// (or (eq $market "jp") (eq $market "kr"))        (not (eq $opt_out "true"))
/// ```
///
/// Nothing else is read: an expression this reader does not understand selects no variant
/// rather than being approximated by one it does.
fn expression(stated: &str) -> Option<VariantRule> {
    let tokens = tokens(stated)?;
    let (rule, rest) = parsed(&tokens, super::MAX_RULE_DEPTH)?;
    rest.is_empty().then_some(rule)
}

/// One piece of a rule expression as it is written.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    /// The parenthesis opening an expression.
    Open,
    /// The parenthesis closing one.
    Close,
    /// The bracket opening a list of literals, and the one closing it.
    OpenList,
    /// See [`Token::OpenList`].
    CloseList,
    /// A value of the request context, named by the key it is held under.
    Key(String),
    /// A literal, or the word naming an operator.
    Word(String),
}

/// `stated` written out as the tokens above, or `None` for text that is not written in them.
fn tokens(stated: &str) -> Option<Vec<Token>> {
    if stated.chars().count() > MAX_RULE_CHARACTERS {
        return None;
    }
    let mut tokens = Vec::new();
    let mut written = stated.chars().peekable();
    while let Some(written_next) = written.next() {
        if tokens.len() > MAX_RULE_TOKENS {
            return None;
        }
        match written_next {
            character if character.is_whitespace() || character == ',' => {}
            '(' => tokens.push(Token::Open),
            ')' => tokens.push(Token::Close),
            '[' => tokens.push(Token::OpenList),
            ']' => tokens.push(Token::CloseList),
            quote @ ('"' | '\'') => {
                let mut value = String::new();
                loop {
                    match written.next()? {
                        '\\' => value.push(written.next()?),
                        closing if closing == quote => break,
                        character => value.push(character),
                    }
                }
                tokens.push(Token::Word(value));
            }
            '$' => {
                let mut key = String::new();
                while written
                    .peek()
                    .is_some_and(|character| !"()[], \t\r\n".contains(*character))
                {
                    key.push(written.next()?);
                }
                if key.is_empty() {
                    return None;
                }
                tokens.push(Token::Key(key));
            }
            character => {
                let mut word = String::from(character);
                while written
                    .peek()
                    .is_some_and(|character| !"()[], \t\r\n".contains(*character))
                {
                    word.push(written.next()?);
                }
                tokens.push(Token::Word(word));
            }
        }
    }
    Some(tokens)
}

/// The rule the LEADING expression of `tokens` states, and the tokens after it — `None` when
/// they do not begin with one this reader reads, or when the composites nest past `budget`.
fn parsed<'a>(tokens: &'a [Token], budget: usize) -> Option<(VariantRule, &'a [Token])> {
    let [Token::Open, Token::Word(operator), rest @ ..] = tokens else {
        return None;
    };
    // A composite names further expressions, each of which spends a level of the budget.
    let composite = |rest: &'a [Token]| -> Option<(Vec<VariantRule>, &'a [Token])> {
        let mut nested = Vec::new();
        let mut rest = rest;
        while rest.first() == Some(&Token::Open) {
            if budget == 0 {
                return None;
            }
            let (rule, after) = parsed(rest, budget - 1)?;
            nested.push(rule);
            rest = after;
        }
        match rest.split_first() {
            Some((Token::Close, after)) if !nested.is_empty() => Some((nested, after)),
            _ => None,
        }
    };
    match operator.to_ascii_lowercase().as_str() {
        "and" => composite(rest).map(|(nested, after)| (VariantRule::All(nested), after)),
        "or" => composite(rest).map(|(nested, after)| (VariantRule::Any(nested), after)),
        "not" => composite(rest).and_then(|(mut nested, after)| {
            (nested.len() == 1).then(|| (VariantRule::negate(nested.remove(0)), after))
        }),
        "exists" => match rest {
            [Token::Key(key), Token::Close, after @ ..] => {
                Some((VariantRule::exists(key.clone()), after))
            }
            _ => None,
        },
        "in" => match rest {
            [Token::Key(key), Token::OpenList, rest @ ..] => {
                let listed = rest.iter().position(|token| *token == Token::CloseList)?;
                let values: Vec<String> = rest[..listed]
                    .iter()
                    .map(|token| match token {
                        Token::Word(value) => Some(value.clone()),
                        _ => None,
                    })
                    .collect::<Option<Vec<String>>>()?;
                match &rest[listed + 1..] {
                    [Token::Close, after @ ..] if !values.is_empty() => {
                        Some((VariantRule::one_of(key.clone(), values), after))
                    }
                    _ => None,
                }
            }
            _ => None,
        },
        operator => {
            // Every other operator this reader reads compares ONE context value with ONE
            // literal, written in either order.
            let (key, value, after) = match rest {
                [Token::Key(key), Token::Word(value), Token::Close, after @ ..] => {
                    (key, value, after)
                }
                [Token::Word(value), Token::Key(key), Token::Close, after @ ..] => {
                    (key, value, after)
                }
                _ => return None,
            };
            let compared = |relation| {
                Some(VariantRule::Compared {
                    key: key.clone(),
                    value: value.trim().parse::<f64>().ok()?,
                    relation,
                })
            };
            let rule = match operator {
                "eq" => VariantRule::equals(key.clone(), value.clone()),
                "ne" => VariantRule::negate(VariantRule::equals(key.clone(), value.clone())),
                "begins_with" | "starts_with" => VariantRule::StartsWith {
                    key: key.clone(),
                    value: value.clone(),
                },
                "ends_with" => VariantRule::EndsWith {
                    key: key.clone(),
                    value: value.clone(),
                },
                "contains" => VariantRule::Contains {
                    key: key.clone(),
                    value: value.clone(),
                },
                "gt" => compared(super::Relation::Greater)?,
                "gte" | "ge" => compared(super::Relation::GreaterOrEqual)?,
                "lt" => compared(super::Relation::Less)?,
                "lte" | "le" => compared(super::Relation::LessOrEqual)?,
                _ => return None,
            };
            Some((rule, after))
        }
    }
}

/// `value` as the modelled `FlagAttributeValue` it is, or `None` for JSON of no type that union
/// carries (`smithy_query(query="shape",shape="FlagAttributeValue")`: `string`, `number`,
/// `boolean`, `stringList`, `numberList`).
pub fn attribute_value(value: &Value) -> Option<FlagAttributeValue> {
    match value {
        Value::String(text) => Some(FlagAttributeValue::String(text.clone())),
        Value::Bool(flag) => Some(FlagAttributeValue::Boolean(*flag)),
        Value::Number(number) => Some(FlagAttributeValue::Number(number.as_f64()?)),
        Value::Array(items) if !items.is_empty() => {
            if items.iter().all(Value::is_string) {
                return Some(FlagAttributeValue::stringList(
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect(),
                ));
            }
            if items.iter().all(Value::is_number) {
                return Some(FlagAttributeValue::numberList(
                    items.iter().filter_map(Value::as_f64).collect(),
                ));
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// A request context of the pairs `entries` names.
    fn context(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a variant that carries no rule matches every context, including the empty one, so a
    /// read that sends no context at all is served that variant — and the flag's own switch and
    /// values are what it answers.
    ///
    /// The rows differ along where the document declares the variant (the definitions half, the
    /// values half, both) and what it carries there.
    #[test]
    fn a_variant_with_no_rule_is_the_default_a_read_without_context_is_served() {
        let documents: Vec<(&str, Value)> = vec![
            (
                "declared on the definitions half",
                ::serde_json::json!({
                    "version": "1",
                    "flags": { "banner": { "name": "banner", "variants": [{ "name": "base" }] } },
                    "values": { "banner": { "enabled": false } },
                }),
            ),
            (
                "declared on the values half",
                ::serde_json::json!({
                    "version": "1",
                    "flags": { "banner": { "name": "banner" } },
                    "values": {
                        "banner": { "enabled": false, "variants": [{ "name": "base" }] },
                    },
                }),
            ),
            (
                "the rule stated as an empty expression",
                ::serde_json::json!({
                    "version": "1",
                    "flags": {
                        "banner": { "name": "banner", "variants": [{ "name": "base", "rule": "" }] },
                    },
                    "values": { "banner": { "enabled": false } },
                }),
            ),
            (
                "the rule stated as null",
                ::serde_json::json!({
                    "version": "1",
                    "flags": {
                        "banner": {
                            "name": "banner",
                            "variants": [{ "name": "base", "rule": Value::Null }],
                        },
                    },
                    "values": { "banner": { "enabled": false } },
                }),
            ),
        ];
        for (case, document) in documents {
            let flags = authored_flags(document.to_string().as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a flag document"));
            let flag = flags
                .iter()
                .find(|flag| flag.key() == "banner")
                .unwrap_or_else(|| panic!("case {case:?}: expected the flag the document declares"));
            let resolved = flag.resolve(&context(&[]));
            assert_eq!(
                (resolved.enabled, resolved.variant.as_deref()),
                (false, Some("base")),
                "case {case:?}: expected the default variant to be served"
            );
        }
    }

    /// RULE: the variants are evaluated IN ORDER and the first whose rule the request context
    /// satisfies is served; a rule this reader cannot read selects nothing.
    ///
    /// The rows span the comparison forms a rule states — equality, inequality, membership,
    /// presence, and the two ways comparisons are joined — beside the contexts that do not
    /// satisfy them and an expression outside the forms read at all.
    #[test]
    fn a_rule_selects_its_variant_for_the_contexts_it_states() {
        let document = ::serde_json::json!({
            "version": "1",
            "flags": {
                "banner": {
                    "name": "banner",
                    "variants": [
                        { "name": "internal", "rule": "(and (eq $tier \"beta\") (eq $team \"search\"))" },
                        { "name": "beta", "rule": "(eq $tier \"beta\")" },
                        { "name": "regional", "rule": "(in $region [\"eu-west-1\", \"eu-central-1\"])" },
                        { "name": "identified", "rule": "(exists $user_id)" },
                        { "name": "held_back", "rule": "(and (ne $market \"jp\") (exists $market))" },
                        { "name": "marked", "rule": "(begins_with $note \"mark\")" },
                        { "name": "senior", "rule": "(gt $age 21)" },
                        { "name": "unreadable", "rule": "(matches $country /eu/)" },
                        { "name": "base" },
                    ],
                },
            },
            "values": { "banner": { "enabled": true } },
        });
        let flags = authored_flags(document.to_string().as_bytes()).expect("a flag document");
        let flag = flags.first().expect("the one flag the document declares");
        // (the case, the context, the variant it is served)
        #[allow(clippy::type_complexity)]
        let rows: Vec<(&str, Vec<(&str, &str)>, &str)> = vec![
            ("no context at all", vec![], "base"),
            ("one key equal", vec![("tier", "beta")], "beta"),
            (
                "two keys equal select the earlier variant",
                vec![("tier", "beta"), ("team", "search")],
                "internal",
            ),
            ("a key with another value", vec![("tier", "ga")], "base"),
            (
                "one of a list of values",
                vec![("region", "eu-central-1")],
                "regional",
            ),
            (
                "a value outside the list",
                vec![("region", "us-east-1")],
                "base",
            ),
            ("a key that is merely present", vec![("user_id", "u-1")], "identified"),
            (
                "an inequality beside a presence",
                vec![("market", "kr")],
                "held_back",
            ),
            ("the key the inequality excludes", vec![("market", "jp")], "base"),
            ("a value with the prefix", vec![("note", "marked-up")], "marked"),
            ("a value without it", vec![("note", "unmarked")], "base"),
            ("a number past the bound", vec![("age", "30")], "senior"),
            ("a number inside it", vec![("age", "18")], "base"),
            ("a value that is no number", vec![("age", "old")], "base"),
            (
                "a context no readable rule reads",
                vec![("country", "eu")],
                "base",
            ),
        ];
        for (case, entries, variant) in rows {
            let resolved = flag.resolve(&context(&entries));
            assert_eq!(
                resolved.variant.as_deref(),
                Some(variant),
                "case {case:?}: expected the variant {variant:?} to be served"
            );
        }
    }

    /// RULE: a variant that states no rule is the flag's DEFAULT whatever position the document
    /// gives it, so a context a ruled variant matches is served that variant and not the default
    /// — and the variants are read whether the document declares them as a list that names each
    /// entry or as a map keyed by variant name.
    #[test]
    fn a_default_variant_never_shadows_a_rule_however_the_document_declares_them() {
        let documents: Vec<(&str, Value)> = vec![
            (
                "a list with the default first",
                ::serde_json::json!({
                    "version": "1",
                    "flags": {
                        "banner": {
                            "name": "banner",
                            "variants": [
                                { "name": "base" },
                                { "name": "beta", "rule": "(eq $tier \"beta\")" },
                            ],
                        },
                    },
                    "values": { "banner": { "enabled": false } },
                }),
            ),
            (
                "a map keyed by variant name",
                ::serde_json::json!({
                    "version": "1",
                    "flags": {
                        "banner": {
                            "name": "banner",
                            "variants": {
                                "base": {},
                                "beta": { "rule": "(eq $tier \"beta\")" },
                            },
                        },
                    },
                    "values": { "banner": { "enabled": false } },
                }),
            ),
        ];
        for (case, document) in documents {
            let flags = authored_flags(document.to_string().as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a flag document"));
            let flag = flags.first().expect("the one flag the document declares");
            for (context_case, entries, variant) in [
                ("no context at all", vec![], "base"),
                ("the context the rule states", vec![("tier", "beta")], "beta"),
                ("another context", vec![("tier", "ga")], "base"),
            ] {
                let resolved = flag.resolve(&context(&entries));
                assert_eq!(
                    resolved.variant.as_deref(),
                    Some(variant),
                    "case {case:?}/{context_case:?}: expected the variant {variant:?}"
                );
            }
        }
    }

    /// RULE: a rule expression this reader cannot read selects NOTHING, so a malformed,
    /// truncated or oversized rule never widens what a flag answers.
    ///
    /// The rows span the ways text can fall outside the forms read: an expression that is not
    /// parenthesised at all, one left unclosed, one whose string literal is unterminated, one
    /// naming an operator this reader does not read, one whose operands are of the wrong shape,
    /// one nested past the bound an evaluation walks, and one longer than a rule may be.
    #[test]
    fn a_rule_this_reader_cannot_read_selects_nothing() {
        let deeply_nested = format!(
            "{}(eq $tier \"gold\"){}",
            "(and ".repeat(super::super::MAX_RULE_DEPTH + 2),
            ")".repeat(super::super::MAX_RULE_DEPTH + 2)
        );
        let oversized = format!("(eq $tier \"{}\")", "g".repeat(MAX_RULE_CHARACTERS));
        let unreadable: Vec<(&str, String)> = vec![
            ("no parentheses at all", "eq $tier gold".to_string()),
            ("an unclosed expression", "(eq $tier \"gold\"".to_string()),
            ("an unterminated literal", "(eq $tier \"gold)".to_string()),
            ("nothing but a parenthesis", "(".to_string()),
            ("an operator this reader does not read", "(matches $tier /g/)".to_string()),
            ("an operator naming no operand", "(eq)".to_string()),
            ("two context values and no literal", "(eq $tier $other)".to_string()),
            ("a numeric comparison with no number", "(gt $age \"old\")".to_string()),
            ("a membership with an empty list", "(in $region [])".to_string()),
            ("a composite with no nested expression", "(and)".to_string()),
            ("a negation of two expressions", "(not (eq $a \"1\") (eq $b \"2\"))".to_string()),
            ("text after the expression", "(eq $tier \"gold\") trailing".to_string()),
            ("a context value named by nothing", "(eq $ \"gold\")".to_string()),
            ("nesting past the bound", deeply_nested),
            ("a rule longer than one may be", oversized),
        ];
        for (case, stated) in unreadable {
            let document = ::serde_json::json!({
                "version": "1",
                "flags": {
                    "banner": {
                        "name": "banner",
                        "variants": [{ "name": "selected", "rule": stated }],
                    },
                },
                "values": { "banner": { "enabled": true } },
            });
            let flags = authored_flags(document.to_string().as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a flag document"));
            let flag = flags.first().expect("the one flag the document declares");
            for entries in [vec![], vec![("tier", "gold")], vec![("age", "30")]] {
                let resolved = flag.resolve(&context(&entries));
                assert_eq!(
                    resolved.variant, None,
                    "case {case:?} with {entries:?}: expected no variant to be selected"
                );
            }
        }
    }

    /// RULE: a document that is not a feature flag authoring document at all is read as none, so
    /// a profile holding such bytes is cached as bytes.
    #[test]
    fn bytes_that_are_not_an_authoring_document_configure_no_flags() {
        for (case, content) in [
            ("a JSON document with neither half", r#"{"limit":7}"#),
            ("a JSON list", "[]"),
            ("text", "\"flags\""),
            ("bytes that are not JSON", "limit = 7"),
        ] {
            assert!(
                authored_flags(content.as_bytes()).is_none(),
                "case {case:?}: expected no flags to be read"
            );
        }
    }

    /// RULE: every attribute value type the modelled union carries survives the reading, and
    /// JSON of no type it carries is left out.
    #[test]
    fn an_attribute_value_is_read_as_the_modelled_union_member_it_is() {
        let document = ::serde_json::json!({
            "version": "1",
            "flags": { "f": { "name": "f" } },
            "values": {
                "f": {
                    "enabled": true,
                    "note": "hi",
                    "count": 3,
                    "ratio": -2.5,
                    "loud": true,
                    "regions": ["eu-west-1", "us-east-1"],
                    "weights": [1.0, 2.5],
                    "nested": { "x": 1 },
                    "mixed": [1, "a"],
                    "nothing": Value::Null,
                    "empty": [],
                },
            },
        });
        let flags = authored_flags(document.to_string().as_bytes()).expect("a flag document");
        let flag = flags.first().expect("one flag");
        let resolved = flag.resolve(&context(&[]));
        let attributes = resolved
            .wire_attributes()
            .expect("the flag carries attribute values");
        for carried in ["note", "count", "ratio", "loud", "regions", "weights"] {
            assert!(
                attributes.contains_key(carried),
                "case {carried:?}: expected the attribute to be carried, got {:?}",
                attributes.keys().collect::<Vec<_>>()
            );
        }
        for left_out in ["nested", "mixed", "nothing", "empty"] {
            assert!(
                !attributes.contains_key(left_out),
                "case {left_out:?}: expected the attribute to be left out, got {:?}",
                attributes.keys().collect::<Vec<_>>()
            );
        }
    }
}
