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
//! A `secondarySourceVersions` entry is the OTHER side of that addressing: a
//! `ProjectSourceVersion` is "A source identifier and its corresponding version", so the
//! identifier it carries has to be the identifier of a secondary source the project holds, and
//! no two entries may carry the same one. An entry naming any other identifier is the version OF
//! NOTHING, and two naming one source state two versions for it, so CodeBuild refuses both
//! ([`secondary_source_version_pairing_violation`]) rather than storing a configuration no build
//! could check out.
//!
//! A project's BUILD BADGE is "a publicly accessible URL for your project's build badge",
//! which reports the state of the builds of a branch of the project's repository — so it exists
//! only where the project HAS a repository to report on ([`badge_source_violation`]). A project
//! whose source is an object in a bucket, one that has no input source code at all and one
//! whose source another service manages have none, so CodeBuild refuses a badge for them
//! wherever the flag is set rather than advertising a badge nothing could serve.
//!
//! A batch build's `batchReportMode` is the same kind of setting: it "specifies how build
//! status reports are sent to the source provider for the batch build", and the model
//! documents it as used only where "your project is configured to report build statuses to the
//! source provider" — so it exists only where the source REPORTS those statuses
//! ([`batch_report_mode_violation`]). A configuration naming one for a source that reports
//! nothing asks for reports that would be sent nowhere, so CodeBuild refuses it wherever the
//! member is set rather than storing a mode nothing acts on.

use crate::ops::types::{ProjectSource, ProjectSourceVersion};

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

/// What CodeBuild states as the reason a secondary source VERSION names an identifier no
/// secondary source of the project carries, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error: it
/// names the kind of identifier at fault and quotes neither the identifier the entry carried
/// nor the position it arrived at, so every such refusal reads the same and a client can key on
/// it. Worded like the sibling rules on this member family
/// ([`SECONDARY_SOURCE_IDENTIFIER_REQUIRED_MESSAGE`]).
pub const SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE: &str =
    "Invalid input: secondary source identifier does not exist";

/// What CodeBuild states as the reason two secondary source VERSIONS name one and the same
/// source, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text, worded like the sentence above and withholding the same: the identifier
/// that was named twice is not quoted, so every such refusal reads the same. Recorded behaviour
/// — the model states no message for the error, and none of this is expressible in it
/// (`ProjectSecondarySourceVersions` carries no uniqueness trait), which is why the rule is the
/// service's own, stated here beside the pairing rule it belongs to.
pub const DUPLICATE_SECONDARY_SOURCE_VERSION_MESSAGE: &str =
    "Invalid input: duplicate secondary source identifier";

/// Why the secondary source versions identified by `versions` cannot be the versions of the
/// secondary sources identified by `sources`, as the message the modelled
/// `InvalidInputException` carries — or `None` when they can.
///
/// Two rules, both of the ONE pairing a version states (see this module's header):
///
/// * every version names a secondary source the configuration HOLDS, so each identifier in
///   `versions` has to be one of `sources` — an entry naming any other is the version of
///   nothing;
/// * no two versions name the SAME source, because each states the version that one source is
///   pinned at and two of them state two versions for one source, which is no configuration a
///   build could check out — the rule a build's environment variables are held to as well
///   (`super::DUPLICATE_ENVIRONMENT_VARIABLE_MESSAGE`).
///
/// Identifiers are compared exactly as they were written, because that is how a source is
/// addressed everywhere else — the directory a source is checked out into and the buildspec
/// section that names it both carry the identifier verbatim.
///
/// Asked of the configuration in force once the request has been applied, so `CreateProject`
/// asks about the project it would store, `UpdateProject` about the merge of the request onto
/// the stored project, and the starts about the sources the build they would start checks out.
/// A version list with nothing in it names nothing, and so breaks neither rule.
#[must_use]
pub fn secondary_source_version_pairing_violation(
    versions: &[&str],
    sources: &[&str],
) -> Option<&'static str> {
    if versions.iter().any(|identifier| !sources.contains(identifier)) {
        return Some(SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE);
    }
    let mut named = ::std::collections::BTreeSet::new();
    versions
        .iter()
        .any(|identifier| !named.insert(*identifier))
        .then_some(DUPLICATE_SECONDARY_SOURCE_VERSION_MESSAGE)
}

/// [`secondary_source_version_pairing_violation`] asked of the structures a request carries
/// rather than of the identifiers alone: the versions the configuration states and the secondary
/// sources it holds.
///
/// The one reading the HANDLERS use, so each of them states the rule the same way; the seam that
/// words a request the constraint walk refused reads the identifiers off the request itself
/// (`crate::service`) and asks the rule above, since no input is built for it.
#[must_use]
pub fn secondary_source_versions_violation(
    versions: &[ProjectSourceVersion],
    sources: &[ProjectSource],
) -> Option<&'static str> {
    let named: Vec<&str> = versions
        .iter()
        .map(|version| version.source_identifier.as_str())
        .collect();
    let declared: Vec<&str> = sources
        .iter()
        .filter_map(|source| source.source_identifier.as_deref())
        .collect();
    secondary_source_version_pairing_violation(&named, &declared)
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

/// What CodeBuild states as the reason a batch build configuration may not say how its build
/// statuses are reported, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error. It
/// names the setting at fault and the project setting that is missing, as the console labels
/// the source member that carries it, and quotes nothing of the request, so every such refusal
/// reads the same and a client can key on it.
pub const BATCH_REPORT_MODE_NEEDS_STATUS_REPORTING_MESSAGE: &str =
    "Cannot override batch report mode when 'Report build statuses to source provider when \
     your builds start and finish' is not selected";

/// Why a batch build configuration may not state `batch_report_mode` for a project whose
/// source is `source`, as the message the modelled `InvalidInputException` carries — or `None`
/// when it may.
///
/// One rule: the mode says how the statuses of a batch's builds are REPORTED to the source
/// provider, so it belongs only to a source configured to report them
/// (`ProjectSource$reportBuildStatus` — "set to true to report the status of a build's start and
/// finish to your source provider"), which a source that does not set it does not do. A
/// configuration naming no mode is held to nothing: the member is optional, and a value of
/// nothing but whitespace names no mode either (the reading
/// [`secondary_sources_violation`] gives an identifier).
///
/// The configuration is the one in force once the request has been applied, so `CreateProject`
/// asks about the project it would store, `UpdateProject` about the merge of the request onto
/// the stored project — whichever of the two members that request changed — and
/// `StartBuildBatch` about the configuration and the source the batch it would start runs
/// with.
#[must_use]
pub fn batch_report_mode_violation(
    batch_report_mode: Option<&str>,
    source: &ProjectSource,
) -> Option<&'static str> {
    let states_a_mode = batch_report_mode.is_some_and(|mode| !mode.trim().is_empty());
    let reports_statuses = source.report_build_status.unwrap_or(false);
    (states_a_mode && !reports_statuses).then_some(BATCH_REPORT_MODE_NEEDS_STATUS_REPORTING_MESSAGE)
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

    /// RULE: a batch build configuration may state how its build statuses are reported only
    /// where the project's source is configured to report them, and a configuration naming no
    /// mode is refused for no source at all.
    ///
    /// The rows differ along what the rule generalises over: each `BatchReportModeType` value
    /// (`smithy_query(query="shape",shape="BatchReportModeType")`: REPORT_INDIVIDUAL_BUILDS |
    /// REPORT_AGGREGATED_BATCH), a mode of nothing but whitespace, no mode at all, and each
    /// setting of the source member the rule reads — reporting, not reporting, and unset.
    #[test]
    fn a_batch_report_mode_needs_a_source_that_reports_build_statuses() {
        // The model's own values, plus the forms a value takes around the boundary.
        let modes: Vec<(Option<&str>, bool)> = crate::ops::types::BATCH_REPORT_MODE_TYPE_VALUES
            .iter()
            .map(|mode| (Some(*mode), true))
            .chain([(Some("   "), false), (Some(""), false), (None, false)])
            .collect();
        assert!(
            modes.iter().filter(|(_, states)| *states).count() >= 2,
            "the model's batch report modes must cover more than one value, got {modes:?}"
        );
        // (how the source answers the reporting question, whether it reports statuses)
        let sources: [(Option<bool>, bool); 3] =
            [(Some(true), true), (Some(false), false), (None, false)];
        for (mode, states_a_mode) in modes {
            for (report_build_status, reports) in sources {
                let source = ProjectSource {
                    report_build_status,
                    ..source("GITHUB", Some("primary"))
                };
                let stated = batch_report_mode_violation(mode, &source);
                let refused = states_a_mode && !reports;
                assert_eq!(
                    stated.is_some(),
                    refused,
                    "case mode {mode:?} / reportBuildStatus {report_build_status:?}: expected \
                     the configuration to {} refused, got {stated:?}",
                    if refused { "be" } else { "not be" }
                );
                if refused {
                    assert_eq!(
                        stated,
                        Some(BATCH_REPORT_MODE_NEEDS_STATUS_REPORTING_MESSAGE),
                        "case mode {mode:?} / reportBuildStatus {report_build_status:?}: \
                         expected CodeBuild's one sentence, got {stated:?}"
                    );
                }
            }
        }
    }
}
