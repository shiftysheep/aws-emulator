// SPDX-License-Identifier: CC0-1.0

//! WHERE one produced artifact's bytes are written in the pipeline's artifact store: the
//! object key every reader of that run reports for it.
//!
//! # The rule this module implements
//!
//! An artifact an action produces is written in the pipeline's artifact store under the
//! layout that store uses — the pipeline's own folder, the produced artifact's folder
//! inside it, and a unique object name — so an artifact of one execution never overwrites
//! another's and everything one pipeline wrote is under one prefix.
//!
//! That key is reported through `S3Location$key`, modelled `@length(min: 1, max: 100)`
//! (`smithy_query query="shape" shape="S3Location"`), while `PipelineName` and
//! `ArtifactName` are each modelled `@length(min: 1, max: 100)` on their own: a key built
//! by joining two of those names whole can therefore be more than twice the length of the
//! member it is reported through. So the composition is held to that bound here, where the
//! key is minted and the object is written under it — the SAME key a reader reports and a
//! client fetches, rather than a bound applied by one reader and not another.

use super::random_uuid_v4;

/// The characters the unique part of an artifact-store key is drawn from: the upper- and
/// lower-case letters and the digits, which is the alphabet the CodePipeline artifact
/// store's own object names carry in that position.
const ARTIFACT_KEY_UNIQUE_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// How many of those characters the unique part of an artifact-store key carries: the
/// short, fixed-width name the artifact store writes one produced artifact under.
const ARTIFACT_KEY_UNIQUE_LENGTH: usize = 7;

/// The most characters a composed key may carry: `S3Location$key`'s modelled
/// `@length(min: 1, max: 100)`, the member every reader reports this key through.
const MAX_ARTIFACT_KEY: usize = 100;

/// The artifact-store key one produced artifact's bytes are written to.
///
/// The layout is `<pipeline name>/<artifact name>/<unique id>`, the unique id being
/// [`ARTIFACT_KEY_UNIQUE_LENGTH`] characters of [`ARTIFACT_KEY_UNIQUE_ALPHABET`] — the form
/// that store names an object in — so the objects of one pipeline are under its own prefix
/// and no two runs of one artifact name share a key.
///
/// The two NAMES are what gives way when the key would not fit [`MAX_ARTIFACT_KEY`]: the
/// unique id is kept whole, because it is what keeps one run's object from overwriting
/// another's, and each name keeps as much of itself as the budget allows
/// ([`fitted_names`]). Both names are modelled ASCII
/// (`PipelineName` `^[A-Za-z0-9.@\-_]+$`, `ArtifactName` `^[a-zA-Z0-9_\-]+$`), so a
/// character of either is one character of the key.
pub(super) fn artifact_key(pipeline_name: &str, artifact_name: &str) -> String {
    format!(
        "{}{}",
        artifact_key_prefix(pipeline_name, artifact_name),
        artifact_key_unique_part()
    )
}

/// The part of [`artifact_key`] that is the same for every object written for
/// `artifact_name` of `pipeline_name`: the pipeline's folder and the artifact's folder
/// inside it, closed with the separator the unique object name follows.
///
/// It is the whole key but for that unique name, so every object one artifact of one
/// pipeline is ever written as is under it — which is what lets a credential vended for that
/// artifact be scoped to exactly those objects
/// ([`crate::state::artifact_session::ArtifactScope`]) while the key itself stays unique per
/// production. The two names are fitted here, so the prefix and the keys written under it
/// cannot be composed differently.
pub(crate) fn artifact_key_prefix(pipeline_name: &str, artifact_name: &str) -> String {
    // The two separators and the unique id are what the names share the key with.
    let budget = MAX_ARTIFACT_KEY
        .saturating_sub(ARTIFACT_KEY_UNIQUE_LENGTH)
        .saturating_sub(2);
    let (pipeline, artifact) = fitted_names(pipeline_name, artifact_name, budget);
    format!("{pipeline}/{artifact}/")
}

/// As much of each name as `budget` characters hold: both whole when they fit, and
/// otherwise each name held to its own share of the budget, with whatever the shorter name
/// leaves over going to the longer one.
///
/// Neither name is dropped for the other: a key names the pipeline whose store it is in
/// AND the artifact it holds, so with both names past the budget each keeps half of it.
fn fitted_names(pipeline_name: &str, artifact_name: &str, budget: usize) -> (String, String) {
    let pipeline_length = pipeline_name.chars().count();
    let artifact_length = artifact_name.chars().count();
    if pipeline_length + artifact_length <= budget {
        return (pipeline_name.to_string(), artifact_name.to_string());
    }
    let share = budget / 2;
    let pipeline_kept = pipeline_length.min(budget.saturating_sub(artifact_length).max(share));
    let artifact_kept = artifact_length.min(budget.saturating_sub(pipeline_kept));
    (
        pipeline_name.chars().take(pipeline_kept).collect(),
        artifact_name.chars().take(artifact_kept).collect(),
    )
}

/// The unique part of one artifact-store key: [`ARTIFACT_KEY_UNIQUE_LENGTH`] characters of
/// [`ARTIFACT_KEY_UNIQUE_ALPHABET`], one per byte of a freshly minted identifier
/// ([`random_uuid_v4`]), so two artifacts of one pipeline and one artifact name do not
/// collide.
fn artifact_key_unique_part() -> String {
    // The identifier's hexadecimal digits, two of which make one byte and so one
    // character of the alphabet below.
    let digits: Vec<usize> = random_uuid_v4()
        .chars()
        .filter_map(|digit| digit.to_digit(16))
        .map(|digit| digit as usize)
        .collect();
    let digit_at = |index: usize| digits.get(index).copied().unwrap_or_default();
    (0..ARTIFACT_KEY_UNIQUE_LENGTH)
        .map(|position| {
            let value = digit_at(position * 2) * 16 + digit_at(position * 2 + 1);
            char::from(ARTIFACT_KEY_UNIQUE_ALPHABET[value % ARTIFACT_KEY_UNIQUE_ALPHABET.len()])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name of `length` characters, drawn from what the modelled pattern of a pipeline
    /// name and of an artifact name both allow.
    fn name_of(length: usize) -> String {
        ::std::iter::repeat_n('a', length).collect()
    }

    /// The three parts of a composed key, or `None` when it is not three parts at all.
    fn parts(key: &str) -> Option<(&str, &str, &str)> {
        let mut segments = key.split('/');
        let composed = (segments.next()?, segments.next()?, segments.next()?);
        segments.next().is_none().then_some(composed)
    }

    /// RULE: every object written for one artifact of one pipeline is under the prefix the
    /// scope of a credential vended for that artifact names — the key with its unique object
    /// name taken off — whatever the lengths of the two names.
    ///
    /// The rows differ along the same thing the key's own rule generalises over: the lengths
    /// of the two names, from a pair that fits whole to both of them at their modelled
    /// maximum of 100 characters.
    #[test]
    fn every_key_of_one_artifact_is_under_the_prefix_a_scope_names_it_by() {
        let rows: [(&str, usize, usize); 4] = [
            ("two names that fit whole", 27, 6),
            ("a pipeline name at its modelled maximum", 100, 6),
            ("an artifact name at its modelled maximum", 12, 100),
            ("both names at their modelled maximum", 100, 100),
        ];
        for (case, pipeline_length, artifact_length) in rows {
            let pipeline = name_of(pipeline_length);
            let artifact = name_of(artifact_length);
            let prefix = artifact_key_prefix(&pipeline, &artifact);
            assert!(
                prefix.ends_with('/'),
                "case {case:?}: the prefix is closed with the separator the unique name \
                 follows, got {prefix:?}"
            );
            for production in 0..4 {
                let key = artifact_key(&pipeline, &artifact);
                assert!(
                    key.starts_with(&prefix),
                    "case {case:?}: production {production} of the artifact is under the \
                     prefix, got {key:?} for {prefix:?}"
                );
                assert_eq!(
                    key.len(),
                    prefix.len() + ARTIFACT_KEY_UNIQUE_LENGTH,
                    "case {case:?}: the key is the prefix and the unique object name, got \
                     {key:?} for {prefix:?}"
                );
            }
        }
    }

    /// RULE: every composed key states the pipeline, the artifact and a unique object name,
    /// and fits the length the member reporting it is modelled with — whatever the lengths
    /// of the two names it is built from.
    ///
    /// The rows differ along what the rule generalises over: the lengths of the two names,
    /// from a pair that fits whole to each of them and then both at `PipelineName`'s and
    /// `ArtifactName`'s own modelled maximum of 100 characters.
    #[test]
    fn a_composed_artifact_key_states_both_names_and_fits_the_modelled_length() {
        let rows: [(&str, usize, usize); 5] = [
            ("two names that fit whole", 27, 6),
            ("the longest pair that still fits whole", 85, 6),
            ("a pipeline name at its modelled maximum", 100, 6),
            ("an artifact name at its modelled maximum", 12, 100),
            ("both names at their modelled maximum", 100, 100),
        ];
        for (case, pipeline_length, artifact_length) in rows {
            let pipeline = name_of(pipeline_length);
            let artifact = name_of(artifact_length);
            let key = artifact_key(&pipeline, &artifact);
            assert!(
                (1..=MAX_ARTIFACT_KEY).contains(&key.chars().count()),
                "case {case:?}: the key fits 1..={MAX_ARTIFACT_KEY} characters, got {key:?} \
                 of {} characters",
                key.chars().count()
            );
            let Some((reported_pipeline, reported_artifact, unique)) = parts(&key) else {
                panic!("case {case:?}: the key is pipeline/artifact/unique, got {key:?}");
            };
            assert!(
                !reported_pipeline.is_empty() && pipeline.starts_with(reported_pipeline),
                "case {case:?}: the key names the pipeline whose store holds it, got \
                 {key:?}"
            );
            assert!(
                !reported_artifact.is_empty() && artifact.starts_with(reported_artifact),
                "case {case:?}: the key names the artifact it holds, got {key:?}"
            );
            assert_eq!(
                unique.chars().count(),
                ARTIFACT_KEY_UNIQUE_LENGTH,
                "case {case:?}: the unique part is kept whole, got {unique:?} in {key:?}"
            );
            assert!(
                unique.chars().all(|character| character.is_ascii_alphanumeric()),
                "case {case:?}: the unique part is letters and digits, got {unique:?}"
            );
            // Only a pair the key cannot hold gives anything up: a pair that fits is
            // reported whole, and one that does not fills every character the two names may
            // share, so nothing is given up beyond what the bound takes.
            let budget = MAX_ARTIFACT_KEY - ARTIFACT_KEY_UNIQUE_LENGTH - 2;
            match pipeline_length + artifact_length <= budget {
                true => assert_eq!(
                    (reported_pipeline, reported_artifact),
                    (pipeline.as_str(), artifact.as_str()),
                    "case {case:?}: a key that fits carries both names whole, got {key:?}"
                ),
                false => assert_eq!(
                    reported_pipeline.chars().count() + reported_artifact.chars().count(),
                    budget,
                    "case {case:?}: the two names share every character the key leaves \
                     them, got {key:?}"
                ),
            }
            // ... and the next artifact of the same pipeline and the same name is written
            // somewhere else, which is what the unique part is for.
            assert_ne!(
                artifact_key(&pipeline, &artifact),
                key,
                "case {case:?}: no two produced artifacts share a key"
            );
        }
    }
}
