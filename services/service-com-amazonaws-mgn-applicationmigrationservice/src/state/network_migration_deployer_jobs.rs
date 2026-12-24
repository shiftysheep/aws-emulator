// SPDX-License-Identifier: CC0-1.0

//! The network-migration DEPLOYER job concern of this service's state: the deployment job
//! `StartNetworkMigrationDeployment` records against an execution to build the target
//! network from the templates that execution's code-generation run produced, and which
//! `ListNetworkMigrationDeployments` reports.
//!
//! A deployer job is recorded the way every other job of the pipeline is
//! (`super::network_migration_jobs`): it carries the instant the work it runs is due to have
//! finished, so its status is READ from the stored instants rather than from a timer, and
//! two reads at the same instant answer the same status.

use std::time::{Duration, SystemTime};

use super::*;

/// The most network migration deployer jobs this store holds at a time — per account AND in
/// total.
///
/// The emulator's own bound on this growth site, not a claim about any AWS quota: the same
/// reasoning as [`NETWORK_MIGRATION_MAPPING_JOB_QUOTA`]. Whatever records a deployer job
/// checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::network_migration_deployer_job_store_is_full`]
/// before minting anything and refuses past it with the modelled
/// `ServiceQuotaExceededException`.
pub const NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA: usize = 1_000;

/// How long the deployment work a job runs takes before the clock owes its completion.
///
/// The emulator's own span for a transition it owes rather than a figure AWS documents,
/// exactly as [`MAPPING_JOB_DURATION`] is, and never zero: a caller that reads the job
/// straight after starting it still sees the work running.
pub const DEPLOYER_JOB_DURATION: Duration = Duration::from_secs(3);

/// How the service names the stage's work a deployer job runs, in the refusals a job in
/// flight words.
pub const DEPLOYER_JOB_KIND: &str = "deployment";

/// One stored network migration deployer job: the deployment run
/// `StartNetworkMigrationDeployment` recorded for one execution of one definition.
///
/// The status is NOT stored, for the same reason [`NetworkMigrationMappingJob`]'s is not: it
/// follows from [`Self::completes_at`], so no read has to move it on and two reads at the
/// same instant answer the same status.
#[derive(Debug, Clone)]
pub struct NetworkMigrationDeployerJob {
    pub job_id: String,
    /// The execution this job runs the deployment stage of.
    pub network_migration_execution_id: String,
    /// The definition that execution belongs to.
    pub network_migration_definition_id: String,
    /// The account the job lives in, so one account's jobs are never another's to read.
    pub account_id: String,
    pub created_at: SystemTime,
    /// The instant this job's work is due to have finished: until then the job is running,
    /// from then on it has succeeded.
    pub completes_at: SystemTime,
    /// The CloudFormation stacks this run stood up, one per segment of the execution it
    /// deployed, recorded once CloudFormation has answered that it created them — so a stack
    /// this service reports is one the service that OWNS stacks holds
    /// (`super::network_migration_deployed_stacks`). Empty for a run that deployed none: a
    /// definition with no source configuration has no segment to deploy, and a stack
    /// CloudFormation did not take is not recorded.
    pub stacks: Vec<NetworkMigrationDeployedStackRecord>,
}

impl NetworkMigrationDeployerJob {
    /// The job a deployment start records: minted for `execution_id` under `definition_id`
    /// in `account_id`, running from `at` and due to have finished one
    /// [`DEPLOYER_JOB_DURATION`] later.
    ///
    /// It deploys no stack yet: the stacks are recorded once CloudFormation has answered that
    /// it created them ([`ComAmazonawsMgnApplicationmigrationserviceState::record_network_migration_deployed_stacks`]).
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
            completes_at: at + DEPLOYER_JOB_DURATION,
            stacks: Vec::new(),
        }
    }

    /// Whether this job's work is still running at `now`: the clock has not reached the
    /// instant its completion is owed at.
    pub fn is_running(&self, now: SystemTime) -> bool {
        now < self.completes_at
    }

    /// This job's `status` at `now`: one of the model's `NetworkMigrationJobStatus` values,
    /// read from the stored instants.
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

    /// This job as the model's `NetworkMigrationDeployerJobDetails` structure — the shape
    /// `ListNetworkMigrationDeployments` lists — as of `now`.
    ///
    /// `statusDetails` is the job's detail entries, which for a run the emulator carried to
    /// its due instant is the empty list ([`NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS`]).
    pub fn to_shape(&self, now: SystemTime) -> NetworkMigrationDeployerJobDetails {
        NetworkMigrationDeployerJobDetails {
            job_id: Some(self.job_id.clone()),
            network_migration_execution_id: Some(self.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            created_at: Some(to_date_time(self.created_at)),
            ended_at: self.ended_at(now).map(to_date_time),
            status: Some(self.status(now).to_string()),
            status_details: Some(NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS.to_string()),
        }
    }
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every deployer job recorded for the execution `execution_id` names under
    /// `definition_id` within `account_id`, in creation order. A job of another account, of
    /// another definition or of another execution is not part of this selection.
    pub fn network_migration_deployer_jobs_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Vec<&NetworkMigrationDeployerJob> {
        self.network_migration_deployer_job_order
            .iter()
            .filter_map(|id| self.network_migration_deployer_jobs.get(id))
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
                    && job.network_migration_execution_id == execution_id
            })
            .collect()
    }

    /// The deployer job still running for that execution at `now`, or `None` when none is:
    /// the job a retry of the call that started it answers, and the one a start of
    /// conflicting work conflicts with.
    pub fn running_network_migration_deployer_job(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Option<&NetworkMigrationDeployerJob> {
        self.network_migration_deployer_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .rev()
            .find(|job| job.is_running(now))
    }

    /// Whether the deployer-job store is full: either the account already holds
    /// [`NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA`] such jobs, or the whole store does. Checked
    /// before a start mints anything, so neither the per-account count nor the total can be
    /// grown past the bound.
    pub fn network_migration_deployer_job_store_is_full(&self, account_id: &str) -> bool {
        self.network_migration_deployer_jobs.len() >= NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA
            || self
                .network_migration_deployer_jobs
                .values()
                .filter(|job| job.account_id == account_id)
                .count()
                >= NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA
    }

    /// Store a network migration deployer job, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as
    /// [`Self::insert_network_migration_mapping_job`] does: a store already at
    /// [`NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA`] refuses rather than growing past the bound,
    /// and re-storing a known id keeps its place in the creation order rather than
    /// duplicating it.
    pub fn insert_network_migration_deployer_job(
        &mut self,
        job: NetworkMigrationDeployerJob,
    ) -> bool {
        let known = self
            .network_migration_deployer_jobs
            .contains_key(&job.job_id);
        if !known
            && self.network_migration_deployer_jobs.len() >= NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA
        {
            return false;
        }
        if !known {
            self.network_migration_deployer_job_order
                .push(job.job_id.clone());
        }
        self.network_migration_deployer_jobs
            .insert(job.job_id.clone(), job);
        true
    }

    /// Drop every deployer job recorded under the definition `definition_id` names within
    /// `account_id`, as removing that definition does for the jobs of every other stage:
    /// nothing stays addressable under a record this store no longer holds.
    pub(super) fn remove_network_migration_deployer_jobs_of(
        &mut self,
        account_id: &str,
        definition_id: &str,
    ) {
        let jobs: Vec<String> = self
            .network_migration_deployer_jobs
            .values()
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
            })
            .map(|job| job.job_id.clone())
            .collect();
        for job_id in &jobs {
            self.network_migration_deployer_jobs.remove(job_id);
        }
        self.network_migration_deployer_job_order
            .retain(|id| !jobs.contains(id));
    }
}

/// The modelled refusal for an account already holding
/// [`NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA`] network migration deployer jobs, so no further
/// deployment can be recorded.
pub fn network_migration_deployer_job_quota_exceeded(
    account_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA} network migration deployer jobs."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(NETWORK_MIGRATION_DEPLOYER_JOB_QUOTA).ok(),
    }
}
