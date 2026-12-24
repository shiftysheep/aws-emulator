// SPDX-License-Identifier: CC0-1.0

//! What a build project's SOURCES have to say for a build of it to run, and what the source
//! they are decides the project may have.
//!
//! # The rules this module implements
//!
//! A project builds ONE primary source and may be given secondary sources beside it
//! (`secondarySources` -> `ProjectSources`, `@length(0..12)`). A secondary source is
//! ADDRESSED by its own `sourceIdentifier` — "an identifier for this project source", which is
//! what names the directory that source is checked out into
//! (`CODEBUILD_SRC_DIR_<identifier>`), what a `secondarySourceVersions` entry pins a version by
//! and what a buildspec's own sections name one source apart from another. A secondary source
//! carrying none could never be addressed, so CodeBuild stores no project and starts no build
//! with one ([`secondary_sources_violation`]). The model leaves the member optional because
//! the same shape also describes the PRIMARY source, which is addressed by being the primary
//! one, so the combination passes the boundary validator and is refused here.
//!
//! A project's BUILD BADGE is "a publicly accessible URL for your project's build badge",
//! which reports the state of the builds of a branch of the project's repository — so it exists
//! only where the project HAS a repository to report on ([`badge_source_violation`]). A project
//! whose source is an object in a bucket, one that has no input source code at all and one
//! whose source another service manages have none, so CodeBuild refuses a badge for them
//! wherever the flag is set rather than advertising a badge nothing could serve.

use crate::ops::types::ProjectSource;

/// What CodeBuild states as the reason a SECONDARY source carries no identifier, carried by
/// the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error: it
/// names the member at fault and quotes nothing of the request, so every such refusal reads
/// the same and a client can key on it. The sibling rule on a build's secondary output
/// destinations is worded the same way
/// ([`super::SECONDARY_ARTIFACT_IDENTIFIER_REQUIRED_MESSAGE`]).
pub const SECONDARY_SOURCE_IDENTIFIER_REQUIRED_MESSAGE: &str =
    "Invalid input: sourceIdentifier is required for secondary sources";

/// Why `secondary` cannot be a project's secondary sources, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// One rule: every secondary source carries its own `sourceIdentifier` (see this module's
/// header). An identifier of nothing but whitespace names no source either, the way
/// [`super::inline_buildspec_violation`] reads an all-whitespace buildspec as absent.
///
/// Applied wherever secondary sources are ACCEPTED — `CreateProject`, `UpdateProject` and the
/// `secondarySourcesOverride` of the two starts — rather than persisted as a configuration no
/// build could check the source out for.
#[must_use]
pub fn secondary_sources_violation(secondary: &[ProjectSource]) -> Option<&'static str> {
    secondary
        .iter()
        .any(|source| {
            source
                .source_identifier
                .as_deref()
                .is_none_or(|identifier| identifier.trim().is_empty())
        })
        .then_some(SECONDARY_SOURCE_IDENTIFIER_REQUIRED_MESSAGE)
}

/// The `SourceType` values a build badge is NOT supported for: the project's source is an
/// object in a bucket, the project has no input source code at all, or its source settings are
/// another service's ("CODEPIPELINE: The source code settings are specified in the source
/// action of a pipeline in CodePipeline", `ProjectSource$type`).
///
/// A badge reports the state of the builds of a branch of a REPOSITORY, which is what every
/// other `SourceType` names (`smithy_query(query="shape",shape="SourceType")`: CODECOMMIT,
/// GITHUB, GITHUB_ENTERPRISE, GITLAB, GITLAB_SELF_MANAGED and BITBUCKET are the providers AWS
/// publishes build badges for) — these three name none.
const SOURCE_TYPES_WITHOUT_A_BADGE: [&str; 3] = ["S3", "NO_SOURCE", "CODEPIPELINE"];

/// Why a project whose source is `source` may not have the build badge `badge_enabled` asks
/// for, as the message the modelled `InvalidInputException` carries — or `None` when it may.
///
/// The configuration is the one the project CARRIES once the request has been applied, so
/// `CreateProject` asks about the project it would store and `UpdateProject` about the merge of
/// the request onto the stored project: one rule, one wording, whichever call arrived and
/// whichever of the two members the request changed.
#[must_use]
pub fn badge_source_violation(badge_enabled: bool, source: &ProjectSource) -> Option<String> {
    let source_type = source.r#type.trim();
    (badge_enabled && SOURCE_TYPES_WITHOUT_A_BADGE.contains(&source_type)).then(|| {
        // CodeBuild states the rule in one fixed clause whose only variable part is the source
        // type a badge is not supported for, which is read from the source under check rather
        // than written here. Recorded behaviour — the model states no message for the error.
        format!("Build badges are not supported for {source_type} source")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A source of `source_type` carrying `identifier`.
    fn source(source_type: &str, identifier: Option<&str>) -> ProjectSource {
        ProjectSource {
            r#type: source_type.to_string(),
            location: Some("a-bucket/source.zip".to_string()),
            source_identifier: identifier.map(str::to_string),
            ..ProjectSource::default()
        }
    }

    /// RULE: a secondary source is refused unless it carries an identifier of its own, whatever
    /// the source is and however many of them there are.
    ///
    /// The rows differ along what the rule generalises over: how many secondary sources there
    /// are, which of them carries an identifier, an identifier of nothing but whitespace, the
    /// source type, and the empty list.
    #[test]
    fn every_secondary_source_carries_its_own_identifier() {
        // (case, the secondary sources, whether they are refused)
        let rows: Vec<(&str, Vec<ProjectSource>, bool)> = vec![
            ("no secondary source at all", Vec::new(), false),
            (
                "one source carrying an identifier",
                vec![source("S3", Some("extra"))],
                false,
            ),
            (
                "one source carrying none",
                vec![source("S3", None)],
                true,
            ),
            (
                "one source whose identifier is nothing but whitespace",
                vec![source("S3", Some("   "))],
                true,
            ),
            (
                "one source whose identifier is the empty string",
                vec![source("GITHUB", Some(""))],
                true,
            ),
            (
                "three sources, each carrying an identifier",
                vec![
                    source("S3", Some("one")),
                    source("GITHUB", Some("two")),
                    source("CODECOMMIT", Some("three")),
                ],
                false,
            ),
            (
                "three sources, the last carrying none",
                vec![
                    source("S3", Some("one")),
                    source("GITHUB", Some("two")),
                    source("CODECOMMIT", None),
                ],
                true,
            ),
        ];
        for (case, secondary, refused) in rows {
            let violation = secondary_sources_violation(&secondary);
            assert_eq!(
                violation.is_some(),
                refused,
                "case {case:?}: expected the sources to {} refused, got {violation:?}",
                if refused { "be" } else { "not be" }
            );
            if refused {
                assert_eq!(
                    violation,
                    Some(SECONDARY_SOURCE_IDENTIFIER_REQUIRED_MESSAGE),
                    "case {case:?}: expected the one sentence, got {violation:?}"
                );
            }
        }
    }

    /// RULE: a build badge is refused for a project whose source names no repository to report
    /// the state of its builds on, and the refusal names that source type; a project asking for
    /// no badge is refused for no source type at all.
    ///
    /// The rows differ along what the rule generalises over: every `SourceType` the model
    /// declares (`smithy_query(query="shape",shape="SourceType")`), and whether the project
    /// asks for a badge.
    #[test]
    fn a_build_badge_needs_a_source_that_has_one() {
        // Every value of the model's own `SourceType`, with whether a badge is supported for it.
        let types: Vec<(&str, bool)> = crate::ops::types::SOURCE_TYPE_VALUES
            .iter()
            .map(|source_type| {
                (
                    *source_type,
                    !SOURCE_TYPES_WITHOUT_A_BADGE.contains(source_type),
                )
            })
            .collect();
        assert!(
            types.iter().any(|(_, supported)| *supported)
                && types.iter().any(|(_, supported)| !*supported),
            "the model's source types must cover both sides of the rule, got {types:?}"
        );
        for (source_type, supported) in types {
            let source = source(source_type, None);
            let asked = badge_source_violation(true, &source);
            assert_eq!(
                asked.is_none(),
                supported,
                "case {source_type:?}: expected a badge to be {}, got {asked:?}",
                if supported { "accepted" } else { "refused" }
            );
            if !supported {
                assert_eq!(
                    asked,
                    Some(format!("Build badges are not supported for {source_type} source")),
                    "case {source_type:?}: expected the sentence to name the source type, got \
                     {asked:?}"
                );
            }
            let unasked = badge_source_violation(false, &source);
            assert_eq!(
                unasked, None,
                "case {source_type:?}: a project asking for no badge is refused none, got \
                 {unasked:?}"
            );
        }
    }
}
