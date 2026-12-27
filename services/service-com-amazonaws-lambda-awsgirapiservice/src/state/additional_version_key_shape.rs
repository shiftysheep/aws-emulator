// SPDX-License-Identifier: CC0-1.0

//! The constraints a ROUTING WEIGHT's version KEY carries, and the refusal a request naming
//! one outside them gets — the half of an `AdditionalVersionWeights` map's modelled shape no
//! request boundary applies.
//!
//! # Why a handler applies it
//!
//! The framework's constraint walk captures a map entry's key as the path segment for that
//! entry's VALUE and never checks the key against the key shape's own constraints
//! (`vendor/smithy-schema-server/src/constraints.rs`, `write_leaf`: "the key itself is not a
//! constrained leaf"), so every `@length` and `@pattern` the key shape of a map declares has
//! to be applied by the operation that accepts the map; nothing else in the request walk
//! will. It is the same gap [`super::tag_key_shape`] closes for a tag map, over the other map
//! of this model whose key shape is constrained.
//!
//! # What is stated here
//!
//! The key shape's constraints, re-declared once ([`ADDITIONAL_VERSION_PATTERN`] and the two
//! bounds beside it) as the facts the shared map-key mechanism takes
//! ([`super::map_key_shape`]), so the DECISION is the framework's own constraint walk's — the
//! same regular-expression engine and the same character counting a reported member gets — and
//! the sentence is `service-common`'s one wording of a map-key clause.
//!
//! The rule is about the SHAPE of the request, so it is answered the way the boundary walk
//! answers one (a 400 `ValidationException` over the clause, through
//! [`crate::scaffolded::Scaffolded::validation`]) and BEFORE anything is resolved: a key that
//! is no version number names no second version whatever function the request addressed, so
//! the refusal cannot depend on a lookup. Every operation that accepts an
//! `AliasRoutingConfiguration` asks [`additional_version_key_shape_refusal`], so one key
//! cannot be judged two ways.
//!
//! What reaches the rules Lambda has about what a weight MEANS — a second version that is the
//! one the alias already invokes, a version the function never published, an alias on the
//! unpublished version — is a key this shape admits.

use super::*;

/// `AdditionalVersion`'s modelled `@length` minimum, in characters.
///
/// Source: `smithy_query(query="shape", shape="AdditionalVersionWeights,AdditionalVersion")` —
/// `@length(min: 1, max: 1024)` and the `@pattern` below, which is what the
/// `AdditionalVersionWeights` map declares for its key.
const ADDITIONAL_VERSION_MIN_LEN: i64 = 1;

/// `AdditionalVersion`'s modelled `@length` maximum, in characters. See
/// [`ADDITIONAL_VERSION_MIN_LEN`].
const ADDITIONAL_VERSION_MAX_LEN: i64 = 1024;

/// `AdditionalVersion`'s modelled `@pattern`, exactly as the model writes it: a published
/// version NUMBER and nothing else. See [`ADDITIONAL_VERSION_MIN_LEN`] for where it is read
/// from.
const ADDITIONAL_VERSION_PATTERN: &str = r"^[0-9]+$";

/// How a clause about one of these keys names the map it was held in: the
/// `AliasRoutingConfiguration$AdditionalVersionWeights` member as a violation path spells it,
/// which is the same for every operation that takes one.
pub const ADDITIONAL_VERSION_WEIGHTS_MEMBER: &str = "routingConfig.additionalVersionWeights";

/// [`ADDITIONAL_VERSION_MIN_LEN`]/[`ADDITIONAL_VERSION_MAX_LEN`]/[`ADDITIONAL_VERSION_PATTERN`]
/// as the shared map-key mechanism takes them ([`super::map_key_shape`]).
const ADDITIONAL_VERSION: super::map_key_shape::MapKeyShape = super::map_key_shape::MapKeyShape {
    shape_id: "com.amazonaws.lambda#AdditionalVersionWeights$key",
    member_path: ADDITIONAL_VERSION_WEIGHTS_MEMBER,
    min_len: ADDITIONAL_VERSION_MIN_LEN,
    max_len: ADDITIONAL_VERSION_MAX_LEN,
    pattern: ADDITIONAL_VERSION_PATTERN,
};

/// [`ADDITIONAL_VERSION`]'s constraints as the framework's constraint walk reads them.
static ADDITIONAL_VERSION_TRAITS: ::std::sync::LazyLock<::aws_smithy_schema::TraitMap> =
    ::std::sync::LazyLock::new(|| ADDITIONAL_VERSION.traits());

/// The key leaf of an `AdditionalVersionWeights` map, as the member it arrives on: a string
/// shape carrying the key shape's own traits, which is what the walk below runs over.
static ADDITIONAL_VERSION_SCHEMA: ::std::sync::LazyLock<::aws_smithy_schema::Schema> =
    ::std::sync::LazyLock::new(|| ADDITIONAL_VERSION.schema(&ADDITIONAL_VERSION_TRAITS));

/// Whether `key` is inside the shape the model declares for one of these keys, judged by the
/// framework's own constraint walk — the same regular-expression engine and the same character
/// counting a reported member is judged by.
#[must_use]
pub fn is_shaped_additional_version(key: &str) -> bool {
    super::map_key_shape::admits(&ADDITIONAL_VERSION_SCHEMA, key)
}

/// The refusal a request whose `AdditionalVersionWeights` map carries a key outside its
/// modelled shape gets, or `None` when every key is inside it.
///
/// One clause for the MAP member, quoting the map the offending key was held in and listing
/// the whole set of requirements a key of it has — which is what a clause about a map key
/// states, whatever a key got wrong and however many keys got it wrong
/// (`service_common::validation_message::map_key_refusal_quoting`). The expression is rendered
/// the way every other clause this service states renders one
/// (`service_common::validation::unanchored`), so a requirement about a key reads like a
/// requirement about a reported member.
///
/// The map is quoted the way the walk this decision stands in for quotes one, in KEY order and
/// with each WEIGHT written as a floating-point value is written
/// (`service_common::validation_message::float_value_text`, which is also how a clause about
/// one of this map's VALUES quotes it — `crate::service::validation`): that walk reads the
/// BUILT input, where a map keeps no wire order, and the value shape of this map is a double,
/// so a weight sent as `1` is quoted `1.0`. A rendering past the largest value one clause of
/// this service quotes leaves the clause without its value half rather than growing the
/// response with the request.
#[must_use]
pub fn additional_version_key_shape_refusal(
    routing: Option<&AliasRoutingConfiguration>,
) -> Option<String> {
    let weights = routing.and_then(|routing| routing.additional_version_weights.as_ref())?;
    if weights
        .keys()
        .all(|version| is_shaped_additional_version(version))
    {
        return None;
    }
    let mut entries: Vec<(&str, String)> = weights
        .iter()
        .map(|(version, weight)| {
            (
                version.as_str(),
                ::service_common::validation_message::float_value_text(*weight),
            )
        })
        .collect();
    entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
    let quoted = ::service_common::validation::rendered_map_in_key_order_up_to(
        &entries,
        crate::service::LARGEST_QUOTED_VALUE_BYTES,
    );
    Some(ADDITIONAL_VERSION.refusal_quoting(quoted.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: one of these keys is inside its modelled shape when it is 1 to 1024 DIGITS, and
    /// outside it otherwise.
    ///
    /// The rows span what the shape generalises over: a version number of each magnitude, both
    /// `@length` bounds and one past each of them, and the ways a value falls outside the
    /// grammar. None of them is the key the report cited.
    #[test]
    fn a_weight_key_is_judged_by_the_shape_the_model_declares() {
        // (case, the key, whether the shape admits it)
        let rows: &[(&str, String, bool)] = &[
            ("one digit, the length minimum", "1".to_string(), true),
            ("several digits", "4096".to_string(), true),
            ("a leading zero, which the grammar admits", "007".to_string(), true),
            (
                "the length maximum",
                "9".repeat(usize::try_from(ADDITIONAL_VERSION_MAX_LEN).expect("a positive maximum")),
                true,
            ),
            (
                "one character past the length maximum",
                "9".repeat(
                    usize::try_from(ADDITIONAL_VERSION_MAX_LEN).expect("a positive maximum") + 1,
                ),
                false,
            ),
            ("one character under the minimum", String::new(), false),
            ("the unpublished version's own label", "$LATEST".to_string(), false),
            ("an alias name", "live".to_string(), false),
            ("a digit run with a letter in it", "12a".to_string(), false),
            ("a signed number", "-1".to_string(), false),
            ("a decimal", "1.0".to_string(), false),
            ("a digit run with a space", "1 2".to_string(), false),
        ];
        for (case, key, admitted) in rows {
            let shaped = is_shaped_additional_version(key);
            assert_eq!(
                shaped, *admitted,
                "case {case:?}: expected the shape to admit it = {admitted}, got {shaped}"
            );
        }
    }

    /// One row of the refusal table: the case name, the weights the request carried, and the
    /// map the clause quotes (`None` for a request that is not refused at all).
    type RefusalRow<'row> = (&'row str, Option<&'row [(&'row str, f64)]>, Option<&'row str>);

    /// RULE: a map carrying any key outside the shape is refused with one clause at the map
    /// member, quoting the map in key order and listing every requirement a key has; a map
    /// whose keys are all inside it, and a request carrying no routing configuration at all,
    /// are not refused.
    #[test]
    fn the_refusal_states_every_requirement_a_weight_key_has() {
        let requirements = "[Member must have length less than or equal to 1024, Member must \
                            have length greater than or equal to 1, Member must satisfy \
                            regular expression pattern: [0-9]+]";
        let rows: &[RefusalRow<'_>] = &[
            ("no routing configuration at all", None, None),
            ("no weight in it", Some(&[]), None),
            ("a key the shape admits", Some(&[("2", 0.5)]), None),
            (
                "the unpublished version as a key",
                Some(&[("$LATEST", 1.0)]),
                Some("{$LATEST=1.0}"),
            ),
            (
                "an alias name as a key, with a whole-number weight",
                Some(&[("live", 1.0)]),
                Some("{live=1.0}"),
            ),
            (
                "one admitted key beside one outside the shape, quoted in key order",
                Some(&[("3", 0.25), ("$LATEST", 0.75)]),
                Some("{$LATEST=0.75, 3=0.25}"),
            ),
            (
                "two keys outside the shape, stated once",
                Some(&[("live", 0.5), ("$LATEST", 0.5)]),
                Some("{$LATEST=0.5, live=0.5}"),
            ),
        ];
        for (case, weights, quoted) in rows {
            let routing = weights.map(|weights| AliasRoutingConfiguration {
                additional_version_weights: Some(
                    weights
                        .iter()
                        .map(|(version, weight)| ((*version).to_string(), *weight))
                        .collect(),
                ),
            });
            let stated = additional_version_key_shape_refusal(routing.as_ref());
            let expected = quoted.map(|map| {
                format!(
                    "1 validation error detected: Value '{map}' at \
                     '{ADDITIONAL_VERSION_WEIGHTS_MEMBER}' failed to satisfy constraint: Map \
                     keys must satisfy constraint: {requirements}"
                )
            });
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
