// SPDX-License-Identifier: CC0-1.0

//! The network-migration JOB concern of this service's state: the jobs a `Start*`
//! operation of the network-migration pipeline records against an execution, and the
//! refusals those operations word.
//!
//! A job is the unit of work one pipeline stage runs for one execution. It is recorded
//! when the stage is started and carries the instant the work it runs is due to have
//! finished, so its status is READ from the stored instants rather than from a timer:
//! two reads of the same job at the same instant answer the same status, and nothing
//! has to run to move it on.

use std::time::{Duration, SystemTime};

use super::*;
use crate::ops::types::{NetworkMigrationAnalysisJobDetails, NetworkMigrationAnalysisResult};

/// The most network migration mapping jobs this store holds at a time — per account AND
/// in total.
///
/// The emulator's own bound on the mapping-job growth site, not a claim about any AWS
/// quota: the same reasoning as [`APPLICATION_QUOTA`]. Whatever records a job checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::network_migration_mapping_job_store_is_full`]
/// before minting anything and refuses past it with the modelled
/// `ServiceQuotaExceededException`, so the record count cannot be grown past the bound
/// by varying the request's account.
pub const NETWORK_MIGRATION_MAPPING_JOB_QUOTA: usize = 1_000;

/// How long the mapping work a job runs takes before the clock owes its completion.
///
/// The emulator's own span for a transition it owes rather than a figure AWS documents:
/// a real mapping run takes as long as the source export takes. It is never zero, so a
/// caller that reads the job straight after starting it still sees the work running.
pub const MAPPING_JOB_DURATION: Duration = Duration::from_secs(3);

/// The most network migration analysis jobs this store holds at a time — per account
/// AND in total.
///
/// The emulator's own bound on the analysis-job growth site, the same reasoning as
/// [`NETWORK_MIGRATION_MAPPING_JOB_QUOTA`]: whatever records an analysis job checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::network_migration_analysis_job_store_is_full`]
/// before minting anything and refuses past it with the modelled
/// `ServiceQuotaExceededException`.
pub const NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA: usize = 1_000;

/// How long the analysis work a job runs takes before the clock owes its completion.
///
/// The emulator's own span for a transition it owes rather than a figure AWS documents,
/// exactly as [`MAPPING_JOB_DURATION`] is, and never zero: a caller that reads the job
/// straight after starting it still sees the work running.
pub const ANALYSIS_JOB_DURATION: Duration = Duration::from_secs(3);

/// How the service names the stage's work a mapping job runs, in the refusals a job in
/// flight words.
pub const MAPPING_JOB_KIND: &str = "mapping";

/// How the service names the stage's work an analysis job runs, likewise.
pub const ANALYSIS_JOB_KIND: &str = "analysis";

/// The `AnalyzerType` an analysis run analyses with: the model declares exactly one
/// (`smithy_query(query="shape",shape="AnalyzerType")` → `REACHABILITY_ANALYZER`), so a
/// run analyses with that one and every result it produces names it.
pub const ANALYZER_TYPE_REACHABILITY: &str = analyzer_type("REACHABILITY_ANALYZER");

/// The `NetworkMigrationAnalysisResultStatus` a result carries while the run that
/// produces it is still running, taken from the model's own generated value list.
pub const ANALYSIS_RESULT_STATUS_STARTED: &str = analysis_result_status("STARTED");

/// The `NetworkMigrationAnalysisResultStatus` a result carries once that run's completion
/// is owed, likewise.
pub const ANALYSIS_RESULT_STATUS_SUCCEEDED: &str = analysis_result_status("SUCCEEDED");

/// The `analysisResult` a result reports once its run has finished: the empty list of
/// findings, the form this service reports a job's detail entries in
/// ([`NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS`]).
///
/// A run this emulator carried to its due instant analysed the plan without raising a
/// finding, and prose about connectivity nothing measured would be a claim rather than a
/// finding, so the findings a completed run reports are none.
pub const NETWORK_MIGRATION_ANALYSIS_NO_FINDINGS: &str = NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS;

/// The `AnalyzerType` value the model spells `wanted`, resolved at compile time against
/// `ops::types::ANALYZER_TYPE_VALUES` exactly as [`network_migration_job_status`] is: a
/// name the model does not declare is a compile error, not a wire value no client would
/// recognise.
const fn analyzer_type(wanted: &str) -> &str {
    declared(crate::ops::types::ANALYZER_TYPE_VALUES, wanted)
}

/// The `NetworkMigrationAnalysisResultStatus` value the model spells `wanted`, likewise.
const fn analysis_result_status(wanted: &str) -> &str {
    declared(
        crate::ops::types::NETWORK_MIGRATION_ANALYSIS_RESULT_STATUS_VALUES,
        wanted,
    )
}

/// The entry of `declared` that spells `wanted`, resolved at compile time.
const fn declared(declared: &[&'static str], wanted: &str) -> &'static str {
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such value")
}

/// One job of the network-migration pipeline that is still running at a given instant:
/// which stage's work it runs ([`MAPPING_JOB_KIND`], [`ANALYSIS_JOB_KIND`]) and its id.
///
/// What the work-in-flight checks answer, so a caller of them words its refusal without
/// knowing which of the per-stage job stores the job came from.
#[derive(Debug, Clone)]
pub struct JobInFlight {
    pub kind: &'static str,
    pub job_id: String,
}


/// The `NetworkMigrationJobStatus` a job carries while the work it runs is still due,
/// taken from the model's own generated value list.
pub const NETWORK_MIGRATION_JOB_STATUS_STARTED: &str = network_migration_job_status("STARTED");

/// The `NetworkMigrationJobStatus` a job's step carries while the run has not reached it,
/// likewise.
pub const NETWORK_MIGRATION_JOB_STATUS_PENDING: &str = network_migration_job_status("PENDING");

/// The `NetworkMigrationJobStatus` a job carries once the work it runs is due to have
/// finished, likewise.
pub const NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED: &str = network_migration_job_status("SUCCEEDED");

/// The `NetworkMigrationJobStatus` value the model spells `wanted`, resolved at compile
/// time against `ops::types::NETWORK_MIGRATION_JOB_STATUS_VALUES` (generated from the
/// Smithy model), exactly as [`super::VALIDATION_FIELD_FAILED`] is: a name the model does
/// not declare is a compile error, not a wire value no client would recognise.
const fn network_migration_job_status(wanted: &str) -> &str {
    let declared = crate::ops::types::NETWORK_MIGRATION_JOB_STATUS_VALUES;
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such NetworkMigrationJobStatus")
}

/// The `statusDetails` a job reports when its run had nothing to report: the empty list of
/// detail entries, which is what that member carries them as — a job that ran to its due
/// instant without incident has none.
pub const NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS: &str = "[]";

/// One stored network migration mapping job: the mapping run `StartNetworkMigrationMapping`
/// recorded for one execution of one definition.
///
/// The status is NOT stored: it follows from [`Self::completes_at`], the instant the
/// clock owes this job's completion at, so no read has to move it on and two reads at
/// the same instant answer the same status.
#[derive(Debug, Clone)]
pub struct NetworkMigrationMappingJob {
    pub job_id: String,
    /// The execution this job runs a stage of.
    pub network_migration_execution_id: String,
    /// The definition that execution belongs to.
    pub network_migration_definition_id: String,
    /// The account the job lives in, so one account's jobs are never another's to read.
    pub account_id: String,
    /// The request's `securityGroupMappingStrategy`: one of the model's
    /// `SecurityGroupMappingStrategy` values, or absent when the request named none.
    pub security_group_mapping_strategy: Option<String>,
    /// The segments this run translates, recorded with the run itself: one grouping per
    /// source configuration the definition named when the run was started (see
    /// `super::network_migration_mapper_segments`), which is also the work the steps that
    /// work on segments report the counts of. Stored rather than computed per read, so two
    /// reads answer the same segments, and reported only once the run's completion is owed
    /// — until then it has translated nothing.
    pub segments: Vec<NetworkMigrationMapperSegmentRecord>,
    pub created_at: SystemTime,
    /// The instant this job's work is due to have finished: until then the job is
    /// running, from then on it has succeeded.
    pub completes_at: SystemTime,
}

impl NetworkMigrationMappingJob {
    /// The job a mapping start records: minted for `execution_id` under `definition_id`
    /// in `account_id`, translating `segments`, running from `at` and due to have finished
    /// one [`MAPPING_JOB_DURATION`] later.
    pub fn started(
        job_id: String,
        definition_id: &str,
        execution_id: &str,
        account_id: &str,
        security_group_mapping_strategy: Option<String>,
        segments: Vec<NetworkMigrationMapperSegmentRecord>,
        at: SystemTime,
    ) -> Self {
        Self {
            job_id,
            network_migration_execution_id: execution_id.to_string(),
            network_migration_definition_id: definition_id.to_string(),
            account_id: account_id.to_string(),
            security_group_mapping_strategy,
            segments,
            created_at: at,
            completes_at: at + MAPPING_JOB_DURATION,
        }
    }

    /// Whether this job's work is still running at `now`: the clock has not reached the
    /// instant its completion is owed at.
    pub fn is_running(&self, now: SystemTime) -> bool {
        now < self.completes_at
    }

    /// This job's `status` at `now`: one of the model's `NetworkMigrationJobStatus`
    /// values, read from the stored instants.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if self.is_running(now) {
            NETWORK_MIGRATION_JOB_STATUS_STARTED
        } else {
            NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED
        }
    }

    /// The instant this job ended, or `None` while its work is still running.
    pub fn ended_at(&self, now: SystemTime) -> Option<SystemTime> {
        if self.is_running(now) {
            None
        } else {
            Some(self.completes_at)
        }
    }

    /// This job as the model's `NetworkMigrationMappingJobDetails` structure — the shape
    /// `ListNetworkMigrationMappings` lists — as of `now`.
    ///
    /// `statusDetails` is the job's detail entries, which for a run the emulator carried
    /// to its due instant is the empty list
    /// ([`NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS`]), and `progress` is where the run has
    /// got to ([`Self::progress`]).
    pub fn to_shape(&self, now: SystemTime) -> NetworkMigrationMappingJobDetails {
        NetworkMigrationMappingJobDetails {
            job_id: Some(self.job_id.clone()),
            network_migration_execution_id: Some(self.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            created_at: Some(to_date_time(self.created_at)),
            ended_at: self.ended_at(now).map(to_date_time),
            status: Some(self.status(now).to_string()),
            status_details: Some(NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS.to_string()),
            progress: Some(self.progress(now)),
        }
    }

    /// Where this run has got to at `now`: the steps the MAPPING stage runs for a run
    /// translating this run's segments ([`mapping_job_steps`]), each with the status its
    /// share of the run's span gives it, derived from this job's stored instants and
    /// segments by the one component every stage's progress is built by
    /// ([`network_migration_job_progress`]).
    pub fn progress(&self, now: SystemTime) -> NetworkMigrationJobProgress {
        network_migration_job_progress(
            &mapping_job_steps(self.segments.len()),
            self.created_at,
            self.completes_at,
            self.segments.len(),
            now,
        )
    }
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every mapping job recorded for the execution `execution_id` names under
    /// `definition_id` within `account_id`, in creation order. A job of another account,
    /// of another definition or of another execution is not part of this selection.
    pub fn network_migration_mapping_jobs_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Vec<&NetworkMigrationMappingJob> {
        self.network_migration_mapping_job_order
            .iter()
            .filter_map(|id| self.network_migration_mapping_jobs.get(id))
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
                    && job.network_migration_execution_id == execution_id
            })
            .collect()
    }

    /// The mapping job still running for that execution at `now`, or `None` when none
    /// is: the job a retry of the call that started it answers, and the one a start of
    /// conflicting mapping work conflicts with.
    pub fn running_network_migration_mapping_job(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Option<&NetworkMigrationMappingJob> {
        self.network_migration_mapping_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .rev()
            .find(|job| job.is_running(now))
    }

    /// The mapping job still running for any execution of the definition `definition_id`
    /// names within `account_id` at `now`, or `None` when none is.
    fn running_network_migration_mapping_job_of_definition(
        &self,
        account_id: &str,
        definition_id: &str,
        now: SystemTime,
    ) -> Option<&NetworkMigrationMappingJob> {
        self.network_migration_mapping_job_order
            .iter()
            .filter_map(|id| self.network_migration_mapping_jobs.get(id))
            .rev()
            .find(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
                    && job.is_running(now)
            })
    }

    /// A job of ANY stage still running for any execution of the definition
    /// `definition_id` names within `account_id` at `now`, or `None` when none is: the
    /// work in flight that a request to remove the definition conflicts with.
    ///
    /// A code-generation run is NOT such work: the service serves a removal while one is
    /// in flight, so only the stages whose runs block it are considered here.
    pub fn running_network_migration_job_of_definition(
        &self,
        account_id: &str,
        definition_id: &str,
        now: SystemTime,
    ) -> Option<JobInFlight> {
        if let Some(job) =
            self.running_network_migration_mapping_job_of_definition(account_id, definition_id, now)
        {
            return Some(JobInFlight {
                kind: MAPPING_JOB_KIND,
                job_id: job.job_id.clone(),
            });
        }
        self.running_network_migration_analysis_job_of_definition(account_id, definition_id, now)
            .map(|job| JobInFlight {
                kind: ANALYSIS_JOB_KIND,
                job_id: job.job_id.clone(),
            })
    }

    /// A job of ANY stage still running for the execution `execution_id` names under
    /// `definition_id` within `account_id` at `now`, or `None` when none is: the work in
    /// flight that a start of another stage's work on the same execution conflicts with,
    /// since one execution runs one job at a time.
    pub fn running_network_migration_job(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Option<JobInFlight> {
        if let Some(job) = self.running_network_migration_mapping_job(
            account_id,
            definition_id,
            execution_id,
            now,
        ) {
            return Some(JobInFlight {
                kind: MAPPING_JOB_KIND,
                job_id: job.job_id.clone(),
            });
        }
        if let Some(job) = self.running_network_migration_mapping_update_job(
            account_id,
            definition_id,
            execution_id,
            now,
        ) {
            return Some(JobInFlight {
                kind: MAPPING_UPDATE_JOB_KIND,
                job_id: job.job_id.clone(),
            });
        }
        if let Some(job) = self.running_network_migration_code_generation_job(
            account_id,
            definition_id,
            execution_id,
            now,
        ) {
            return Some(JobInFlight {
                kind: CODE_GENERATION_JOB_KIND,
                job_id: job.job_id.clone(),
            });
        }
        if let Some(job) =
            self.running_network_migration_deployer_job(account_id, definition_id, execution_id, now)
        {
            return Some(JobInFlight {
                kind: DEPLOYER_JOB_KIND,
                job_id: job.job_id.clone(),
            });
        }
        self.running_network_migration_analysis_job(account_id, definition_id, execution_id, now)
            .map(|job| JobInFlight {
                kind: ANALYSIS_JOB_KIND,
                job_id: job.job_id.clone(),
            })
    }

    /// A fresh `NetworkMigrationJobID` no stored job holds: 32 `[0-9a-f]` characters
    /// grouped 8-4-4-4-12, as the model's `NetworkMigrationJobID` pattern requires.
    ///
    /// Unique across every stage's jobs: a `jobID` names one job of the pipeline, so an
    /// id an analysis job already holds is not free for a mapping job either.
    pub fn mint_network_migration_job_id(&self) -> String {
        loop {
            let candidate = mint_uuid_shaped_id();
            if !self.network_migration_mapping_jobs.contains_key(&candidate)
                && !self.network_migration_analysis_jobs.contains_key(&candidate)
                && !self
                    .network_migration_mapping_update_jobs
                    .contains_key(&candidate)
                && !self
                    .network_migration_code_generation_jobs
                    .contains_key(&candidate)
                && !self
                    .network_migration_deployer_jobs
                    .contains_key(&candidate)
            {
                return candidate;
            }
        }
    }

    /// Whether the mapping-job store is full: either the account already holds
    /// [`NETWORK_MIGRATION_MAPPING_JOB_QUOTA`] jobs, or the whole store does. Checked
    /// before a start mints anything, so neither the per-account count nor the total can
    /// be grown past the bound.
    pub fn network_migration_mapping_job_store_is_full(&self, account_id: &str) -> bool {
        self.network_migration_mapping_jobs.len() >= NETWORK_MIGRATION_MAPPING_JOB_QUOTA
            || self
                .network_migration_mapping_jobs
                .values()
                .filter(|job| job.account_id == account_id)
                .count()
                >= NETWORK_MIGRATION_MAPPING_JOB_QUOTA
    }

    /// Store a network migration mapping job, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_application`] does: a
    /// store already at [`NETWORK_MIGRATION_MAPPING_JOB_QUOTA`] refuses rather than
    /// growing past the bound, and re-storing a known id keeps its place in the creation
    /// order rather than duplicating it.
    pub fn insert_network_migration_mapping_job(
        &mut self,
        job: NetworkMigrationMappingJob,
    ) -> bool {
        let known = self.network_migration_mapping_jobs.contains_key(&job.job_id);
        if !known
            && self.network_migration_mapping_jobs.len() >= NETWORK_MIGRATION_MAPPING_JOB_QUOTA
        {
            return false;
        }
        if !known {
            self.network_migration_mapping_job_order
                .push(job.job_id.clone());
        }
        self.network_migration_mapping_jobs
            .insert(job.job_id.clone(), job);
        true
    }
}

/// One stored network migration analysis job: the analysis run
/// `StartNetworkMigrationAnalysis` recorded for one execution of one definition.
///
/// The status is NOT stored, for the same reason [`NetworkMigrationMappingJob`]'s is
/// not: it follows from [`Self::completes_at`], so no read has to move it on and two
/// reads at the same instant answer the same status.
#[derive(Debug, Clone)]
pub struct NetworkMigrationAnalysisJob {
    pub job_id: String,
    /// The execution this job runs the analysis stage of.
    pub network_migration_execution_id: String,
    /// The definition that execution belongs to.
    pub network_migration_definition_id: String,
    /// The account the job lives in, so one account's jobs are never another's to read.
    pub account_id: String,
    pub created_at: SystemTime,
    /// The instant this job's work is due to have finished: until then the job is
    /// running, from then on it has succeeded.
    pub completes_at: SystemTime,
}

impl NetworkMigrationAnalysisJob {
    /// The job an analysis start records: minted for `execution_id` under
    /// `definition_id` in `account_id`, running from `at` and due to have finished one
    /// [`ANALYSIS_JOB_DURATION`] later.
    pub fn started(
        job_id: String,
        definition_id: &str,
        execution_id: &str,
        account_id: &str,
        at: SystemTime,
    ) -> Self {
        Self {
            job_id,
            network_migration_execution_id: execution_id.to_string(),
            network_migration_definition_id: definition_id.to_string(),
            account_id: account_id.to_string(),
            created_at: at,
            completes_at: at + ANALYSIS_JOB_DURATION,
        }
    }

    /// Whether this job's work is still running at `now`: the clock has not reached the
    /// instant its completion is owed at.
    pub fn is_running(&self, now: SystemTime) -> bool {
        now < self.completes_at
    }

    /// This job's `status` at `now`: one of the model's `NetworkMigrationJobStatus`
    /// values, read from the stored instants.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if self.is_running(now) {
            NETWORK_MIGRATION_JOB_STATUS_STARTED
        } else {
            NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED
        }
    }

    /// The instant this job ended, or `None` while its work is still running.
    pub fn ended_at(&self, now: SystemTime) -> Option<SystemTime> {
        if self.is_running(now) {
            None
        } else {
            Some(self.completes_at)
        }
    }

    /// This job as the model's `NetworkMigrationAnalysisJobDetails` structure — the shape
    /// `ListNetworkMigrationAnalyses` lists — as of `now`.
    ///
    /// Every member is read from the job's own record and stored instants, exactly as
    /// [`NetworkMigrationMappingJob::to_shape`] reads a mapping job's: `endedAt` is absent
    /// while the run is still analysing, and `statusDetails` is the job's detail entries,
    /// which for a run the emulator carried to its due instant without incident is the empty
    /// list ([`NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS`]).
    pub fn to_shape(&self, now: SystemTime) -> NetworkMigrationAnalysisJobDetails {
        NetworkMigrationAnalysisJobDetails {
            job_id: Some(self.job_id.clone()),
            network_migration_execution_id: Some(self.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            created_at: Some(to_date_time(self.created_at)),
            ended_at: self.ended_at(now).map(to_date_time),
            status: Some(self.status(now).to_string()),
            status_details: Some(NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS.to_string()),
        }
    }

    /// What this run analysed, as the model's `NetworkMigrationAnalysisResult` structure —
    /// the shape `ListNetworkMigrationAnalysisResults` lists — as of `now`.
    ///
    /// One result per analyzer the run analyses with, and the model declares exactly one
    /// ([`ANALYZER_TYPE_REACHABILITY`]), so a run has one result: the outcome of that
    /// analyzer on the execution this job runs the analysis stage of. Its `status` is read
    /// from the stored instants exactly as [`Self::status`] is, so no read has to move it on
    /// and two reads at the same instant answer the same result.
    ///
    /// `source` and `target` are absent, and so is `analysisResult` while the run is still
    /// running: a result names the VPC and the subnet of the resources an analyzer compared,
    /// and this service holds no network inventory of either environment — the definition
    /// describes its source environments by the inventory they are exported from and its
    /// target by CIDR blocks and a topology, neither of which names a VPC or a subnet. An id
    /// that resolves to nothing is worse than no id, so nothing is reported for them.
    pub fn to_result_shape(&self, now: SystemTime) -> NetworkMigrationAnalysisResult {
        let running = self.is_running(now);
        NetworkMigrationAnalysisResult {
            job_id: Some(self.job_id.clone()),
            network_migration_execution_id: Some(self.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            analyzer_type: Some(ANALYZER_TYPE_REACHABILITY.to_string()),
            // See the method's docs: no VPC and no subnet of either environment is a record
            // this service keeps.
            source: None,
            target: None,
            status: Some(
                if running {
                    ANALYSIS_RESULT_STATUS_STARTED
                } else {
                    ANALYSIS_RESULT_STATUS_SUCCEEDED
                }
                .to_string(),
            ),
            // A run still analysing has reported no findings yet; one the clock has carried
            // to its due instant reported none.
            analysis_result: (!running)
                .then(|| NETWORK_MIGRATION_ANALYSIS_NO_FINDINGS.to_string()),
        }
    }
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every analysis job recorded for the execution `execution_id` names under
    /// `definition_id` within `account_id`, in creation order. A job of another account,
    /// of another definition or of another execution is not part of this selection.
    pub fn network_migration_analysis_jobs_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Vec<&NetworkMigrationAnalysisJob> {
        self.network_migration_analysis_job_order
            .iter()
            .filter_map(|id| self.network_migration_analysis_jobs.get(id))
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
                    && job.network_migration_execution_id == execution_id
            })
            .collect()
    }

    /// The analysis job still running for that execution at `now`, or `None` when none
    /// is: the job a retry of the call that started it answers.
    pub fn running_network_migration_analysis_job(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Option<&NetworkMigrationAnalysisJob> {
        self.network_migration_analysis_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .rev()
            .find(|job| job.is_running(now))
    }

    /// The analysis job still running for any execution of the definition
    /// `definition_id` names within `account_id` at `now`, or `None` when none is.
    fn running_network_migration_analysis_job_of_definition(
        &self,
        account_id: &str,
        definition_id: &str,
        now: SystemTime,
    ) -> Option<&NetworkMigrationAnalysisJob> {
        self.network_migration_analysis_job_order
            .iter()
            .filter_map(|id| self.network_migration_analysis_jobs.get(id))
            .rev()
            .find(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
                    && job.is_running(now)
            })
    }

    /// Whether the analysis-job store is full: either the account already holds
    /// [`NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA`] analysis jobs, or the whole store does.
    /// Checked before a start mints anything, so neither the per-account count nor the
    /// total can be grown past the bound.
    pub fn network_migration_analysis_job_store_is_full(&self, account_id: &str) -> bool {
        self.network_migration_analysis_jobs.len() >= NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA
            || self
                .network_migration_analysis_jobs
                .values()
                .filter(|job| job.account_id == account_id)
                .count()
                >= NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA
    }

    /// Store a network migration analysis job, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as
    /// [`Self::insert_network_migration_mapping_job`] does: a store already at
    /// [`NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA`] refuses rather than growing past the
    /// bound, and re-storing a known id keeps its place in the creation order rather
    /// than duplicating it.
    pub fn insert_network_migration_analysis_job(
        &mut self,
        job: NetworkMigrationAnalysisJob,
    ) -> bool {
        let known = self
            .network_migration_analysis_jobs
            .contains_key(&job.job_id);
        if !known
            && self.network_migration_analysis_jobs.len() >= NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA
        {
            return false;
        }
        if !known {
            self.network_migration_analysis_job_order
                .push(job.job_id.clone());
        }
        self.network_migration_analysis_jobs
            .insert(job.job_id.clone(), job);
        true
    }
}

/// The modelled refusal for a start that would run a stage's work on an execution
/// another job of that execution is still running: one execution runs one job at a
/// time, so the request conflicts with the execution's current state.
///
/// The message names no request value — the service answers one fixed sentence for the
/// condition, about the execution the request already named — and the execution is
/// reported in `resourceId`, which is what a client branching on the refusal reads.
pub fn network_migration_job_in_progress(execution_id: &str) -> ConflictException {
    ConflictException {
        message: Some(NETWORK_MIGRATION_JOB_IN_PROGRESS_MESSAGE.to_string()),
        code: None,
        resource_id: Some(execution_id.to_string()),
        resource_type: Some(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The message [`network_migration_job_in_progress`] carries, as Application Migration
/// Service words a start refused because the execution is already running a job.
const NETWORK_MIGRATION_JOB_IN_PROGRESS_MESSAGE: &str =
    "A job cannot be started because another job for this execution is currently in progress.";

/// The modelled refusal for a start that would run a stage's work on an execution whose
/// PREVIOUS stage has not completed successfully: the run has nothing to work from, so the
/// request conflicts with the execution's current state.
///
/// The message names no request value — the service answers one fixed sentence for the
/// condition — and the execution is reported in `resourceId`, which is what a client
/// branching on the refusal reads.
pub fn network_migration_previous_stage_incomplete(execution_id: &str) -> ConflictException {
    ConflictException {
        message: Some(NETWORK_MIGRATION_PREVIOUS_STAGE_INCOMPLETE_MESSAGE.to_string()),
        code: None,
        resource_id: Some(execution_id.to_string()),
        resource_type: Some(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The message [`network_migration_previous_stage_incomplete`] carries, as Application
/// Migration Service words a start refused because the stage ahead of it has not finished.
const NETWORK_MIGRATION_PREVIOUS_STAGE_INCOMPLETE_MESSAGE: &str =
    "The previous stage did not complete successfully; unable to start a new job.";

/// The modelled refusal for a request to remove a network migration definition while a
/// job of one of its executions is still running: the removal conflicts with the
/// definition's current state, since the work in flight runs under records the removal
/// would drop. `job_kind` names the stage's work that job runs ([`MAPPING_JOB_KIND`],
/// [`ANALYSIS_JOB_KIND`]).
pub fn network_migration_definition_job_in_progress(
    definition_id: &str,
    job_kind: &str,
    job_id: &str,
) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Network migration definition {definition_id} cannot be deleted while \
             {job_kind} job {job_id} is running."
        )),
        code: None,
        resource_id: Some(definition_id.to_string()),
        resource_type: Some(NETWORK_MIGRATION_DEFINITION_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The modelled refusal for an account already holding
/// [`NETWORK_MIGRATION_MAPPING_JOB_QUOTA`] network migration mapping jobs, so no
/// further mapping run can be recorded.
pub fn network_migration_mapping_job_quota_exceeded(
    account_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {NETWORK_MIGRATION_MAPPING_JOB_QUOTA} network migration mapping jobs."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(NETWORK_MIGRATION_MAPPING_JOB_QUOTA).ok(),
    }
}

/// The modelled refusal for an account already holding
/// [`NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA`] network migration analysis jobs, so no
/// further analysis run can be recorded.
pub fn network_migration_analysis_job_quota_exceeded(
    account_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA} network migration analysis jobs."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(NETWORK_MIGRATION_ANALYSIS_JOB_QUOTA).ok(),
    }
}
