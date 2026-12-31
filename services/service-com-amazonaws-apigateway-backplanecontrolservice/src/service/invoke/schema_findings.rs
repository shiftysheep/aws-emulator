// SPDX-License-Identifier: CC0-1.0

//! The FINDINGS a payload earns against the `Model`'s JSON Schema, in the words a request
//! validator states them in.
//!
//! A validator reports what it found as a LIST of findings, one per rule the payload broke,
//! and each finding names the rule and the values it was decided from — the bound the schema
//! declares, the type it admits, the properties it requires — and nothing about the schema
//! document itself. The sentences are not written here: they are the ones every emulated
//! service that reports a schema finding states
//! ([`::service_common::validation_message`]), so one rule broken in two services is
//! reported with one wording.
//!
//! A rule class that writer states no sentence for is reported with the evaluator's own
//! finding: a sentence invented per keyword here would be wording no validator produced.

use ::std::collections::BTreeMap;

use super::request_validation::PendingBodyCheck;

/// Emulator resource guard, NOT an AWS limit: how many findings one report states.
///
/// A validator's report holds one finding per LEAF of the evaluation, and the leaves are
/// counted by the PAYLOAD — a large array whose every element breaks the same rule reports one
/// leaf per element — so the list a refusal carries, and the work of wording it, is bounded
/// here rather than by what the request sent. The bound is far above the handful of findings a
/// developer reads a refusal for.
const MAX_STATED_FINDINGS: usize = 32;

/// The findings `failed` reports, as the validator lists them: `[<finding>, <finding>]`.
///
/// The report is a TREE — a rule that failed under a reference or a combinator carries the
/// rule that actually failed beneath it — and what a caller has to change is named by the
/// LEAVES, so the list holds one finding per leaf, in the order the evaluation reports them.
///
/// `instance` is the payload the schema was applied to, which is where a finding that quotes
/// the value it is about reads that value from: the report names the node by its JSON pointer
/// rather than carrying the value itself. `check` is the payload check the schema came from,
/// which a finding decided from the SCHEMA — how many alternatives a choice offers — is
/// resolved against.
pub(super) fn stated_findings(
    failed: &::boon::ValidationError,
    instance: &::serde_json::Value,
    check: &PendingBodyCheck,
) -> String {
    let mut findings: Vec<String> = Vec::new();
    // What the choices of the schema came to, by the schema node each was declared on AND the
    // payload node it was applied to: a choice is decided by BOTH, so a report naming one
    // choice at several places resolves each place once and no place is worded with another's
    // counts.
    let mut choices: BTreeMap<(String, String), Option<(usize, usize)>> = BTreeMap::new();
    // Iterative rather than recursive: the depth of the report follows the nesting of a
    // stored schema and the payload under it, so walking it must not grow the stack with it.
    let mut pending: Vec<&::boon::ValidationError> = vec![failed];
    while let Some(error) = pending.pop() {
        // Bounded by the findings stated rather than by the leaves the payload produced
        // ([`MAX_STATED_FINDINGS`]).
        if findings.len() >= MAX_STATED_FINDINGS {
            break;
        }
        if error.causes.is_empty() {
            let at = error.instance_location.to_string();
            findings.push(finding(
                &error.kind,
                instance.pointer(&at),
                error.schema_url,
                &at,
                check,
                &mut choices,
            ));
        } else {
            // Reversed, so the stack yields the causes in the order the report states them.
            pending.extend(error.causes.iter().rev());
        }
    }
    ::service_common::validation_message::bracketed_findings(&findings)
}

/// The ONE finding stated about the rule `kind` reports, with `node` the payload node that
/// rule was applied to where the report's pointer resolves to one.
///
/// `schema_url` is the schema node the rule was declared on, as the report names it, and
/// `check` holds that schema: together they answer what a rule stated over the SCHEMA needs
/// ([`one_of_counts`]).
fn finding(
    kind: &::boon::ErrorKind,
    node: Option<&::serde_json::Value>,
    schema_url: &str,
    at: &str,
    check: &PendingBodyCheck,
    choices: &mut BTreeMap<(String, String), Option<(usize, usize)>>,
) -> String {
    use ::service_common::validation_message as words;
    match kind {
        // The node's own JSON type beside every type the schema admits.
        ::boon::ErrorKind::Type { got, want } => words::instance_type_mismatch(
            instance_type_name(&got.to_string(), node),
            &want
                .iter()
                .map(|admitted| admitted.to_string())
                .collect::<Vec<String>>(),
        ),
        // The properties the schema requires of the object and the payload left out.
        ::boon::ErrorKind::Required { want } => words::missing_required_properties(want),
        // A number outside a bound the schema declares: the bound as the schema writes it
        // and the value as the payload carried it.
        ::boon::ErrorKind::Maximum { got, want } => {
            words::numeric_above_maximum(&got.to_string(), &want.to_string())
        }
        ::boon::ErrorKind::Minimum { got, want } => {
            words::numeric_below_minimum(&got.to_string(), &want.to_string())
        }
        // A bound the schema declares EXCLUSIVE is a rule of its own — the bound's own value
        // breaks it — so it is stated as one, naming the bound the value had to clear.
        ::boon::ErrorKind::ExclusiveMinimum { want, .. } => {
            words::numeric_not_strictly_above_minimum(&want.to_string())
        }
        ::boon::ErrorKind::ExclusiveMaximum { want, .. } => {
            words::numeric_not_strictly_below_maximum(&want.to_string())
        }
        // A number the schema requires to be a multiple of a divisor: the division the rule
        // is decided by, the value the payload carried over the divisor the schema declares.
        ::boon::ErrorKind::MultipleOf { got, want } => {
            words::division_remainder_not_zero(&got.to_string(), &want.to_string())
        }
        // A string outside a length the schema declares, which quotes the string itself: the
        // report carries the LENGTH it counted, and the string is read off the payload.
        ::boon::ErrorKind::MaxLength { got, want } => match text(node) {
            Some(value) => words::string_too_long(value, *got, bound(*want)),
            None => kind.to_string(),
        },
        ::boon::ErrorKind::MinLength { got, want } => match text(node) {
            Some(value) => words::string_too_short(value, *got, bound(*want)),
            None => kind.to_string(),
        },
        // The expression the schema declares and the string the payload carried.
        ::boon::ErrorKind::Pattern { got, want } => {
            words::pattern_mismatch(want, got.as_ref())
        }
        // The value the payload carried and every value the schema enumerates.
        ::boon::ErrorKind::Enum { want } => match text(node) {
            Some(value) => words::enum_value_not_found(
                value,
                &want
                    .iter()
                    .map(enumerated_value)
                    .collect::<Vec<String>>(),
            ),
            None => kind.to_string(),
        },
        // An array outside the element count the schema declares, which has no scalar
        // rendering to quote: the two counts and no value.
        ::boon::ErrorKind::MaxItems { got, want } => words::array_too_long(*got, bound(*want)),
        ::boon::ErrorKind::MinItems { got, want } => words::array_too_short(*got, bound(*want)),
        // A rule about the array AS A WHOLE, which names neither the repeated element nor
        // where it repeated.
        ::boon::ErrorKind::UniqueItems { .. } => words::array_contains_duplicates(),
        // An object carrying more properties than the schema admits: the count it carries
        // and that maximum.
        ::boon::ErrorKind::MaxProperties { got, want } => {
            words::too_many_properties(*got, bound(*want))
        }
        // ... and the mirror of it, for an object carrying fewer than the schema requires.
        ::boon::ErrorKind::MinProperties { got, want } => {
            words::too_few_properties(*got, bound(*want))
        }
        // An object carrying properties the schema admits no place for — the members no
        // declared property and no `patternProperties` expression covers, which is what
        // `additionalProperties` refuses — named as the instance carried them.
        ::boon::ErrorKind::AdditionalProperties { got } => words::properties_not_allowed(got),
        // An instance that satisfied a schema its own schema EXCLUDES: the rule is the match
        // itself, so the finding reports that and nothing about the value.
        ::boon::ErrorKind::Not => words::instance_matched_excluded_schema(),
        // A property whose presence the schema makes OTHER properties a requirement of, with
        // one of them left out: the property that carries the requirement, the properties its
        // schema requires — read off the stored schema, since the report carries only what is
        // missing ([`required_dependencies`]) — and the ones the instance is missing.
        ::boon::ErrorKind::Dependency { prop, missing } => words::missing_property_dependencies(
            prop,
            &required_dependencies(schema_url, prop, check).unwrap_or_else(|| {
                missing.iter().map(|name| (*name).to_string()).collect()
            }),
            missing,
        ),
        // A CHOICE the node did not satisfy exactly once: how many of the alternatives it
        // satisfied, of how many the schema offers. Neither count is in the report — the
        // evaluation names the first two alternatives that matched and stops there — so both
        // are decided by applying each alternative of that choice to the node
        // ([`one_of_counts`]).
        ::boon::ErrorKind::OneOf(..) => {
            match one_of_counts(schema_url, at, node, check, choices) {
                Some((matched, alternatives)) => {
                    words::instance_matched_not_exactly_one_schema(matched, alternatives)
                }
                None => kind.to_string(),
            }
        }
        other => other.to_string(),
    }
}

/// How many of the alternatives the `oneOf` declared on the schema node `schema_url` the
/// payload node `node` satisfies, and how many alternatives that choice offers — or `None`
/// when the choice cannot be resolved in the stored schema.
///
/// The report names neither count: a JSON Schema evaluation stops at the SECOND alternative
/// that matched, so what it carries is a pair of alternative indices rather than a tally. Both
/// counts are therefore decided here, by applying each alternative of the choice to that node
/// on its own — which is the same work the choice itself is, done over the one node the
/// finding is about rather than over the whole payload.
///
/// Resolved ONCE per (schema node, payload node): `choices` holds what each pairing already
/// came to, so a report naming one choice at several places resolves each of them once — the
/// counts are the choice's over THAT node, and two nodes of one choice need not agree.
fn one_of_counts(
    schema_url: &str,
    at: &str,
    node: Option<&::serde_json::Value>,
    check: &PendingBodyCheck,
    choices: &mut BTreeMap<(String, String), Option<(usize, usize)>>,
) -> Option<(usize, usize)> {
    let node = node?;
    let decided = (schema_url.to_string(), at.to_string());
    if let Some(resolved) = choices.get(&decided) {
        return *resolved;
    }
    let resolved = check.one_of_outcome(schema_pointer(schema_url), node);
    choices.insert(decided, resolved);
    resolved
}

/// The type a finding names the instance's own value by: `reported` as the evaluation reports
/// it, except for a NUMBER the instance carried with no fractional part at all, which is the
/// `integer` of JSON Schema's type vocabulary.
///
/// The vocabulary a finding states a type in distinguishes `integer` from `number`, and the
/// distinction is a property of the VALUE — "an integer … a number with a zero fractional part"
/// — so a payload carrying `3` is of type `integer` where one carrying `3.5` is of type
/// `number`. The evaluation reports the two as one type, so the value the finding is about
/// decides it: a number written with no fractional part or exponent at all is the integral one.
fn instance_type_name<'a>(reported: &'a str, node: Option<&::serde_json::Value>) -> &'a str {
    const NUMBER: &str = "number";
    const INTEGER: &str = "integer";
    let integral = node.is_some_and(|value| value.is_i64() || value.is_u64());
    if reported == NUMBER && integral {
        return INTEGER;
    }
    reported
}

/// The properties the stored schema makes a REQUIREMENT of the property `property` — the
/// entry its `dependencies` keyword holds for that property — in the order the schema
/// declares them, or `None` where the stored schema holds no such list.
///
/// The evaluation's report carries only what the instance is MISSING, while the finding states
/// the whole requirement beside it, so the requirement is read off the same schema document the
/// payload was validated against ([`PendingBodyCheck`]). `schema_url` is the schema node the
/// rule was declared on, as the report names it — the object schema that carries the keyword —
/// so the entry is the one that rule was decided from.
fn required_dependencies(
    schema_url: &str,
    property: &str,
    check: &PendingBodyCheck,
) -> Option<Vec<String>> {
    let document: ::serde_json::Value = ::serde_json::from_str(check.schema_text()).ok()?;
    let pointer = format!("{}/dependencies", schema_pointer(schema_url));
    let declared = document.pointer(&pointer)?.get(property)?.as_array()?;
    Some(
        declared
            .iter()
            .map(|name| match name.as_str() {
                Some(text) => text.to_string(),
                None => name.to_string(),
            })
            .collect(),
    )
}

/// The JSON pointer into the stored schema that `schema_url` names: a schema node is reported
/// as the schema resource's URL with the pointer to that node as its fragment, and the
/// resource's own root node carries no fragment at all (an empty pointer).
fn schema_pointer(schema_url: &str) -> &str {
    match schema_url.split_once('#') {
        Some((_, fragment)) => fragment,
        None => "",
    }
}

/// `node` as a finding quotes a string value, or `None` for a node that is no string (or one
/// the report's pointer resolved to nothing): a finding that quotes a value states the value
/// the payload carried and invents none.
fn text(node: Option<&::serde_json::Value>) -> Option<&str> {
    node?.as_str()
}

/// One enumerated value as a finding lists it: the text of a string value, and the JSON
/// rendering of anything else — the quotes around it are the finding's own
/// ([`::service_common::validation_message::enum_value_not_found`]).
fn enumerated_value(value: &::serde_json::Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

/// A count the report states as a bound, as a finding states it. The counts a schema declares
/// are unsigned and a finding states them as numbers, so one past what a finding can state is
/// stated as the largest it can.
fn bound(declared: usize) -> i64 {
    i64::try_from(declared).unwrap_or(i64::MAX)
}
