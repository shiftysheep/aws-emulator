// SPDX-License-Identifier: CC0-1.0

//! The environment variables a START overrides a project's with: the rule a list of them
//! has to satisfy before the build that would run with it is created.
//!
//! # The rule this module implements
//!
//! An `environmentVariablesOverride` is a LIST of `EnvironmentVariable`s that "override, or
//! add to, the environment variables defined in the build project", and what the build's
//! environment ends up holding is one value per NAME
//! ([`super::merge_environment_variables`]): a list that names one variable twice therefore
//! states two values for one variable, which is not an environment CodeBuild can give a
//! build. It refuses such a request with the modelled `InvalidInputException` and starts no
//! build at all — the rule holds for every operation that takes such a list, since each one
//! would otherwise mint work from an environment it could not resolve.
//!
//! The model expresses none of this (`EnvironmentVariable$name` is a plain required string
//! and `EnvironmentVariables` carries no uniqueness trait), so it is the service's own rule
//! and is stated once here for every operation that takes one.
//!
//! Beside it sits the sentence for the other way a list states an environment a build could not
//! be given: a variable carrying no NAME at all
//! ([`ENVIRONMENT_VARIABLE_NAME_REQUIRED_MESSAGE`]). That one the model DOES express — the
//! member is `@required` and typed `NonEmptyString` — so the constraint walk finds it before any
//! handler runs, and the sentence is stated from the seam that words such a refusal; it lives
//! here so both sentences about one member read as one family.

use crate::ops::types::EnvironmentVariable;

/// What CodeBuild states as the reason an override list names one variable twice, carried
/// by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error: it
/// names the member class at fault and quotes neither the duplicated name nor its position,
/// so every such refusal reads the same and a client can key on it.
pub const DUPLICATE_ENVIRONMENT_VARIABLE_MESSAGE: &str =
    "EnvironmentVariable name cannot be duplicated";

/// What CodeBuild states as the reason a variable of such a list carries no NAME at all,
/// carried by the modelled `InvalidInputException`.
///
/// A build's environment variables are addressed BY NAME — the model marks
/// `EnvironmentVariable$name` `@required` and types it `NonEmptyString`, "The name or key of the
/// environment variable" — so a variable that names nothing names no variable a build could
/// set, whether the request left the member out or carried it empty. Wholly fixed text —
/// recorded behaviour, as the model states no message for the error: it names the structure and
/// the member CodeBuild needs, as the model spells both, and quotes neither the position in the
/// list the variable arrived at nor the value it carried, so every such refusal reads the same
/// and a client can key on it. Stated by the seam that words a request the constraint walk
/// refused (`crate::service`), since the walk answers such a list before any handler runs.
pub const ENVIRONMENT_VARIABLE_NAME_REQUIRED_MESSAGE: &str =
    "EnvironmentVariable name cannot be null or empty";

/// Why `overrides` cannot be a build's environment, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// One rule: no two entries may name the same variable. The names are compared exactly as
/// the request wrote them, because that is what the merge keys by: two spellings that differ
/// in case are two variables to a shell and to this service alike.
#[must_use]
pub fn environment_variables_violation(
    overrides: &[EnvironmentVariable],
) -> Option<&'static str> {
    let mut named = ::std::collections::BTreeSet::new();
    overrides
        .iter()
        .any(|variable| !named.insert(variable.name.as_str()))
        .then_some(DUPLICATE_ENVIRONMENT_VARIABLE_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One variable of an override list, named `name`.
    fn variable(name: &str) -> EnvironmentVariable {
        EnvironmentVariable {
            name: name.to_string(),
            value: "any".to_string(),
            r#type: Some("PLAINTEXT".to_string()),
        }
    }

    /// RULE: an override list may name each variable once; a list that names one twice is
    /// refused with CodeBuild's own sentence, however the repeat is spelled.
    ///
    /// The rows differ along what the rule generalises over: how many entries the list
    /// carries, WHERE the repeat falls, whether the repeated entries carry the same value,
    /// and the near-misses that are two variables rather than one.
    #[test]
    fn an_override_list_names_each_variable_once() {
        // (case, the names the list carries, whether the list is refused)
        let rows: [(&str, &[&str], bool); 8] = [
            ("no overrides at all", &[], false),
            ("one variable", &["PICKED"], false),
            ("two variables of different names", &["PICKED", "OTHER"], false),
            ("the same name twice, adjacent", &["PICKED", "PICKED"], true),
            (
                "the same name twice, apart",
                &["PICKED", "OTHER", "PICKED"],
                true,
            ),
            ("the same name three times", &["P", "P", "P"], true),
            // Two spellings that differ in case are two variables, not one.
            ("names differing in case", &["PICKED", "picked"], false),
            (
                "a name that is a prefix of another",
                &["PICKED", "PICKED_TWICE"],
                false,
            ),
        ];
        for (case, names, refused) in rows {
            let overrides: Vec<EnvironmentVariable> =
                names.iter().map(|name| variable(name)).collect();
            let answer = environment_variables_violation(&overrides);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
            if refused {
                assert_eq!(
                    answer,
                    Some(DUPLICATE_ENVIRONMENT_VARIABLE_MESSAGE),
                    "case {case:?}: expected CodeBuild's own sentence, got {answer:?}"
                );
            }
        }
    }
}
