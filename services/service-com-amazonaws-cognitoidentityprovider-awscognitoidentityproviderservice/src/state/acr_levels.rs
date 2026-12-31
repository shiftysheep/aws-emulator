// SPDX-License-Identifier: CC0-1.0

//! The authentication context class reference (ACR) levels a user pool reports:
//! the four fixed levels every pool has, and the name each one carries.

use super::*;

/// How many ACR levels a user pool has. `AcrConfigurationType` "Defines the
/// custom names that Amazon Cognito reports for the four fixed authentication
/// context class reference (ACR) levels in a user pool. The map is keyed by
/// level, from `Level1` through `Level4`" and is `@length 0..4` keyed by
/// `AcrLevelKeyType`, `@pattern ^Level[1-4]$` (this service's model), so the set
/// of levels is fixed and only their names are configurable.
const ACR_LEVELS: u32 = 4;

/// The key ACR level `level` is reported under: the `Level<n>` form
/// `AcrLevelKeyType` admits.
#[must_use]
pub fn acr_level_key(level: u32) -> String {
    format!("Level{level}")
}

/// The name ACR level `level` carries for a pool that does not override it: "By
/// default, the levels are named `urn:cognito:loa:1` through
/// `urn:cognito:loa:4`, and Amazon Cognito applies the default name to any level
/// that you don't specify" (`CreateUserPool.AcrConfiguration`, this service's
/// model) — fixed text and the level's own number, with nothing from the
/// request in it.
#[must_use]
pub fn default_acr_value(level: u32) -> String {
    format!("urn:cognito:loa:{level}")
}

/// The `AcrConfiguration` a pool is STORED with: all four fixed levels, each
/// named as `requested` names it where it names one and by the service default
/// where it does not.
///
/// A pool always reports a name for every level — the levels are fixed, and a
/// request "can override a subset of the levels"
/// (`CreateUserPool.AcrConfiguration`) — so a request that overrides some of
/// them, or none at all, is stored with the defaults filled in beside what it
/// named, and every read reports the names the pool's `acr` token claim
/// actually carries.
pub fn effective_acr_configuration(
    requested: Option<HashMap<String, AcrLevelConfigType>>,
) -> HashMap<String, AcrLevelConfigType> {
    let mut configuration = requested.unwrap_or_default();
    for level in 1..=ACR_LEVELS {
        configuration
            .entry(acr_level_key(level))
            .or_insert_with(|| AcrLevelConfigType {
                acr_value: default_acr_value(level),
            });
    }
    configuration
}

/// The sentence a pool write naming one ACR name on two levels is refused with.
///
/// Fixed text: it states the requirement and quotes neither the name that
/// collided nor the levels that carry it, so every such refusal carries it in
/// full.
pub const DUPLICATE_ACR_VALUES_MESSAGE: &str =
    "AcrConfiguration values must be unique across all levels.";

/// Whether `configuration` names one ACR level name on more than one level.
///
/// "The name must be unique across all levels in the user pool, including
/// default names" (`AcrLevelConfigType.AcrValue` in this service's model), so
/// the question is asked of the configuration the pool would be STORED with —
/// all four levels, the ones the request left out under their default names
/// ([`effective_acr_configuration`]) — and a request that names one level with
/// the name another level holds BY DEFAULT is as much a collision as one that
/// names two levels the same.
///
/// Both the create and the update path ask this one function, so the two cannot
/// disagree about which configurations are ambiguous.
#[must_use]
pub fn duplicate_acr_values(configuration: &HashMap<String, AcrLevelConfigType>) -> bool {
    let mut named: Vec<&str> = configuration
        .values()
        .map(|level| level.acr_value.as_str())
        .collect();
    let total = named.len();
    named.sort_unstable();
    named.dedup();
    named.len() < total
}

/// Whether `requested` CONFIGURES the ACR level names of a pool — names a level
/// under anything other than the name that level carries by default.
///
/// The levels themselves are fixed and every pool reports a name for each of
/// them ([`effective_acr_configuration`]), so what a request ASKS FOR is a
/// custom name: a request that carries no configuration, an empty one, or one
/// that spells a level's own default name out asks for nothing the service does
/// not do for every pool. That is what the feature-plan gate reads
/// ([`super::feature_plan::pool_feature_plan_refusal`]), exactly as it reads
/// what the other gated members ask for rather than whether they are present.
#[must_use]
pub fn configures_acr_level_names(requested: Option<&HashMap<String, AcrLevelConfigType>>) -> bool {
    let Some(requested) = requested else {
        return false;
    };
    (1..=ACR_LEVELS).any(|level| {
        requested
            .get(&acr_level_key(level))
            .is_some_and(|named| named.acr_value != default_acr_value(level))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The levels one row names, each with the name it gives that level.
    type Overrides = Vec<(u32, &'static str)>;

    /// The configuration naming `overrides`, keyed as `AcrLevelKeyType` spells
    /// the levels.
    fn configuration(overrides: &[(u32, &str)]) -> HashMap<String, AcrLevelConfigType> {
        overrides
            .iter()
            .map(|(level, name)| {
                (
                    acr_level_key(*level),
                    AcrLevelConfigType {
                        acr_value: (*name).to_string(),
                    },
                )
            })
            .collect()
    }

    /// RULE: one ACR name names one level, the default names included, so a
    /// stored configuration that carries a name twice is ambiguous.
    ///
    /// The rows differ along WHICH levels collide, whether the name they collide
    /// on is a custom one or a level's own default, how many levels the request
    /// overrides, and whether anything collides at all.
    #[test]
    fn one_acr_name_names_one_level_across_the_stored_configuration() {
        let rows: Vec<(&str, Overrides, bool)> = vec![
            ("a pool that overrides nothing", vec![], false),
            (
                "a pool that overrides one level with a name of its own",
                vec![(2, "urn:example:acr:two")],
                false,
            ),
            (
                "a level named with another level's default name",
                vec![(2, "urn:cognito:loa:1")],
                true,
            ),
            (
                "a level named with its OWN default name",
                vec![(2, "urn:cognito:loa:2")],
                false,
            ),
            (
                "two levels named the same",
                vec![(1, "urn:example:acr:same"), (3, "urn:example:acr:same")],
                true,
            ),
            (
                "every level overridden with a distinct name",
                vec![
                    (1, "urn:example:acr:1"),
                    (2, "urn:example:acr:2"),
                    (3, "urn:example:acr:3"),
                    (4, "urn:example:acr:4"),
                ],
                false,
            ),
            (
                "every level overridden with one name",
                vec![
                    (1, "urn:example:acr:one"),
                    (2, "urn:example:acr:one"),
                    (3, "urn:example:acr:one"),
                    (4, "urn:example:acr:one"),
                ],
                true,
            ),
            (
                "the last level named with the first level's default",
                vec![(4, "urn:cognito:loa:1")],
                true,
            ),
        ];
        for (case, overrides, duplicated) in rows {
            let stored = effective_acr_configuration(Some(configuration(&overrides)));
            let actual = duplicate_acr_values(&stored);
            assert_eq!(
                actual, duplicated,
                "case {case:?}: expected duplicated = {duplicated}, got {actual} for {stored:?}"
            );
        }
    }

    /// RULE: a request configures the ACR level names only where it names a
    /// level something other than that level's own default name.
    #[test]
    fn only_a_name_beyond_the_defaults_configures_the_acr_levels() {
        let rows: Vec<(&str, Option<Overrides>, bool)> = vec![
            ("no configuration at all", None, false),
            ("an empty configuration", Some(vec![]), false),
            (
                "every level spelled out as its own default",
                Some(vec![
                    (1, "urn:cognito:loa:1"),
                    (2, "urn:cognito:loa:2"),
                    (3, "urn:cognito:loa:3"),
                    (4, "urn:cognito:loa:4"),
                ]),
                false,
            ),
            (
                "one level named something of its own",
                Some(vec![(3, "urn:example:acr:three")]),
                true,
            ),
            (
                "a level named with another level's default",
                Some(vec![(2, "urn:cognito:loa:1")]),
                true,
            ),
        ];
        for (case, overrides, configures) in rows {
            let requested = overrides.map(|overrides| configuration(&overrides));
            let actual = configures_acr_level_names(requested.as_ref());
            assert_eq!(
                actual, configures,
                "case {case:?}: expected configures = {configures}, got {actual}"
            );
        }
    }
}
