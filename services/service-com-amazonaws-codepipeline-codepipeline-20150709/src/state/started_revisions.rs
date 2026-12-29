// SPDX-License-Identifier: CC0-1.0

//! What an execution REPORTS about the revisions it was started for.
//!
//! An execution is started FOR a particular revision of each of its sources: the start
//! resolves what each source holds at that instant
//! ([`driver::resolved_source_revisions`](super::driver::resolved_source_revisions)), and
//! `PipelineExecutionSummary$sourceRevisions` is "a list of the source artifact revisions
//! for this pipeline execution" — the revisions it RAN ON, which a caller correlates the
//! execution with the artifact version it built by. So they are reported from the moment
//! the execution exists rather than from the moment its source action gets to run: an
//! execution still in flight, one parked behind a stage it cannot enter, and one that was
//! superseded before it read its source all report the revision they were started for.
//!
//! One projection for every call that starts an execution — the request that asks for one
//! and the event of the pipeline that owes one — so neither can report the revisions the
//! other's way.

use std::collections::BTreeMap;

use super::driver::StartedSourceRevision;
use crate::ops::types::{SourceRevision, SourceRevisionOverride};

/// The `sourceRevisions` an execution carries from its start: the revisions `overrides`
/// STATE for its actions, beside the ones the start RESOLVED from the sources themselves.
///
/// A start that states the revision for an action has already settled it, so that value is
/// the revision in force for the action and the resolved one is not reported beside it; a
/// source the start asked and found with no revision at all has none to report. What the
/// provider SAYS a revision is travels with it when the start resolved that same revision
/// from the source ([`StartedSourceRevision::revision_summary`]).
pub fn started_source_revisions(
    started: &[StartedSourceRevision],
    overrides: &[SourceRevisionOverride],
) -> Vec<SourceRevision> {
    overrides
        .iter()
        // `SourceRevisionOverride` carries a `revisionType` naming what kind of revision
        // the value is (a commit id, an object version); the `SourceRevision` the reads
        // report models only the revision itself, so the override's value becomes the
        // reported revision id. What the value PINS is decided by that type, which is why
        // the overrides themselves are kept on the execution.
        .map(|source_override| SourceRevision {
            action_name: source_override.action_name.clone(),
            revision_id: Some(source_override.revision_value.clone()),
            revision_summary: started
                .iter()
                .find(|resolved| {
                    resolved.action_name == source_override.action_name
                        && resolved.revision_id.as_deref()
                            == Some(source_override.revision_value.as_str())
                })
                .and_then(|resolved| resolved.revision_summary.clone()),
            // "The commit ID for the artifact revision. For artifacts stored in GitHub or
            // CodeCommit repositories, the commit ID is linked to a commit details page"
            // (`SourceRevision$revisionUrl`): no page of this emulator's own answers for
            // one, so none is reported.
            revision_url: None,
        })
        .chain(
            started
                .iter()
                .filter(|resolved| {
                    !overrides.iter().any(|source_override| {
                        source_override.action_name == resolved.action_name
                    })
                })
                .filter_map(|resolved| {
                    Some(SourceRevision {
                        action_name: resolved.action_name.clone(),
                        revision_id: Some(resolved.revision_id.clone()?),
                        revision_summary: resolved.revision_summary.clone(),
                        revision_url: None,
                    })
                }),
        )
        .collect()
}

/// The revision ONE artifact carries from the execution's start, as the provider that
/// holds it describes it.
///
/// Both facts travel together because both are reported: `ArtifactRevision$revisionId` is
/// "the revision ID of the artifact" and `ArtifactRevision$revisionSummary` is "summary
/// information about the most recent revision of the artifact … for Amazon S3 buckets or
/// actions, the user-provided content of a `codepipeline-artifact-revision-summary` key
/// specified in the object metadata" — the same summary the start already read off the
/// source ([`StartedSourceRevision::revision_summary`]), so a reader is told what the
/// revision IS whether it asks before or after the action that produces the artifact ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedArtifactRevision {
    /// The revision itself: an S3 object version, a commit id, an image digest.
    pub revision_id: String,
    /// What the provider says this revision is, when it says anything.
    pub revision_summary: Option<String>,
}

/// Which ARTIFACT each revision the start resolved belongs to, keyed by
/// `OutputArtifact$name`.
///
/// That is what lets the execution report the revision it is running before the action
/// that produces the artifact from it has run.
pub fn started_artifact_revisions(
    started: &[StartedSourceRevision],
) -> BTreeMap<String, StartedArtifactRevision> {
    started
        .iter()
        .flat_map(|resolved| {
            let revision = resolved
                .revision_id
                .clone()
                .map(|revision_id| StartedArtifactRevision {
                    revision_id,
                    revision_summary: resolved.revision_summary.clone(),
                });
            resolved
                .artifact_names
                .iter()
                .filter_map(move |name| Some((name.clone(), revision.clone()?)))
        })
        .collect()
}
