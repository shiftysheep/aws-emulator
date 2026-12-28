// SPDX-License-Identifier: CC0-1.0

//! The AUTO-TRACKED lineage of a TRAINING JOB: the lineage entities and the edges this service
//! records itself when a job runs, so the lineage queries report what the job read, what ran it
//! and what it produced without the caller making a single `CreateArtifact` or `AddAssociation`
//! call.
//!
//! SageMaker already records one trial component per job it runs
//! ([`ComAmazonawsSagemakerSagemakerState::record_job_trial_component`]). That component is the
//! RUN's node in the lineage graph, and a job's graph is that node joined to the things the run
//! touched:
//!
//! * one ARTIFACT per distinct Amazon S3 location the job's input channels read, of the data-set
//!   kind, each joined TO the component as having contributed to the run;
//! * one ARTIFACT for the container image the job runs, of the image kind, joined to the
//!   component the same way, because the image is the other thing the run was given; and
//! * one ARTIFACT for the model the run WRITES, of the model kind, joined FROM the component as
//!   what that run produced — for a run that reported writing one.
//!
//! The entities are the SAME records the lineage creates write ([`super::Artifact`],
//! [`super::Association`]) in the same stores, under the same bounds, and through the same
//! writers a deployment's auto-tracking uses
//! ([`ComAmazonawsSagemakerSagemakerState::ensure_lineage_artifact`],
//! [`ComAmazonawsSagemakerSagemakerState::record_lineage_edge`]), so every lineage reader — the
//! listings, `DescribeArtifact`, `QueryLineage`, `DeleteAssociation` — sees an auto-tracked
//! entity exactly as it sees one a caller created, and a thing two jobs read is ONE node both
//! their runs are joined to rather than a copy each.

use super::*;

/// The `ArtifactType` of the artifact that stands for a DATA SET a run reads.
///
/// A run's upstream graph answers "which data and which image produced this model", so the kinds
/// of thing it was given are told apart by the artifact's own type — `ArtifactType` is a free
/// `String256`, and this is the word the lineage documentation uses for the data a job trains
/// on, beside [`IMAGE_ARTIFACT_TYPE`] for the container that runs it and
/// [`MODEL_ARTIFACT_TYPE`] for what it fits.
pub const DATA_SET_ARTIFACT_TYPE: &str = "DataSet";

/// The edge a trial component has to what its run WROTE: "Produced - The source generated the
/// destination" (`AddAssociation$AssociationType`), which is what the run did to the model
/// artifact.
pub const EDGE_PRODUCED: &str = "Produced";

/// What one training job's run touched, in the order the job names it and with no URI repeated:
/// the Amazon S3 locations its channels read, the image it runs and the model it WROTE.
///
/// Resolved from the job's own record, so the locations are the ones the request named — the
/// same strings `ListArtifacts(SourceUri=…)` is asked about — rather than a normalisation of
/// them, and the model is the object the RUN reported writing rather than the location a job
/// whose run has not produced one would write to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrainingJobSources {
    /// Every distinct Amazon S3 location the job's input channels read.
    pub inputs: Vec<String>,
    /// The container image the run runs, for a job whose algorithm names one.
    pub image: Option<String>,
    /// The model object the run WROTE (`ModelArtifacts$S3ModelArtifacts`), and `None` until a
    /// run has reported writing one: a run that failed, was stopped or has not reported
    /// produced no model for an artifact to stand for.
    pub model_artifact: Option<String>,
}

/// What the training job `job` read, ran and wrote.
///
/// A channel whose data lives somewhere other than Amazon S3 names no location to stand for, so
/// it contributes no artifact; two channels reading ONE location stand for it once, not twice.
#[must_use]
pub fn training_job_sources(job: &TrainingJob) -> TrainingJobSources {
    let mut inputs: Vec<String> = Vec::new();
    for channel in job.request.input_data_config.iter().flatten() {
        let Some(source) = channel.data_source.s3_data_source.as_ref() else {
            continue;
        };
        if !inputs.iter().any(|held| held == &source.s3_uri) {
            inputs.push(source.s3_uri.clone());
        }
    }
    TrainingJobSources {
        inputs,
        image: job
            .image
            .as_ref()
            .map(|image| image.specified_image.clone()),
        // The object the run reported writing, which is also what the job reports as its model
        // artifact once the clock reveals its outcome.
        model_artifact: match job.run.as_ref() {
            Some(TrainingRunOutcome::Completed {
                model_artifacts, ..
            }) => Some(model_artifacts.clone()),
            _ => job.model_artifacts.clone(),
        },
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Record the lineage of the training job `job_name`: the artifacts of what its run reads
    /// and writes, and the edges joining them to the trial component that stands for the run.
    ///
    /// Called by the create that ACCEPTED the job, once its run has reported: the graph exists
    /// because the job does, so a later read neither adds nor changes an entity. A job this
    /// account does not hold, or one with no trial component to join to, has no graph of its own
    /// and nothing is written for it.
    ///
    /// Every store it writes keeps its own bound ([`ARTIFACT_QUOTA`], [`ASSOCIATION_QUOTA`]): an
    /// entity that does not fit is not written, and the job is NOT refused for it — the call is
    /// about the job.
    pub fn track_training_job_lineage(
        &mut self,
        region: &str,
        job_name: &str,
        created_by: &UserContext,
        now: SystemTime,
    ) -> TrackedLineage {
        let mut tracked = TrackedLineage::default();
        let Some(sources) = self.training_jobs.get(job_name).map(training_job_sources) else {
            return tracked;
        };
        let component_arn = self
            .trial_components
            .get(&entity_key(&job_trial_component_name(
                job_name,
                TRAINING_JOB_TRACKING,
            )))
            .map(|component| component.arn.clone());
        let Some(component_arn) = component_arn else {
            return tracked;
        };
        // A lineage entity belongs to the Region's default lineage group, and SageMaker models
        // no `CreateLineageGroup`: whichever call puts the first entity in it materialises it,
        // exactly as the lineage-entity creates do.
        if let Some(group_arn) =
            self.ensure_lineage_group(region, &default_lineage_group_name(region), now)
        {
            tracked.created_arns.push(group_arn);
        }

        // What the run was GIVEN: the data it reads and the container that runs it, each joined
        // to the run as having contributed to it.
        let upstream: Vec<(&str, String)> = sources
            .inputs
            .iter()
            .map(|uri| (DATA_SET_ARTIFACT_TYPE, uri.clone()))
            .chain(
                sources
                    .image
                    .iter()
                    .map(|uri| (IMAGE_ARTIFACT_TYPE, uri.clone())),
            )
            .collect();
        for (artifact_type, uri) in upstream {
            if let Some(artifact_arn) =
                self.ensure_lineage_artifact(region, artifact_type, &uri, now, &mut tracked)
            {
                self.record_lineage_edge(
                    &artifact_arn,
                    &component_arn,
                    EDGE_CONTRIBUTED_TO,
                    created_by,
                    now,
                );
            }
        }

        // What the run PRODUCED: the model object it wrote, joined FROM the run. A run that
        // produced none — one that failed, was stopped, or has not reported — stands up no model
        // artifact and is joined to nothing downstream, because there is no object for such an
        // artifact to stand for.
        let Some(written) = sources.model_artifact.as_deref() else {
            return tracked;
        };
        if let Some(model_arn) =
            self.ensure_lineage_artifact(region, MODEL_ARTIFACT_TYPE, written, now, &mut tracked)
        {
            self.record_lineage_edge(&component_arn, &model_arn, EDGE_PRODUCED, created_by, now);
        }
        tracked
    }
}
