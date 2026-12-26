// SPDX-License-Identifier: CC0-1.0

//! The protected jobs of a membership: the stored jobs, the SUMMARY a listing reports each one
//! through, and the terminal status the CLOCK owes a job whose analysis has not run yet.
//!
//! A protected job is stored once, as the modelled `ProtectedJob` with what the clock owes it
//! beside it ([`ProtectedJobRecord`]), in `CleanRoomsState::protected_jobs` — the shape itself
//! like the modelled [`Membership`], because every one of its members is absolute: nothing
//! about a job depends on who is asking. Which membership started it is on the record itself
//! (`ProtectedJob$membershipId`), so a listing is scoped by that rather than by a second
//! index.
//!
//! `ProtectedJobSummary` is a PROJECTION of that one record, not a second copy: the
//! identity, the creation time, the status and the compute payer are the stored job's own
//! members, and the two members the summary adds are derived from the job's result
//! configuration — the intermediate table a job wrote to, and who receives the results —
//! so a job read through a listing cannot drift from the same job read on its own.

use super::*;

use crate::ops::types::{
    IntermediateTableOutputConfiguration, MembershipProtectedJobOutputConfiguration, ProtectedJob,
    ProtectedJobConfigurationDetails, ProtectedJobDirectAnalysisConfigurationDetails,
    ProtectedJobMemberOutputConfigurationOutput, ProtectedJobOutputConfigurationInput,
    ProtectedJobOutputConfigurationOutput, ProtectedJobReceiverConfiguration,
    ProtectedJobResultConfigurationInput, ProtectedJobResultConfigurationOutput,
    ProtectedJobS3OutputConfigurationOutput, ProtectedJobStatistics, ProtectedJobSummary,
};

/// The one `ProtectedJobAnalysisType` the model declares
/// (`smithy_query(query="shape",shape="ProtectedJobAnalysisType")` reports
/// DIRECT_ANALYSIS as its only value), so the analysis a receiver configuration describes
/// is reported as that rather than left to a guess.
pub const PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS: &str = "DIRECT_ANALYSIS";

/// The intermediate table a protected job populated, when that is where its results went.
///
/// `ProtectedJobSummary$intermediateTableConfiguration` is "the intermediate table that the
/// protected job populated. This field is present when the protected job was triggered by a
/// `PopulateIntermediateTable` operation", and the job's own output configuration carries
/// that table under the same documented condition
/// (`ProtectedJobOutputConfigurationOutput$intermediateTable`) — so the member is read off
/// the stored job rather than recorded twice.
pub fn protected_job_intermediate_table(
    job: &ProtectedJob,
) -> Option<&IntermediateTableOutputConfiguration> {
    match &job.result_configuration.as_ref()?.output_configuration {
        ProtectedJobOutputConfigurationOutput::intermediateTable(table) => Some(table),
        ProtectedJobOutputConfigurationOutput::S3(_)
        | ProtectedJobOutputConfigurationOutput::Member(_) => None,
    }
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// Who receives the results of `job`, as the modelled receiver configurations.
    ///
    /// The analysis is the one type the model declares
    /// ([`PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS`]), and the accounts are read off
    /// where the job's results go (`ProtectedJobOutputConfigurationOutput`): a member
    /// output is delivered to the account it names, an S3 output is written to the location
    /// the SUBMITTING membership configured, so the account holding that membership is what
    /// receives it, and an intermediate-table output is delivered to no member at all — it
    /// populates a table of the collaboration — so that configuration names no receiver
    /// account rather than naming one that receives nothing.
    ///
    /// A job whose results have nowhere to go yet (no result configuration at all) has no
    /// receiver to report, which is the empty list
    /// `ProtectedJobSummary$receiverConfigurations` defaults to.
    pub fn protected_job_receiver_configurations(
        &self,
        job: &ProtectedJob,
    ) -> Vec<ProtectedJobReceiverConfiguration> {
        let Some(result_configuration) = job.result_configuration.as_ref() else {
            return Vec::new();
        };
        let receiver_account_ids = match &result_configuration.output_configuration {
            ProtectedJobOutputConfigurationOutput::Member(member) => {
                Some(vec![member.account_id.clone()])
            }
            ProtectedJobOutputConfigurationOutput::S3(_) => self
                .membership_owner(&job.membership_id)
                .map(|account_id| vec![account_id.to_string()]),
            ProtectedJobOutputConfigurationOutput::intermediateTable(_) => None,
        };
        vec![ProtectedJobReceiverConfiguration {
            analysis_type: PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS.to_string(),
            configuration_details: Some(
                ProtectedJobConfigurationDetails::directAnalysisConfigurationDetails(
                    ProtectedJobDirectAnalysisConfigurationDetails {
                        receiver_account_ids,
                    },
                ),
            ),
        }]
    }

    /// The summary a listing reports the stored job `job` through: its own members, plus
    /// the two the summary derives from where its results go (see
    /// [`Self::protected_job_receiver_configurations`] and
    /// [`protected_job_intermediate_table`]).
    pub fn protected_job_summary(&self, job: &ProtectedJob) -> ProtectedJobSummary {
        ProtectedJobSummary {
            id: job.id.clone(),
            membership_id: job.membership_id.clone(),
            membership_arn: job.membership_arn.clone(),
            create_time: job.create_time,
            status: job.status.clone(),
            receiver_configurations: self.protected_job_receiver_configurations(job),
            job_compute_payer_account_id: job.job_compute_payer_account_id.clone(),
            intermediate_table_configuration: protected_job_intermediate_table(job).cloned(),
        }
    }

    /// Every protected job of `membership_id`, MOST RECENT FIRST, as the summaries a
    /// listing pages — filtered to one `ProtectedJobStatus` when `status` names one.
    ///
    /// `ListProtectedJobs` "lists protected jobs, sorted by most recent job", so the order
    /// is the order jobs were started in, reversed: `protected_job_order` records that
    /// start order, so the sort is a stored fact rather than a comparison of timestamps two
    /// jobs started in the same millisecond could tie on. A job of another membership is
    /// not in this listing at all — a job is addressed under the membership that started
    /// it.
    pub fn protected_jobs_of_membership(
        &self,
        membership_id: &str,
        status: Option<&str>,
    ) -> Vec<ProtectedJobSummary> {
        self.protected_job_order
            .iter()
            .rev()
            .filter_map(|id| self.protected_jobs.get(id).map(|record| &record.job))
            .filter(|job| job.membership_id == membership_id)
            .filter(|job| status.is_none_or(|status| job.status == status))
            .map(|job| self.protected_job_summary(job))
            .collect()
    }

    /// The sentence the protected-job plane of `membership_id` is DENIED with, or `None` when
    /// the collaboration that membership joined holds a member that can run jobs.
    ///
    /// Jobs are the `CAN_RUN_JOB` ability of a COLLABORATION: one no member holds it in runs
    /// none, so every protected-job operation taken against a membership of it is refused with
    /// the modelled `AccessDeniedException` — before the job the request addresses is looked up,
    /// because the decision is about the collaboration and not about that job.
    ///
    /// `None` too when nothing resolves the membership or the collaboration it joined, which is
    /// the missing resource each operation's own lookup reports.
    pub fn protected_job_plane_denial(&self, membership_id: &str) -> Option<String> {
        let membership = self.memberships.get(membership_id)?;
        let record = self.collaborations.get(&membership.collaboration_id)?;
        (!collaboration_has_job_runner(record))
            .then(|| no_job_runner_in_collaboration_message(&record.id))
    }

    /// The protected job `job_id`, but only when the membership that started it is
    /// `membership_id`: a job is addressed under its own membership
    /// (`/memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier}`), so one
    /// membership never reads another's job.
    pub fn protected_job(
        &self,
        membership_id: &str,
        job_id: &str,
    ) -> Option<&ProtectedJobRecord> {
        self.protected_jobs
            .get(job_id)
            .filter(|record| record.job.membership_id == membership_id)
    }

    /// [`Self::protected_job`], for a caller that goes on to move the record.
    pub fn protected_job_mut(
        &mut self,
        membership_id: &str,
        job_id: &str,
    ) -> Option<&mut ProtectedJobRecord> {
        self.protected_jobs
            .get_mut(job_id)
            .filter(|record| record.job.membership_id == membership_id)
    }

    /// Materialize every protected-job transition the CLOCK already owes at `now`, CLAIMING
    /// the run of each submitted job that has fallen due, and answer the jobs claimed.
    ///
    /// A job's run falls due [`PROTECTED_JOB_SETTLE_DELAY`] after the call that started it,
    /// whether or not anybody calls again, so a reporting operation applies the ones already
    /// owed before it answers. A transition that owes no run (a cancellation) simply lands. The
    /// run itself is work this holds no guard for, so it is CLAIMED instead — the job enters the
    /// catalog's running status ([`PROTECTED_JOB_STATUS_STARTED`]) and is owed nothing further,
    /// so exactly one caller runs it and a reader meanwhile sees it running — and the outcome is
    /// written back through [`Self::apply_protected_job_run`].
    ///
    /// At most [`MAX_PROTECTED_JOB_RUNS_PER_CALL`] runs are claimed, in the order the jobs were
    /// started, so the work ONE call performs is bounded however many jobs are due at once; the
    /// rest stay due and the next call claims them.
    ///
    /// It changes nothing that is not yet due: a caller reading a job inside that span sees it
    /// SUBMITTED, and a job that has already settled is left where it is.
    pub fn claim_due_protected_jobs(&mut self, now: SystemTime) -> Vec<ClaimedProtectedJob> {
        // A cancellation settles without a run: the work it abandoned never happened, so there
        // is no result to report, and nothing this call has to do beyond moving the status —
        // the job stopped being processed when the cancellation was accepted, which is when
        // the duration it occupied was recorded ([`record_protected_job_end`]).
        for record in self.protected_jobs.values_mut() {
            if record.terminal_due.is_none_or(|due| due > now)
                || record.terminal_status == PROTECTED_JOB_STATUS_SUCCESS
            {
                continue;
            }
            record.terminal_due = None;
            record.job.status = record.terminal_status.clone();
        }
        // The runs that have fallen due, oldest first and no more of them than one call
        // performs.
        let due: Vec<String> = self
            .protected_job_order
            .iter()
            .filter(|id| {
                self.protected_jobs.get(*id).is_some_and(|record| {
                    record.terminal_due.is_some_and(|due| due <= now)
                        && record.terminal_status == PROTECTED_JOB_STATUS_SUCCESS
                })
            })
            .take(MAX_PROTECTED_JOB_RUNS_PER_CALL)
            .cloned()
            .collect();
        let mut claimed = Vec::new();
        for id in due {
            let Some(record) = self.protected_jobs.get_mut(&id) else {
                continue;
            };
            record.terminal_due = None;
            record.job.status = PROTECTED_JOB_STATUS_STARTED.to_string();
            claimed.push(ClaimedProtectedJob {
                job: record.job.clone(),
                result_format: record.result_format.clone(),
                run_as_role_arn: record.run_as_role_arn.clone(),
                result_target: record.result_target.clone(),
            });
        }
        claimed
    }

    /// Write the outcome of the run of `job_id` back onto the stored job: the status it
    /// reached, what it produced, and how long it took from its creation to `completed`.
    pub fn apply_protected_job_run(&mut self, job_id: &str, run: JobRun, completed: SystemTime) {
        let Some(record) = self.protected_jobs.get_mut(job_id) else {
            return;
        };
        // A job a caller has since asked to cancel is no longer running this analysis: the
        // cancellation it is heading for is what settles it, so the outcome of the abandoned
        // run is dropped rather than written over that.
        if record.job.status != PROTECTED_JOB_STATUS_STARTED {
            return;
        }
        match run {
            JobRun::Succeeded(result) => {
                record.job.status = PROTECTED_JOB_STATUS_SUCCESS.to_string();
                record.job.result = result;
            }
            JobRun::Failed(error) => {
                record.job.status = PROTECTED_JOB_STATUS_FAILED.to_string();
                record.job.error = Some(error);
            }
        }
        // The run is over either way it ended, so the job stopped being processed at
        // `completed` and reports the duration it occupied from then on.
        record_protected_job_end(&mut record.job, completed);
    }
}

/// Record on `job` that it STOPPED being processed at `ended`, which is the statistics every
/// read of it reports from then on.
///
/// `ProtectedJobStatistics$totalDurationInMillis` is "the duration of the protected job, from
/// creation until job completion, in milliseconds", so the member exists once a job's
/// processing has ended — however it ended. A job whose analysis ran carries the duration of
/// that run whether it SUCCEEDED or FAILED, because the duration is the time the job occupied
/// and not a property of what it produced; a job a caller cancelled stopped at the instant the
/// cancellation was accepted, abandoning the run it was waiting on, so that is the instant its
/// duration is measured to and every later read reports the same one. A job still queued or
/// running has not stopped, so nothing records a duration for it and a read of it reports
/// none.
///
/// What the job was BILLED (`ProtectedJobStatistics$billedResourceUtilization`) is not a
/// duration, so it is left exactly as it stands.
pub fn record_protected_job_end(job: &mut ProtectedJob, ended: SystemTime) {
    job.statistics = Some(ProtectedJobStatistics {
        total_duration_in_millis: Some(protected_job_elapsed(job, ended)),
        billed_resource_utilization: job
            .statistics
            .as_ref()
            .and_then(|statistics| statistics.billed_resource_utilization.clone()),
    });
}

/// `ProtectedJobStatus` values this slice produces (model shape `ProtectedJobStatus`:
/// SUBMITTED | STARTED | CANCELLED | CANCELLING | FAILED | SUCCESS).
///
/// The status a job `StartProtectedJob` has accepted is in while the clock still owes it the
/// run of its analysis.
pub const PROTECTED_JOB_STATUS_SUBMITTED: &str = "SUBMITTED";
/// See [`PROTECTED_JOB_STATUS_SUBMITTED`]: the catalog's RUNNING status, which a job is in
/// while its analysis is being executed.
pub const PROTECTED_JOB_STATUS_STARTED: &str = "STARTED";
/// See [`PROTECTED_JOB_STATUS_SUBMITTED`]: the status a job whose analysis ran to its end
/// settles in, carrying what that run produced.
pub const PROTECTED_JOB_STATUS_SUCCESS: &str = "SUCCESS";
/// See [`PROTECTED_JOB_STATUS_SUBMITTED`]: the status a job whose analysis could not be run,
/// or raised, settles in — carrying the category that failure falls in.
pub const PROTECTED_JOB_STATUS_FAILED: &str = "FAILED";
/// See [`PROTECTED_JOB_STATUS_SUBMITTED`]: a job a caller has asked to cancel is being
/// cancelled in this status until the clock settles it in
/// [`PROTECTED_JOB_STATUS_CANCELLED`].
pub const PROTECTED_JOB_STATUS_CANCELLING: &str = "CANCELLING";
/// See [`PROTECTED_JOB_STATUS_CANCELLING`].
pub const PROTECTED_JOB_STATUS_CANCELLED: &str = "CANCELLED";

/// The `ProtectedJobStatus` values a job has SETTLED in: nothing the clock or a caller does
/// moves it again. The catalog splits into the three statuses a job is still being processed
/// in (SUBMITTED, STARTED and CANCELLING) and these three.
pub const PROTECTED_JOB_TERMINAL_STATUSES: [&str; 3] = [
    PROTECTED_JOB_STATUS_CANCELLED,
    PROTECTED_JOB_STATUS_FAILED,
    PROTECTED_JOB_STATUS_SUCCESS,
];

/// Whether a protected job has settled: its status is one of
/// [`PROTECTED_JOB_TERMINAL_STATUSES`], so the run is over and nothing moves it again.
pub fn protected_job_is_terminal(status: &str) -> bool {
    PROTECTED_JOB_TERMINAL_STATUSES.contains(&status)
}

/// How long after the call that leaves a protected job in a non-terminal status the clock owes
/// it its terminal one — the run after `StartProtectedJob`.
///
/// AWS publishes no duration for a protected job's run, so this span is CHOSEN: the same one
/// this service owes a protected query's run ([`PROTECTED_QUERY_SETTLE_DELAY`]), inside this
/// project's 250-750 ms band for a transition the clock owes. It is deliberately non-zero, so
/// a caller that reads the job straight after starting it still sees it SUBMITTED; the due
/// instant is stored rather than slept on.
pub const PROTECTED_JOB_SETTLE_DELAY: Duration = PROTECTED_QUERY_SETTLE_DELAY;

/// How many protected jobs this emulator holds for the life of its process.
///
/// CHOSEN, like [`MAX_PROTECTED_QUERIES`] and for the same reason: the store grows by one job
/// per start call and holds it until the process ends, so past this bound a start is answered
/// with the quota error the operation models rather than growing without limit.
pub const MAX_PROTECTED_JOBS: usize = 5_000;

/// How many protected-job RUNS one call materialises.
///
/// CHOSEN, and the bound on the WORK one request performs: a job's run is a contained
/// interpreter executing a caller's analysis, bounded on its own
/// ([`ANALYSIS_HOST_CEILING`]), so a call that performed every run the clock happened to owe
/// would cost that bound times the number of jobs due. One run per call keeps the product
/// bounded by the single run; every other due run stays due, so the next call performs it and
/// nothing the clock owes is dropped.
pub const MAX_PROTECTED_JOB_RUNS_PER_CALL: usize = 1;

/// A protected job as `StartProtectedJob` recorded it, plus what the clock owes it.
///
/// The modelled `ProtectedJob` is stored as-is — every one of its members is absolute, so a
/// read reports it without deriving anything — and the two members beside it are what the
/// RESPONSE cannot carry: the format the results are written in, which the modelled output
/// configuration has no member for ([`ProtectedJobS3OutputConfigurationOutput`] carries the
/// bucket and the prefix alone), and the role the run makes its own reads and writes as.
#[derive(Debug, Clone)]
pub struct ProtectedJobRecord {
    /// The modelled shape, as every read of this job reports it.
    pub job: ProtectedJob,
    /// When the clock owes this job its terminal status, or `None` once that transition has
    /// been materialized. See [`PROTECTED_JOB_SETTLE_DELAY`].
    pub terminal_due: Option<SystemTime>,
    /// The `ProtectedJobStatus` that falls due at [`Self::terminal_due`]: the outcome of the
    /// job's own run for one `StartProtectedJob` submitted, and
    /// [`PROTECTED_JOB_STATUS_CANCELLED`] for one a cancellation is under way on.
    pub terminal_status: String,
    /// The `ResultFormat` the result configuration in effect asks the results be written in
    /// ("If you don't specify a format, results are written as CSV",
    /// `ProtectedJobS3OutputConfigurationInput$resultFormat`), where the configuration names
    /// an Amazon S3 location at all.
    pub result_format: Option<String>,
    /// The IAM role this job's run makes its own reads and writes as: the role the result
    /// configuration in effect names (`MembershipProtectedJobResultConfiguration$roleArn`, "an
    /// IAM role that is used by Clean Rooms to write protected job results to the result
    /// location"). `None` where none is named, in which case the run signs with the credential
    /// the framework hands this emulator's handlers.
    pub run_as_role_arn: Option<String>,
    /// The Amazon S3 location this job's results are WRITTEN at, which is not always the one the
    /// reported configuration spells: a destination naming the receiving MEMBER is written to
    /// the location that member's own membership configured (see
    /// [`JobResultDestination::written_to`]). `None` where nothing resolves a location, in which
    /// case no result object is written.
    pub result_target: Option<ProtectedJobS3OutputConfigurationOutput>,
}

impl ProtectedJobRecord {
    /// A job stored in the status it is already in, with the clock owing it nothing further.
    #[must_use]
    pub fn settled(job: ProtectedJob) -> Self {
        Self {
            terminal_status: job.status.clone(),
            job,
            terminal_due: None,
            result_format: None,
            run_as_role_arn: None,
            result_target: None,
        }
    }
}

/// One job whose run the clock has made due and this caller has claimed
/// ([`CleanRoomsState::claim_due_protected_jobs`]): the job itself, and the two things its run
/// needs that the modelled shape does not carry.
#[derive(Debug, Clone)]
pub struct ClaimedProtectedJob {
    /// The job as it is stored.
    pub job: ProtectedJob,
    /// See [`ProtectedJobRecord::result_format`].
    pub result_format: Option<String>,
    /// See [`ProtectedJobRecord::run_as_role_arn`].
    pub run_as_role_arn: Option<String>,
    /// See [`ProtectedJobRecord::result_target`].
    pub result_target: Option<ProtectedJobS3OutputConfigurationOutput>,
}

/// The message every operation that addresses a stored protected job reports when the
/// identifier names none under the membership in the path.
///
/// The sentence names the resource class and then the identifier the request carried: `No such
/// protected job: <id>`, which is how this service answers a cancel or a read of a protected
/// job identifier the membership never started. Everything but the identifier is fixed text,
/// and the identifier is the request's own, verbatim. Shared by the read and the update of the
/// same resource, so one lookup reports one sentence.
pub fn protected_job_not_found_message(job_id: &str) -> String {
    format!("No such protected job: {job_id}")
}

/// The message `UpdateProtectedJob` reports when the job it addresses has already settled in
/// a status other than the one the request asks for.
///
/// Stated in the frame this service states its other state refusals in
/// ([`protected_query_not_updatable_message`], the same refusal on the query slice): the
/// identifier of the resource that was refused, the status it is stored in, and the rule those
/// two fail — only a job that is still being processed can be moved to a target status, which
/// is what "updates the processing of a currently running job" leaves room for.
pub fn protected_job_not_updatable_message(
    job_id: &str,
    status: &str,
    target_status: &str,
) -> String {
    format!(
        "You can't update protected job {job_id} to {target_status} status because it's in \
         {status} status. Only a protected job that hasn't finished can be updated."
    )
}

/// How long a protected job took, from its creation until it completed, in milliseconds —
/// what `ProtectedJobStatistics$totalDurationInMillis` reports.
///
/// Never negative and never zero: the run falls due a span after the creation
/// ([`PROTECTED_JOB_SETTLE_DELAY`]), so the duration of a job that completed is at least that
/// span.
fn protected_job_elapsed(job: &ProtectedJob, completed: SystemTime) -> i64 {
    let created = SystemTime::UNIX_EPOCH
        + Duration::from_nanos(u64::try_from(job.create_time.as_nanos()).unwrap_or_default());
    let elapsed = completed
        .duration_since(created)
        .unwrap_or(PROTECTED_JOB_SETTLE_DELAY)
        .max(PROTECTED_JOB_SETTLE_DELAY);
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

/// Whether `account_id` is a PAYER CANDIDATE for this collaboration's job compute costs.
///
/// `JobComputePaymentConfig$isResponsible` says who may pay: it "indicates whether the
/// collaboration creator has configured the collaboration member to pay for query and job
/// compute costs (TRUE) or has not configured the collaboration member to pay (FALSE)", and
/// "one or more members can be configured as payer candidates for query and job compute
/// costs". So an account the creator configured FALSE for is NOT a candidate, whatever it can
/// otherwise do. Where the creator configured nothing for job compute, the account that can
/// run jobs is the candidate — the default its query-compute sibling documents ("if the
/// collaboration creator hasn't specified anyone as the member paying for query compute costs,
/// then the member who can query is the default payer") read for the ability that runs jobs,
/// which is the same default this service fills a membership's accepted responsibility from
/// ([`membership_payment_configuration`]).
pub fn is_job_compute_payer_candidate(record: &CollaborationRecord, account_id: &str) -> bool {
    let Some(grant) = record.grant_for(account_id) else {
        return false;
    };
    match grant
        .payment_configuration
        .as_ref()
        .and_then(|payment| payment.job_compute.as_ref())
    {
        Some(job_compute) => job_compute.is_responsible,
        None => grant
            .member_abilities
            .iter()
            .any(|ability| ability == ABILITY_CAN_RUN_JOB),
    }
}

/// Every account this collaboration may charge its job compute to, in declaration order (the
/// creator, then the `members` list). EMPTY for a collaboration that has no payer candidate for
/// job compute at all, which is a collaboration no job can be run in.
pub fn job_compute_payer_candidates(record: &CollaborationRecord) -> Vec<String> {
    record
        .party_accounts()
        .into_iter()
        .filter(|account| is_job_compute_payer_candidate(record, account))
        .collect()
}

/// What this service answers a job start in a collaboration that has no payer candidate for job
/// compute: the work has nobody to charge, so it is not started. Entirely fixed text — the
/// refusal is about the collaboration's configuration rather than about any value the request
/// carried.
pub const NO_JOB_COMPUTE_PAYER_CANDIDATE_MESSAGE: &str =
    "There are no payer candidates for job compute. You must configure a payer candidate for \
     this collaboration before running a job.";

/// The account that pays for a collaboration's JOB compute costs: the first account the creator
/// configured as responsible for job compute, else the first payer candidate
/// ([`job_compute_payer_candidates`]). `None` when the collaboration has no candidate at all,
/// which leaves the optional member absent rather than guessed.
pub fn job_compute_payer(record: &CollaborationRecord) -> Option<String> {
    let accounts = record.party_accounts();
    let configured = accounts.iter().find(|account| {
        record.grant_for(account).is_some_and(|grant| {
            grant.payment_configuration.is_some_and(|payment| {
                payment
                    .job_compute
                    .is_some_and(|job_compute| job_compute.is_responsible)
            })
        })
    });
    if let Some(account) = configured {
        return Some(account.clone());
    }
    accounts
        .into_iter()
        .find(|account| is_job_compute_payer_candidate(record, account))
}

/// Whether this collaboration holds a member that can RUN JOBS: an account it still holds a
/// grant for, carrying the `CAN_RUN_JOB` ability of the model's `MemberAbility` catalog
/// (CAN_QUERY | CAN_RECEIVE_RESULTS | CAN_RUN_JOB | CAN_EXPORT_QUERY_ANALYSIS_LOG), which
/// `JobComputePaymentConfig$isResponsible` calls the ability of "the member who can run queries
/// and jobs".
///
/// A party the creator has REMOVED is not one of them: a removed member "can't interact with the
/// collaboration", so the ability it was declared with runs nothing
/// ([`CleanRoomsState::collaboration_grant`]).
pub fn collaboration_has_job_runner(record: &CollaborationRecord) -> bool {
    record
        .party_accounts()
        .into_iter()
        .filter(|account| !record.is_removed(account))
        .any(|account| {
            record.grant_for(&account).is_some_and(|grant| {
                grant
                    .member_abilities
                    .iter()
                    .any(|ability| ability == ABILITY_CAN_RUN_JOB)
            })
        })
}

/// The sentence the protected-job plane of a membership is DENIED with when the collaboration
/// behind it holds no member that can run jobs: no account of that collaboration may run or
/// report a job, so there is no protected job to start, read, list or move in it at all.
///
/// Entirely fixed text but for the collaboration, which is the one the addressed membership
/// joined — read from state, because these requests name a membership and never a
/// collaboration.
pub fn no_job_runner_in_collaboration_message(collaboration_id: &str) -> String {
    format!(
        "The action could not be completed because there is no member with CAN_RUN_JOB \
         abilities in collaboration {collaboration_id}."
    )
}

/// Where a protected job's results GO: the configuration a read of the job reports, the Amazon
/// S3 location the rows are really written at, the format they are written in and the role they
/// are written as.
#[derive(Debug, Clone)]
pub struct JobResultDestination {
    /// What `ProtectedJob$resultConfiguration` reports: the destination as the call named it.
    pub configuration: ProtectedJobResultConfigurationOutput,
    /// The Amazon S3 location the result objects are written at, and `None` where nothing
    /// resolves one — a receiving member whose membership configured no default job result
    /// configuration — in which case no object is written rather than one being written
    /// somewhere nobody named.
    pub written_to: Option<ProtectedJobS3OutputConfigurationOutput>,
    /// See [`ProtectedJobRecord::result_format`].
    pub result_format: Option<String>,
    /// See [`ProtectedJobRecord::run_as_role_arn`].
    pub run_as_role_arn: Option<String>,
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// Where the results of a job `membership` starts go, given the `resultConfiguration` the
    /// call carried.
    ///
    /// The destination IN EFFECT is the one the call named
    /// (`StartProtectedJobInput$resultConfiguration`, "the details needed to write the job
    /// results"), else the submitting membership's stored `defaultJobResultConfiguration` —
    /// documented on `CreateMembershipInput$defaultJobResultConfiguration` as "the default job
    /// result configuration".
    ///
    /// Either way the rows are WRITTEN to an Amazon S3 location, because that is the only
    /// location the model lets a membership configure
    /// (`MembershipProtectedJobOutputConfiguration` declares `s3` alone). The call's own
    /// configuration names no location: its union declares `member` alone — the member that
    /// receives the results, reported back as the accounts that "received the results of the
    /// job" (`ProtectedJobOutput$memberList`) — so the location is the one THAT member's
    /// membership in the same collaboration configured, which is the location
    /// `MembershipProtectedJobResultConfiguration$roleArn` calls the one "given by the member
    /// who can receive results".
    ///
    /// `None` when the request named no destination and the membership holds no default, which
    /// leaves the optional member absent and the job's results with nowhere to go.
    pub fn job_result_destination(
        &self,
        requested: Option<ProtectedJobResultConfigurationInput>,
        membership: &Membership,
    ) -> Option<JobResultDestination> {
        let Some(requested) = requested else {
            let destination = self.membership_job_result_location(membership)?;
            return Some(JobResultDestination {
                configuration: ProtectedJobResultConfigurationOutput {
                    output_configuration: ProtectedJobOutputConfigurationOutput::S3(
                        destination.0.clone(),
                    ),
                },
                written_to: Some(destination.0),
                result_format: destination.1,
                run_as_role_arn: destination.2,
            });
        };
        let ProtectedJobOutputConfigurationInput::Member(member) = requested.output_configuration;
        // The results are delivered to that member, so they are written where that member's own
        // membership of this collaboration says its job results go.
        let receiving = self
            .membership_of(&membership.collaboration_id, &member.account_id)
            .cloned();
        let location = receiving
            .as_ref()
            .and_then(|receiving| self.membership_job_result_location(receiving));
        Some(JobResultDestination {
            configuration: ProtectedJobResultConfigurationOutput {
                output_configuration: ProtectedJobOutputConfigurationOutput::Member(
                    ProtectedJobMemberOutputConfigurationOutput {
                        account_id: member.account_id,
                    },
                ),
            },
            written_to: location.as_ref().map(|held| held.0.clone()),
            result_format: location.as_ref().and_then(|held| held.1.clone()),
            run_as_role_arn: location.and_then(|held| held.2),
        })
    }

    /// The Amazon S3 location `membership` configured for its job results, the format they are
    /// written in and the role they are written as — `None` for a membership that configured no
    /// default job result configuration.
    ///
    /// `MembershipProtectedJobOutputConfiguration` declares one member, `s3`, whose shape is the
    /// INPUT side of the location: the output side carries the bucket and the prefix, which is
    /// what a read of the job reports, and the format travels on the stored record.
    fn membership_job_result_location(
        &self,
        membership: &Membership,
    ) -> Option<(
        ProtectedJobS3OutputConfigurationOutput,
        Option<String>,
        Option<String>,
    )> {
        let default = membership.default_job_result_configuration.as_ref()?;
        let MembershipProtectedJobOutputConfiguration::S3(s3) = &default.output_configuration;
        Some((
            ProtectedJobS3OutputConfigurationOutput {
                bucket: s3.bucket.clone(),
                key_prefix: s3.key_prefix.clone(),
            },
            s3.result_format.clone(),
            Some(default.role_arn.clone()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use serde_json::{json, Value};

    use crate::ops::types::{
        IntermediateTableOutputConfiguration, ProtectedJob,
        ProtectedJobMemberOutputConfigurationOutput, ProtectedJobOutputConfigurationOutput,
        ProtectedJobParameters, ProtectedJobResultConfigurationOutput,
        ProtectedJobS3OutputConfigurationOutput,
    };
    use crate::state as st;
    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// Every `ProtectedJobStatus` the model declares
    /// (`smithy_query(query="shape",shape="ProtectedJobStatus")`: SUBMITTED | STARTED |
    /// CANCELLED | CANCELLING | FAILED | SUCCESS), so the status filter is exercised over
    /// the catalog rather than over one status.
    const ALL_PROTECTED_JOB_STATUSES: [&str; 6] = [
        "SUBMITTED",
        "STARTED",
        "CANCELLED",
        "CANCELLING",
        "FAILED",
        "SUCCESS",
    ];

    /// An account that is not the caller's, for a job whose results another member
    /// receives.
    const OTHER_ACCOUNT: &str = "210987654321";

    /// The membership a listing is taken under.
    struct Membership {
        id: String,
        collaboration_id: String,
        arn: String,
    }

    /// A collaboration and the caller's membership in it.
    async fn membership(emulator: &Emulator, name: &str) -> Membership {
        membership_of(
            emulator,
            name,
            &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
            None,
        )
        .await
    }

    /// A collaboration whose CREATOR holds `abilities`, and the caller's membership in it —
    /// carrying `default_job_result_configuration` as its stored default for a job's results.
    async fn membership_of(
        emulator: &Emulator,
        name: &str,
        abilities: &[&str],
        default_job_result_configuration: Option<Value>,
    ) -> Membership {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "job-owner",
                    "creatorMemberAbilities": abilities,
                    "members": [],
                    "queryLogStatus": "DISABLED",
                    "jobLogStatus": "ENABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );

        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();
        let mut body = json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "DISABLED",
            "jobLogStatus": "ENABLED",
        });
        if let Some(configuration) = default_job_result_configuration {
            body["defaultJobResultConfiguration"] = configuration;
        }
        let (status, membership) = emulator
            .cleanrooms("POST", "/memberships", Some(body))
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        Membership {
            id: at(&membership, "/membership/id").to_string(),
            collaboration_id,
            arn: at(&membership, "/membership/arn").to_string(),
        }
    }

    /// One protected job to seed, as the store holds one.
    struct Seeded {
        status: &'static str,
        /// Where the job's results go, which is what the summary's receivers and
        /// intermediate table are derived from; `None` for a job carrying no result
        /// configuration at all.
        output: Option<ProtectedJobOutputConfigurationOutput>,
        job_compute_payer_account_id: Option<&'static str>,
        /// When the job was started, so "most recent first" is checked against times that
        /// really differ.
        created: SystemTime,
    }

    /// Write one protected job into the store and answer its id.
    ///
    /// The store is seeded directly because the rule under test here is which STORED jobs a
    /// listing reports, in which order, in which status and through which projection — and a
    /// job in a status no start call leaves one in (CANCELLED, say) is one only the store can
    /// hold. What `StartProtectedJob` records is pinned where that rule lives
    /// (`crate::ops::start_protected_job`, and the round trip below).
    fn seed(emulator: &Emulator, membership: &Membership, seeded: &Seeded) -> String {
        let id = st::new_uuid();
        let job = ProtectedJob {
            id: id.clone(),
            membership_id: membership.id.clone(),
            membership_arn: membership.arn.clone(),
            create_time: st::to_timestamp(seeded.created),
            job_parameters: Some(ProtectedJobParameters {
                analysis_template_arn: format!(
                    "arn:aws:cleanrooms:{}:{}:membership/{}/analysistemplate/{}",
                    st::DEFAULT_REGION,
                    st::caller_account_id(),
                    membership.id,
                    st::new_uuid()
                ),
                parameters: None,
            }),
            status: seeded.status.to_string(),
            result_configuration: seeded.output.clone().map(|output_configuration| {
                ProtectedJobResultConfigurationOutput {
                    output_configuration,
                }
            }),
            statistics: None,
            result: None,
            error: None,
            compute_configuration: None,
            job_compute_payer_account_id: seeded
                .job_compute_payer_account_id
                .map(str::to_string),
        };
        let state = emulator.store();
        let mut store = state.lock();
        store
            .protected_jobs
            .insert(id.clone(), st::ProtectedJobRecord::settled(job));
        store.protected_job_order.push(id.clone());
        id
    }

    /// A job in `status` whose results go to another member, started `age` ago.
    fn job(status: &'static str, age: Duration) -> Seeded {
        Seeded {
            status,
            output: Some(ProtectedJobOutputConfigurationOutput::Member(
                ProtectedJobMemberOutputConfigurationOutput {
                    account_id: OTHER_ACCOUNT.to_string(),
                },
            )),
            job_compute_payer_account_id: None,
            created: SystemTime::now() - age,
        }
    }

    /// `GET /memberships/{membershipIdentifier}/protectedJobs`, with `query` as the query
    /// string (empty for none).
    async fn list(emulator: &Emulator, membership_id: &str, query: &str) -> (u16, Value) {
        let mut path = format!("/memberships/{membership_id}/protectedJobs");
        if !query.is_empty() {
            path.push('?');
            path.push_str(query);
        }
        emulator.cleanrooms("GET", &path, None).await
    }

    /// The job ids a listing reported, in the order it reported them.
    fn reported_ids(body: &Value) -> Vec<String> {
        body["protectedJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("protectedJobs is a list: {body}"))
            .iter()
            .map(|summary| at(summary, "/id").to_string())
            .collect()
    }

    /// RULE: a listing reports the protected jobs of the membership in the path, most
    /// recent first — no job of another membership, whatever status it is in.
    ///
    /// The rows span the status catalog and two memberships, and the seeded jobs' creation
    /// times differ, so the order reported is checked against the times themselves rather
    /// than against the order the jobs happen to be stored in.
    #[tokio::test]
    async fn a_listing_reports_this_membership_s_jobs_most_recent_first() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-listing-collab").await;
        let other = membership(&emulator, "other-job-listing-collab").await;

        // Oldest first, one job per status of the catalog: each is started a minute
        // before the one after it, and a job of the OTHER membership is interleaved
        // between every pair.
        let mut expected: Vec<String> = Vec::new();
        for (index, status) in ALL_PROTECTED_JOB_STATUSES.iter().enumerate() {
            let age = Duration::from_secs(60 * (ALL_PROTECTED_JOB_STATUSES.len() - index) as u64);
            expected.push(seed(&emulator, &listed, &job(status, age)));
            seed(&emulator, &other, &job(status, age));
        }
        // Most recent first is the reverse of the order they were started in.
        expected.reverse();

        let (status, answered) = list(&emulator, &listed.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        let reported = reported_ids(&answered);
        assert_eq!(
            reported, expected,
            "case {:?}: expected {expected:?} most recent first, got {reported:?}",
            "every status, two memberships"
        );
        assert!(
            answered.get("nextToken").is_none(),
            "a listing that reported every job must hand out no token: {answered}"
        );

        let times: Vec<f64> = answered["protectedJobs"]
            .as_array()
            .expect("protectedJobs is a list")
            .iter()
            .map(|summary| {
                summary["createTime"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("createTime is a timestamp: {summary}"))
            })
            .collect();
        assert!(
            times.windows(2).all(|pair| pair[0] > pair[1]),
            "expected strictly decreasing creation times, got {times:?}"
        );

        let (status, answered) = list(&emulator, &other.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        let reported = reported_ids(&answered);
        assert!(
            reported.iter().all(|id| !expected.contains(id)),
            "the other membership's listing reported this one's jobs: {reported:?}"
        );
    }

    /// RULE: `status` filters the listing to the jobs in exactly that
    /// `ProtectedJobStatus`; without it every job of the membership is reported.
    #[tokio::test]
    async fn a_status_filter_reports_only_the_jobs_in_that_status() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-status-filter-collab").await;

        // Two jobs per status, so a filter that reported one row per status by accident is
        // not mistaken for a filter.
        let mut seeded: Vec<(&str, String)> = Vec::new();
        for round in 0..2u64 {
            for (index, status) in ALL_PROTECTED_JOB_STATUSES.iter().enumerate() {
                let started_nth = round * 6 + index as u64;
                let age = Duration::from_secs(60 * (12 - started_nth));
                seeded.push((status, seed(&emulator, &listed, &job(status, age))));
            }
        }

        for status_filter in ALL_PROTECTED_JOB_STATUSES {
            let mut expected: Vec<String> = seeded
                .iter()
                .filter(|(status, _)| *status == status_filter)
                .map(|(_, id)| id.clone())
                .collect();
            expected.reverse();

            let (status, answered) =
                list(&emulator, &listed.id, &format!("status={status_filter}")).await;
            assert_eq!(
                status, 200,
                "case {status_filter:?}: expected HTTP 200, got {status}: {answered}"
            );
            let reported = reported_ids(&answered);
            assert_eq!(
                reported, expected,
                "case {status_filter:?}: expected {expected:?}, got {reported:?}"
            );
            let reported_statuses: Vec<String> = answered["protectedJobs"]
                .as_array()
                .expect("protectedJobs is a list")
                .iter()
                .map(|summary| at(summary, "/status").to_string())
                .collect();
            assert!(
                reported_statuses
                    .iter()
                    .all(|reported| reported == status_filter),
                "case {status_filter:?}: expected every row in that status, got \
                 {reported_statuses:?}"
            );
        }

        let (status, answered) = list(&emulator, &listed.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        assert_eq!(
            reported_ids(&answered).len(),
            seeded.len(),
            "case {:?}: expected every seeded job, got {answered}",
            "no status filter"
        );
    }

    /// RULE: `maxResults` bounds one page and the `nextToken` it hands back resumes the
    /// SAME listing at the row after it, so paging through reports each job once, in the
    /// order the unpaged listing reports them.
    ///
    /// The rows span the page sizes the model's `MaxResults` range admits around the
    /// listing's own size (1, a size that divides it, one that does not, exactly it, more
    /// than it, and the published maximum).
    #[tokio::test]
    async fn pages_resume_where_the_token_left_off() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-paging-collab").await;

        for (index, status) in ALL_PROTECTED_JOB_STATUSES.iter().enumerate() {
            let age = Duration::from_secs(60 * (ALL_PROTECTED_JOB_STATUSES.len() - index) as u64);
            seed(&emulator, &listed, &job(status, age));
        }
        let (_, whole) = list(&emulator, &listed.id, "").await;
        let whole = reported_ids(&whole);

        // 1 and 100 are the bounds the model declares on `MaxResults` (range 1..100).
        for page_size in [1usize, 2, 4, whole.len(), whole.len() + 1, 100] {
            let mut walked: Vec<String> = Vec::new();
            let mut query = format!("maxResults={page_size}");
            let mut pages = 0;
            loop {
                let (status, answered) = list(&emulator, &listed.id, &query).await;
                assert_eq!(
                    status, 200,
                    "case maxResults={page_size}: expected HTTP 200, got {status}: {answered}"
                );
                let reported = reported_ids(&answered);
                assert!(
                    reported.len() <= page_size,
                    "case maxResults={page_size}: a page reported {} rows: {answered}",
                    reported.len()
                );
                walked.extend(reported);
                pages += 1;
                assert!(
                    pages <= whole.len() + 1,
                    "case maxResults={page_size}: paging did not end after {pages} pages"
                );
                match answered.get("nextToken").and_then(Value::as_str) {
                    Some(token) => query = format!("maxResults={page_size}&nextToken={token}"),
                    None => break,
                }
            }
            assert_eq!(
                walked, whole,
                "case maxResults={page_size}: expected {whole:?}, got {walked:?}"
            );
        }
    }

    /// RULE: a `nextToken` this listing never handed out is refused as invalid input
    /// (`ValidationException`, naming the member), not answered with the first page.
    #[tokio::test]
    async fn a_token_from_no_page_of_this_listing_is_refused() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-bad-token-collab").await;
        seed(&emulator, &listed, &job("SUCCESS", Duration::from_secs(60)));

        let rows = [
            ("not a token at all", "zzzz".to_string()),
            ("a token naming a job of no listing", st::encode_page_token(&st::new_uuid())),
        ];
        for (label, token) in rows {
            let (status, answered) =
                list(&emulator, &listed.id, &format!("nextToken={token}")).await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ValidationException",
                "case {label:?}: expected ValidationException, got {code:?}"
            );
            assert_eq!(
                at(&answered, "/fieldList/0/name"),
                "nextToken",
                "case {label:?}: the refusal must name the member it is about: {answered}"
            );
        }
    }

    /// RULE: each row of a listing is the stored job projected onto the summary — its own
    /// identity, status, creation time and compute payer, plus who receives its results
    /// and the intermediate table it populated, both read off where the job's results go.
    ///
    /// The rows span the `ProtectedJobOutputConfigurationOutput` catalog (member, s3,
    /// intermediate table) and a job carrying no result configuration at all.
    #[tokio::test]
    async fn a_row_reports_the_stored_job_and_where_its_results_go() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-projection-collab").await;

        let table = IntermediateTableOutputConfiguration {
            id: st::new_uuid(),
            arn: format!(
                "arn:aws:cleanrooms:{}:{}:membership/{}/intermediatetable/{}",
                st::DEFAULT_REGION,
                st::caller_account_id(),
                listed.id,
                st::new_uuid()
            ),
            name: "grouped_rows".to_string(),
        };

        struct Row {
            label: &'static str,
            seeded: Seeded,
            /// The accounts the row must report as receiving the results, or `None` for a
            /// configuration that delivers to no member.
            receivers: Option<Vec<String>>,
            /// Whether the row must report an intermediate table.
            intermediate_table: bool,
        }

        let rows = vec![
            Row {
                label: "results to another member",
                seeded: Seeded {
                    status: "SUCCESS",
                    output: Some(ProtectedJobOutputConfigurationOutput::Member(
                        ProtectedJobMemberOutputConfigurationOutput {
                            account_id: OTHER_ACCOUNT.to_string(),
                        },
                    )),
                    job_compute_payer_account_id: Some(OTHER_ACCOUNT),
                    created: SystemTime::now() - Duration::from_secs(240),
                },
                receivers: Some(vec![OTHER_ACCOUNT.to_string()]),
                intermediate_table: false,
            },
            Row {
                label: "results to the submitting membership's own bucket",
                seeded: Seeded {
                    status: "STARTED",
                    output: Some(ProtectedJobOutputConfigurationOutput::S3(
                        ProtectedJobS3OutputConfigurationOutput {
                            bucket: "job-results".to_string(),
                            key_prefix: Some("runs".to_string()),
                        },
                    )),
                    job_compute_payer_account_id: None,
                    created: SystemTime::now() - Duration::from_secs(180),
                },
                receivers: Some(vec![st::caller_account_id().to_string()]),
                intermediate_table: false,
            },
            Row {
                label: "results into an intermediate table",
                seeded: Seeded {
                    status: "SUCCESS",
                    output: Some(ProtectedJobOutputConfigurationOutput::intermediateTable(
                        table.clone(),
                    )),
                    job_compute_payer_account_id: None,
                    created: SystemTime::now() - Duration::from_secs(120),
                },
                receivers: None,
                intermediate_table: true,
            },
            Row {
                label: "no result configuration at all",
                seeded: Seeded {
                    status: "SUBMITTED",
                    output: None,
                    job_compute_payer_account_id: None,
                    created: SystemTime::now() - Duration::from_secs(60),
                },
                receivers: None,
                intermediate_table: false,
            },
        ];

        let mut ids: Vec<(&str, String)> = Vec::new();
        for row in &rows {
            ids.push((row.label, seed(&emulator, &listed, &row.seeded)));
        }

        let (status, answered) = list(&emulator, &listed.id, "").await;
        assert_eq!(status, 200, "expected HTTP 200, got {status}: {answered}");
        let summaries = answered["protectedJobs"]
            .as_array()
            .expect("protectedJobs is a list")
            .clone();

        for (row, (label, id)) in rows.iter().zip(ids.iter()) {
            let summary = summaries
                .iter()
                .find(|summary| at(summary, "/id") == id)
                .unwrap_or_else(|| panic!("case {label:?}: {id} is not in {answered}"));

            assert_eq!(
                at(summary, "/membershipId"),
                listed.id,
                "case {label:?}: expected the submitting membership, got {summary}"
            );
            assert_eq!(
                at(summary, "/membershipArn"),
                listed.arn,
                "case {label:?}: expected the membership's ARN, got {summary}"
            );
            assert_eq!(
                at(summary, "/status"),
                row.seeded.status,
                "case {label:?}: expected the stored status, got {summary}"
            );
            let reported_time = summary["createTime"].as_f64().unwrap_or_default();
            let stored_time = st::to_timestamp(row.seeded.created).as_secs_f64();
            assert!(
                (reported_time - stored_time).abs() < 0.001,
                "case {label:?}: expected createTime {stored_time}, got {reported_time}"
            );
            match row.seeded.job_compute_payer_account_id {
                Some(payer) => assert_eq!(
                    at(summary, "/jobComputePayerAccountId"),
                    payer,
                    "case {label:?}: expected the stored compute payer, got {summary}"
                ),
                None => assert!(
                    summary.get("jobComputePayerAccountId").is_none(),
                    "case {label:?}: a job with no stored compute payer must report none: \
                     {summary}"
                ),
            }

            let receiver_configurations = summary["receiverConfigurations"]
                .as_array()
                .unwrap_or_else(|| panic!("case {label:?}: receiverConfigurations is a list: {summary}"));
            if row.seeded.output.is_none() {
                assert!(
                    receiver_configurations.is_empty(),
                    "case {label:?}: a job whose results have nowhere to go reports no \
                     receiver: {summary}"
                );
            } else {
                assert_eq!(
                    receiver_configurations.len(),
                    1,
                    "case {label:?}: expected one receiver configuration, got {summary}"
                );
                assert_eq!(
                    at(summary, "/receiverConfigurations/0/analysisType"),
                    super::PROTECTED_JOB_ANALYSIS_TYPE_DIRECT_ANALYSIS,
                    "case {label:?}: expected the modelled analysis type, got {summary}"
                );
                let reported_receivers = summary.pointer(
                    "/receiverConfigurations/0/configurationDetails/\
                     directAnalysisConfigurationDetails/receiverAccountIds",
                );
                match &row.receivers {
                    Some(receivers) => {
                        let reported: Vec<String> = reported_receivers
                            .and_then(Value::as_array)
                            .unwrap_or_else(|| {
                                panic!("case {label:?}: expected receiverAccountIds: {summary}")
                            })
                            .iter()
                            .map(|account| account.as_str().unwrap_or_default().to_string())
                            .collect();
                        assert_eq!(
                            &reported, receivers,
                            "case {label:?}: expected receivers {receivers:?}, got {reported:?}"
                        );
                    }
                    None => assert!(
                        reported_receivers.is_none(),
                        "case {label:?}: a configuration that delivers to no member must name \
                         no receiver account: {summary}"
                    ),
                }
            }

            if row.intermediate_table {
                assert_eq!(
                    at(summary, "/intermediateTableConfiguration/id"),
                    table.id,
                    "case {label:?}: expected the populated table, got {summary}"
                );
                assert_eq!(
                    at(summary, "/intermediateTableConfiguration/arn"),
                    table.arn,
                    "case {label:?}: expected the populated table's ARN, got {summary}"
                );
                assert_eq!(
                    at(summary, "/intermediateTableConfiguration/name"),
                    table.name,
                    "case {label:?}: expected the populated table's name, got {summary}"
                );
            } else {
                assert!(
                    summary.get("intermediateTableConfiguration").is_none(),
                    "case {label:?}: a job that populated no intermediate table must report \
                     none: {summary}"
                );
            }
        }
    }

    /// RULE: a membership the store does not hold has no listing at all — the request is
    /// refused as a missing resource, naming the membership it addressed.
    #[tokio::test]
    async fn an_unknown_membership_has_no_listing() {
        let emulator = Emulator::new();
        let listed = membership(&emulator, "job-unknown-membership-collab").await;
        seed(&emulator, &listed, &job("SUCCESS", Duration::from_secs(60)));

        let unknown = st::new_uuid();
        let rows = [
            ("a membership nothing was ever created under", unknown.clone()),
            // A listing is scoped by the membership in the PATH, so the id of another
            // kind of resource names no membership either.
            ("a collaboration's own id", st::new_uuid()),
        ];
        for (label, membership_id) in rows {
            let (status, answered) = list(&emulator, &membership_id, "").await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected =
                st::membership_not_found_message(&membership_id, st::caller_account_id());
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            assert_eq!(
                at(&answered, "/resourceId"),
                membership_id,
                "case {label:?}: the refusal must name the membership addressed: {answered}"
            );
            assert_eq!(
                at(&answered, "/resourceType"),
                st::RESOURCE_TYPE_MEMBERSHIP,
                "case {label:?}: expected the membership resource type: {answered}"
            );
        }
    }

    /// `POST /memberships/{membershipIdentifier}/protectedJobs` — the method and URI the model
    /// binds `StartProtectedJob` to.
    async fn start_job(emulator: &Emulator, membership_id: &str, body: Value) -> (u16, Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/protectedJobs"),
                Some(body),
            )
            .await
    }

    /// `GET /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier}`.
    async fn get_job(emulator: &Emulator, membership_id: &str, job_id: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/protectedJobs/{job_id}"),
                None,
            )
            .await
    }

    /// An `AnalysisTemplateArn` under `membership_id` that NO create ever minted, in the form
    /// the model's pattern declares
    /// (`^arn:aws[-a-z]*:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:membership/[\d\w-]+/analysistemplate/[\d\w-]+$`).
    fn absent_analysis_template_arn(membership_id: &str) -> String {
        format!(
            "arn:aws:cleanrooms:{}:{}:membership/{membership_id}/analysistemplate/{}",
            st::DEFAULT_REGION,
            st::caller_account_id(),
            st::new_uuid()
        )
    }

    /// The PySpark analysis the templates of this suite hold: it raises at once, so a job whose
    /// run falls due settles in the terminal FAILED status without this suite depending on the
    /// data plane a successful run reads. What a run that succeeds COMPUTES is pinned where that
    /// rule lives (`crate::state::protected_job_run`, and the router's own suite).
    const RAISING_ANALYSIS: &str = "def entrypoint(context):\n    raise ValueError(\"no rows\")\n";

    /// Create a PySpark analysis template under `membership_id` and answer its ARN — the
    /// analysis a job of that membership names, which `StartProtectedJob` resolves in the
    /// membership's collaboration before it accepts the job.
    async fn analysis_template_arn(emulator: &Emulator, membership_id: &str, name: &str) -> String {
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/analysistemplates"),
                Some(json!({
                    "name": name,
                    "format": "PYSPARK_1_0",
                    "source": { "text": RAISING_ANALYSIS },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateAnalysisTemplate answered {created}"
        );
        at(&created, "/analysisTemplate/arn").to_string()
    }

    /// A minimal valid `StartProtectedJob` body: the required `type` and the job parameters
    /// naming `template_arn`.
    fn minimal_job_body(template_arn: &str) -> Value {
        json!({
            "type": "PYSPARK",
            "jobParameters": { "analysisTemplateArn": template_arn },
        })
    }

    /// The protected job without the members the CLOCK moves, so a round-trip comparison is not
    /// a race against the run the job is owed.
    fn without_clock_moved_members(job: &Value) -> Value {
        let mut held = job.clone();
        if let Some(members) = held.as_object_mut() {
            for member in ["status", "statistics", "result", "error"] {
                members.remove(member);
            }
        }
        held
    }

    /// How long a poll waits for the run a job is owed to have happened.
    ///
    /// Generous rather than tight: the outcome is due a span after the start call, so this
    /// deadline is only the point at which the run is declared never to have happened — a loaded
    /// host must not be the thing that trips it.
    const RUN_PATIENCE: Duration = Duration::from_secs(120);

    /// How often that poll asks again.
    const RUN_POLL: Duration = Duration::from_millis(25);

    /// Read the job until it reports a terminal status, and answer it. Waits for the CONDITION,
    /// never for a fixed time.
    async fn settled(emulator: &Emulator, membership_id: &str, job_id: &str) -> Value {
        let deadline = std::time::Instant::now() + RUN_PATIENCE;
        loop {
            let (status, answered) = get_job(emulator, membership_id, job_id).await;
            assert_eq!(status, 200, "reading job {job_id} answered {answered}");
            let job = answered["protectedJob"].clone();
            if st::protected_job_is_terminal(at(&job, "/status")) {
                return job;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the job never reached a terminal status, last read {job}"
            );
            ::tokio::time::sleep(RUN_POLL).await;
        }
    }

    /// What a row of the start/read round-trip table expects of the members the SERVICE decides.
    /// `Value::Null` means the member must be ABSENT from the response.
    struct Expected {
        result_configuration: Value,
        compute_configuration: Value,
        job_compute_payer_account_id: Value,
    }

    /// One row of that table: the membership the job is started against and the body it is
    /// started with.
    struct JobCase {
        label: &'static str,
        /// The creator's abilities, which decide who pays for the job compute.
        abilities: &'static [&'static str],
        /// The membership's stored default for a job's results.
        default_job_result_configuration: Option<Value>,
        /// What the call itself carries beside the required members.
        extra: Value,
        expected: Expected,
    }

    /// The membership default this suite stores: an Amazon S3 location, as the one member
    /// `MembershipProtectedJobOutputConfiguration` declares.
    fn membership_default_job_result_configuration(result_format: &str) -> Value {
        json!({
            "outputConfiguration": {
                "s3": {
                    "resultFormat": result_format,
                    "bucket": "job-results",
                    "keyPrefix": "runs/",
                },
            },
            "roleArn": format!(
                "arn:aws:iam::{}:role/clean-rooms-jobs",
                st::caller_account_id()
            ),
        })
    }

    /// RULE: a protected job is recorded against PERSISTED membership state and every member of
    /// the response is computed from that state — the ids and ARNs from the stored membership,
    /// the result configuration from the request else the membership's stored default for a
    /// job, the job-compute payer from the collaboration's payer candidate — so a later
    /// `GetProtectedJob` reports exactly what the start call returned.
    ///
    /// The rows vary what the rule generalises over: where the result configuration comes from
    /// (the call, the membership's default, nowhere), which output configuration it names,
    /// whether the call names the compute and the payer itself, and which abilities the
    /// collaboration granted.
    #[tokio::test]
    async fn start_protected_job_persists_and_get_protected_job_returns_it_unchanged() {
        let cases = [
            JobCase {
                label: "no result configuration anywhere",
                abilities: &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
                default_job_result_configuration: None,
                extra: json!({}),
                expected: Expected {
                    result_configuration: Value::Null,
                    compute_configuration: Value::Null,
                    // The creator holds CAN_RUN_JOB, so it is the collaboration's own payer
                    // candidate for job compute.
                    job_compute_payer_account_id: json!(st::caller_account_id()),
                },
            },
            JobCase {
                label: "the membership's stored default, written as CSV",
                abilities: &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
                default_job_result_configuration: Some(
                    membership_default_job_result_configuration("CSV"),
                ),
                extra: json!({}),
                expected: Expected {
                    // The output side of the location carries the bucket and the prefix; the
                    // format is no member of the shape a read reports.
                    result_configuration: json!({
                        "outputConfiguration": {
                            "s3": { "bucket": "job-results", "keyPrefix": "runs/" },
                        },
                    }),
                    compute_configuration: Value::Null,
                    job_compute_payer_account_id: json!(st::caller_account_id()),
                },
            },
            JobCase {
                label: "the call's own member output, with the compute it asks for",
                abilities: &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
                default_job_result_configuration: Some(
                    membership_default_job_result_configuration("PARQUET"),
                ),
                extra: json!({
                    "resultConfiguration": {
                        "outputConfiguration": { "member": { "accountId": OTHER_ACCOUNT } },
                    },
                    "computeConfiguration": { "worker": { "type": "CR.4X", "number": 8 } },
                }),
                expected: Expected {
                    // The call's own configuration is what is in effect, so the membership's
                    // default is not what the job reports.
                    result_configuration: json!({
                        "outputConfiguration": { "member": { "accountId": OTHER_ACCOUNT } },
                    }),
                    compute_configuration: json!({
                        "worker": { "type": "CR.4X", "number": 8 },
                    }),
                    job_compute_payer_account_id: json!(st::caller_account_id()),
                },
            },
            JobCase {
                label: "a payer the call names itself",
                abilities: &["CAN_RUN_JOB"],
                default_job_result_configuration: None,
                extra: json!({ "jobComputePayerAccountId": st::caller_account_id() }),
                expected: Expected {
                    result_configuration: Value::Null,
                    compute_configuration: Value::Null,
                    job_compute_payer_account_id: json!(st::caller_account_id()),
                },
            },
            JobCase {
                label: "a collaboration that granted no job ability to pay for",
                abilities: &["CAN_RUN_JOB", "CAN_QUERY"],
                default_job_result_configuration: None,
                extra: json!({}),
                expected: Expected {
                    result_configuration: Value::Null,
                    compute_configuration: Value::Null,
                    job_compute_payer_account_id: json!(st::caller_account_id()),
                },
            },
        ];

        for (index, case) in cases.iter().enumerate() {
            let emulator = Emulator::new();
            let joined = membership_of(
                &emulator,
                &format!("job-start-collab-{index}"),
                case.abilities,
                case.default_job_result_configuration.clone(),
            )
            .await;

            let template_arn =
                analysis_template_arn(&emulator, &joined.id, &format!("job-start-{index}")).await;
            let mut body = minimal_job_body(&template_arn);
            if let Some(extra) = case.extra.as_object() {
                for (member, value) in extra {
                    body[member.as_str()] = value.clone();
                }
            }
            // The runtime configuration the response carries is the one the call named, and a
            // call that named none still carries the EMPTY map
            // (`ProtectedJobParameters$parameters`).
            let mut parameters = body["jobParameters"].clone();
            parameters["parameters"] = json!({});

            let (status, answered) = start_job(&emulator, &joined.id, body).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected HTTP 200, got {status}: {answered}",
                case.label
            );
            let job = answered["protectedJob"].clone();

            let id = at(&job, "/id").to_string();
            assert!(
                st::new_uuid().len() == id.len()
                    && id
                        .chars()
                        .all(|held| held.is_ascii_hexdigit() || held == '-'),
                "case {:?}: the id is a minted UUID, got {id:?}",
                case.label
            );
            assert_eq!(
                at(&job, "/membershipId"),
                joined.id,
                "case {:?}: expected the stored membership, got {job}",
                case.label
            );
            assert_eq!(
                at(&job, "/membershipArn"),
                joined.arn,
                "case {:?}: expected the stored membership's ARN, got {job}",
                case.label
            );
            assert!(
                job["createTime"].as_f64().is_some_and(|at| at > 0.0),
                "case {:?}: the job carries the instant it was created, got {job}",
                case.label
            );
            assert_eq!(
                at(&job, "/status"),
                st::PROTECTED_JOB_STATUS_SUBMITTED,
                "case {:?}: a job the service has accepted and not run is SUBMITTED, got {job}",
                case.label
            );
            assert_eq!(
                job["jobParameters"], parameters,
                "case {:?}: the job reports the parameters it was started with, got {job}",
                case.label
            );
            assert!(
                job.get("result").is_none()
                    && job.get("statistics").is_none()
                    && job.get("error").is_none(),
                "case {:?}: nothing has run yet, so there is no result, duration or error: \
                 {job}",
                case.label
            );
            for (member, expected) in [
                ("resultConfiguration", &case.expected.result_configuration),
                ("computeConfiguration", &case.expected.compute_configuration),
                (
                    "jobComputePayerAccountId",
                    &case.expected.job_compute_payer_account_id,
                ),
            ] {
                match expected {
                    Value::Null => assert!(
                        job.get(member).is_none(),
                        "case {:?}: {member} must be absent, got {job}",
                        case.label
                    ),
                    expected => assert_eq!(
                        &job[member], expected,
                        "case {:?}: expected {member} {expected}, got {job}",
                        case.label
                    ),
                }
            }

            // ROUND TRIP: the same job read back reports exactly what the start call returned,
            // but for the members the clock moves.
            let (status, read) = get_job(&emulator, &joined.id, &id).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected HTTP 200 reading the job back, got {status}: {read}",
                case.label
            );
            assert_eq!(
                without_clock_moved_members(&read["protectedJob"]),
                without_clock_moved_members(&job),
                "case {:?}: the read must report the stored job, got {read}",
                case.label
            );
        }
    }

    /// RULE: a start is refused by the STATE it was made against — a membership the store does
    /// not hold, a membership whose collaboration is gone, a collaboration no member can run
    /// jobs in, a caller the collaboration granted no `CAN_RUN_JOB` ability, an analysis
    /// template the collaboration does not hold, and a payer the collaboration does not hold are
    /// each refused with the error the model declares for that condition.
    #[tokio::test]
    async fn start_protected_job_is_refused_by_the_state_it_was_made_against() {
        let emulator = Emulator::new();
        let joined = membership(&emulator, "job-refusal-collab").await;
        let joined_template = analysis_template_arn(&emulator, &joined.id, "job-refusal").await;
        let unknown_membership = st::new_uuid();

        // A membership the store does not hold.
        let (status, answered) = start_job(
            &emulator,
            &unknown_membership,
            minimal_job_body(&absent_analysis_template_arn(&unknown_membership)),
        )
        .await;
        assert_eq!(
            status, 404,
            "an unknown membership is a missing resource, got {status}: {answered}"
        );
        assert_eq!(error_code(&answered), "ResourceNotFoundException");
        assert_eq!(
            error_message(&answered),
            st::membership_not_found_message(&unknown_membership, st::caller_account_id()),
            "the refusal must name the membership addressed: {answered}"
        );
        assert_eq!(at(&answered, "/resourceId"), unknown_membership);
        assert_eq!(at(&answered, "/resourceType"), st::RESOURCE_TYPE_MEMBERSHIP);

        // A payer the collaboration does not hold.
        let mut body = minimal_job_body(&joined_template);
        body["jobComputePayerAccountId"] = json!(OTHER_ACCOUNT);
        let (status, answered) = start_job(&emulator, &joined.id, body).await;
        assert_eq!(
            status, 400,
            "a payer outside the collaboration is invalid input, got {status}: {answered}"
        );
        assert_eq!(error_code(&answered), "ValidationException");
        assert_eq!(
            at(&answered, "/fieldList/0/name"),
            "jobComputePayerAccountId",
            "the refusal must name the member it is about: {answered}"
        );
        assert!(
            error_message(&answered).contains(OTHER_ACCOUNT),
            "the refusal must name the account it refused: {answered}"
        );

        // An analysis template the collaboration does not hold.
        let absent_template = absent_analysis_template_arn(&joined.id);
        let (status, answered) =
            start_job(&emulator, &joined.id, minimal_job_body(&absent_template)).await;
        assert_eq!(
            status, 404,
            "an analysis nothing holds is a missing resource, got {status}: {answered}"
        );
        assert_eq!(error_code(&answered), "ResourceNotFoundException");
        assert_eq!(
            error_message(&answered),
            st::analysis_template_not_found_in_collaboration_message(
                &absent_template,
                &joined.collaboration_id
            ),
            "the refusal must name the analysis and the collaboration it was looked for in: \
             {answered}"
        );

        // A collaboration no member of which can run jobs at all.
        let no_jobs = membership_of(
            &emulator,
            "job-ability-collab",
            &["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
            None,
        )
        .await;
        let (status, answered) = start_job(
            &emulator,
            &no_jobs.id,
            minimal_job_body(&absent_analysis_template_arn(&no_jobs.id)),
        )
        .await;
        assert_eq!(
            status, 403,
            "a collaboration with no job runner runs nothing, got {status}: {answered}"
        );
        assert_eq!(error_code(&answered), "AccessDeniedException");
        assert_eq!(
            error_message(&answered),
            st::no_job_runner_in_collaboration_message(&no_jobs.collaboration_id),
            "the denial must name the collaboration that can run no job: {answered}"
        );

        // A caller the collaboration granted no CAN_RUN_JOB ability, in a collaboration where
        // ANOTHER member holds it. The analysis the call names exists nowhere, so this also
        // pins that the authorization decision precedes the analysis lookup.
        let not_mine = membership_paying(
            &emulator,
            "job-other-runner-collab",
            &["CAN_QUERY"],
            None,
            json!([{
                "accountId": OTHER_ACCOUNT,
                "displayName": "the runner",
                "memberAbilities": ["CAN_RUN_JOB"],
            }]),
            None,
        )
        .await;
        let (status, answered) = start_job(
            &emulator,
            &not_mine.id,
            minimal_job_body(&absent_analysis_template_arn(&not_mine.id)),
        )
        .await;
        assert_eq!(
            status, 403,
            "running a job without the ability is denied, got {status}: {answered}"
        );
        assert_eq!(error_code(&answered), "AccessDeniedException");
        assert_eq!(
            error_message(&answered),
            st::member_ability_denied_message(
                &not_mine.id,
                &not_mine.collaboration_id,
                st::ABILITY_CAN_RUN_JOB
            ),
            "the denial must name the membership, its collaboration and the ability to add: \
             {answered}"
        );

        // A membership whose collaboration has been deleted.
        let (status, deleted) = emulator
            .cleanrooms(
                "DELETE",
                &format!("/collaborations/{}", joined.collaboration_id),
                None,
            )
            .await;
        assert!(
            (200..300).contains(&status),
            "setup: DeleteCollaboration answered {status}: {deleted}"
        );
        let (status, answered) =
            start_job(&emulator, &joined.id, minimal_job_body(&joined_template)).await;
        assert_eq!(
            status, 404,
            "a membership whose collaboration is gone has nothing to run against, got {status}: \
             {answered}"
        );
        assert_eq!(error_code(&answered), "ResourceNotFoundException");
        assert_eq!(
            at(&answered, "/resourceType"),
            st::RESOURCE_TYPE_COLLABORATION,
            "the refusal must name what was missing: {answered}"
        );
    }

    /// A collaboration whose creator holds `abilities` and carries `creator_payment` (absent
    /// where it is `None`), with `members` declared beside it, and the caller's membership in it
    /// — carrying `default_job_result_configuration` as its stored default for a job's results.
    async fn membership_paying(
        emulator: &Emulator,
        name: &str,
        abilities: &[&str],
        creator_payment: Option<Value>,
        members: Value,
        default_job_result_configuration: Option<Value>,
    ) -> Membership {
        let mut collaboration_body = json!({
            "name": name,
            "creatorDisplayName": "job-owner",
            "creatorMemberAbilities": abilities,
            "members": members,
            "queryLogStatus": "DISABLED",
            "jobLogStatus": "ENABLED",
        });
        if let Some(payment) = creator_payment {
            collaboration_body["creatorPaymentConfiguration"] = payment;
        }
        let (status, collaboration) = emulator
            .cleanrooms("POST", "/collaborations", Some(collaboration_body))
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );
        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();
        let mut body = json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "DISABLED",
            "jobLogStatus": "ENABLED",
        });
        if let Some(configuration) = default_job_result_configuration {
            body["defaultJobResultConfiguration"] = configuration;
        }
        let (status, membership) = emulator.cleanrooms("POST", "/memberships", Some(body)).await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        Membership {
            id: at(&membership, "/membership/id").to_string(),
            collaboration_id,
            arn: at(&membership, "/membership/arn").to_string(),
        }
    }

    /// One row of the payer-candidate table: how the collaboration configured who pays for job
    /// compute, and whether a job may be run in it at all.
    struct PayerCase {
        label: &'static str,
        abilities: &'static [&'static str],
        /// The creator's `PaymentConfiguration`, absent where the row configures none.
        creator_payment: Option<Value>,
        /// The `members` the collaboration declares beside the creator.
        members: Value,
        /// What the start call carries beside the required members.
        extra: Value,
        /// The account the accepted job reports as its job-compute payer, and `None` for a row
        /// whose start must be REFUSED.
        payer: Option<&'static str>,
    }

    /// A `PaymentConfiguration` carrying the required query-compute responsibility and, where
    /// `job_compute` says so, the job-compute one.
    fn payment_configuration(query_compute: bool, job_compute: Option<bool>) -> Value {
        let mut held = json!({ "queryCompute": { "isResponsible": query_compute } });
        if let Some(job_compute) = job_compute {
            held["jobCompute"] = json!({ "isResponsible": job_compute });
        }
        held
    }

    /// RULE: a protected job is started only in a collaboration that has a PAYER CANDIDATE for
    /// job compute — an account the creator configured responsible for it, or, where the creator
    /// configured nothing for job compute, the account that can run jobs. A collaboration whose
    /// configuration leaves none is refused with the modelled `ValidationException` before any
    /// job state is written, so nothing is listed for that membership afterwards.
    ///
    /// The rows vary what the rule generalises over: whether job compute was configured at all,
    /// what it was configured to, WHICH party it was configured on, and whether the call names a
    /// payer itself.
    #[tokio::test]
    async fn start_protected_job_needs_a_job_compute_payer_candidate() {
        let cases = [
            PayerCase {
                label: "the creator declines job compute",
                abilities: &["CAN_QUERY", "CAN_RUN_JOB"],
                creator_payment: Some(payment_configuration(true, Some(false))),
                members: json!([]),
                extra: json!({}),
                payer: None,
            },
            PayerCase {
                label: "the creator declines job compute and the call names itself as payer",
                abilities: &["CAN_QUERY", "CAN_RUN_JOB"],
                creator_payment: Some(payment_configuration(true, Some(false))),
                members: json!([]),
                extra: json!({ "jobComputePayerAccountId": st::caller_account_id() }),
                payer: None,
            },
            PayerCase {
                label: "the creator is configured responsible for job compute",
                abilities: &["CAN_QUERY", "CAN_RUN_JOB"],
                creator_payment: Some(payment_configuration(true, Some(true))),
                members: json!([]),
                extra: json!({}),
                payer: Some(st::caller_account_id()),
            },
            PayerCase {
                label: "nothing is configured for job compute, and the creator can run jobs",
                abilities: &["CAN_RUN_JOB"],
                creator_payment: None,
                members: json!([]),
                extra: json!({}),
                payer: Some(st::caller_account_id()),
            },
            PayerCase {
                label: "a payment configuration that says nothing about job compute",
                abilities: &["CAN_QUERY", "CAN_RUN_JOB"],
                creator_payment: Some(payment_configuration(true, None)),
                members: json!([]),
                extra: json!({}),
                payer: Some(st::caller_account_id()),
            },
            PayerCase {
                label: "another member is the configured payer while the creator declines",
                abilities: &["CAN_QUERY", "CAN_RUN_JOB"],
                creator_payment: Some(payment_configuration(true, Some(false))),
                members: json!([{
                    "accountId": OTHER_ACCOUNT,
                    "displayName": "the payer",
                    "memberAbilities": ["CAN_RECEIVE_RESULTS"],
                    "paymentConfiguration": payment_configuration(false, Some(true)),
                }]),
                extra: json!({}),
                payer: Some(OTHER_ACCOUNT),
            },
        ];

        for (index, case) in cases.iter().enumerate() {
            let label = case.label;
            let emulator = Emulator::new();
            let joined = membership_paying(
                &emulator,
                &format!("job-payer-collab-{index}"),
                case.abilities,
                case.creator_payment.clone(),
                case.members.clone(),
                None,
            )
            .await;

            let template_arn =
                analysis_template_arn(&emulator, &joined.id, &format!("job-payer-{index}")).await;
            let mut body = minimal_job_body(&template_arn);
            if let Some(extra) = case.extra.as_object() {
                for (member, value) in extra {
                    body[member.as_str()] = value.clone();
                }
            }
            let (status, answered) = start_job(&emulator, &joined.id, body).await;

            let Some(payer) = case.payer else {
                assert_eq!(
                    status, 400,
                    "case {label:?}: a collaboration with no payer candidate refuses the start, \
                     got {status}: {answered}"
                );
                assert_eq!(
                    error_code(&answered),
                    "ValidationException",
                    "case {label:?}: unexpected error code: {answered}"
                );
                assert_eq!(
                    error_message(&answered),
                    st::NO_JOB_COMPUTE_PAYER_CANDIDATE_MESSAGE,
                    "case {label:?}: unexpected refusal sentence: {answered}"
                );
                // And NOTHING was written: the refusal happens before any job state.
                let (status, listed) = list(&emulator, &joined.id, "").await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: ListProtectedJobs answered {status}: {listed}"
                );
                assert!(
                    reported_ids(&listed).is_empty(),
                    "case {label:?}: a refused start leaves no job behind, got {listed}"
                );
                continue;
            };

            assert_eq!(
                status, 200,
                "case {label:?}: a collaboration with a payer candidate accepts the start, got \
                 {status}: {answered}"
            );
            assert_eq!(
                at(&answered, "/protectedJob/jobComputePayerAccountId"),
                payer,
                "case {label:?}: expected the payer candidate {payer:?}: {answered}"
            );
            let (status, listed) = list(&emulator, &joined.id, "").await;
            assert_eq!(
                status, 200,
                "case {label:?}: ListProtectedJobs answered {status}: {listed}"
            );
            assert_eq!(
                reported_ids(&listed),
                vec![at(&answered, "/protectedJob/id").to_string()],
                "case {label:?}: the accepted job is the one the membership lists, got {listed}"
            );
        }
    }

    /// One row of the destination table: how the start call names where the results go, and the
    /// Amazon S3 location the rows are written at for it.
    struct DestinationCase {
        label: &'static str,
        /// The `resultConfiguration` the call carries, absent where it carries none.
        requested: Option<Value>,
        /// What `ProtectedJob$resultConfiguration` must report back.
        reported: Value,
        /// The `(bucket, keyPrefix)` the results are written at, and `None` where nothing
        /// resolves a location.
        written_to: Option<(&'static str, &'static str)>,
    }

    /// RULE: a protected job's results are WRITTEN to the Amazon S3 location in effect for its
    /// destination — the location the submitting membership configured when the call names no
    /// destination, and the location the RECEIVING member's own membership configured when the
    /// call names that member (the only destination the input union can name) — so a job whose
    /// results are delivered to a member still has them written where that member's membership
    /// says, rather than nowhere.
    ///
    /// The rows vary how the destination is named: not at all, the submitting account as the
    /// receiver, and a member of the collaboration that holds no membership (so no location
    /// resolves and nothing is written).
    #[tokio::test]
    async fn a_job_writes_its_results_where_the_destination_in_effect_points() {
        let cases = [
            DestinationCase {
                label: "no destination named, so the membership's own default",
                requested: None,
                reported: json!({
                    "outputConfiguration": {
                        "s3": { "bucket": "job-results", "keyPrefix": "runs/" },
                    },
                }),
                written_to: Some(("job-results", "runs/")),
            },
            DestinationCase {
                label: "the submitting account as the receiving member",
                requested: Some(json!({
                    "outputConfiguration": { "member": { "accountId": st::caller_account_id() } },
                })),
                reported: json!({
                    "outputConfiguration": { "member": { "accountId": st::caller_account_id() } },
                }),
                written_to: Some(("job-results", "runs/")),
            },
            DestinationCase {
                label: "a member of the collaboration that never joined it",
                requested: Some(json!({
                    "outputConfiguration": { "member": { "accountId": OTHER_ACCOUNT } },
                })),
                reported: json!({
                    "outputConfiguration": { "member": { "accountId": OTHER_ACCOUNT } },
                }),
                written_to: None,
            },
        ];

        for (index, case) in cases.iter().enumerate() {
            let label = case.label;
            let emulator = Emulator::new();
            let joined = membership_paying(
                &emulator,
                &format!("job-destination-collab-{index}"),
                &["CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
                None,
                json!([{
                    "accountId": OTHER_ACCOUNT,
                    "displayName": "the receiver",
                    "memberAbilities": ["CAN_RECEIVE_RESULTS"],
                }]),
                Some(membership_default_job_result_configuration("CSV")),
            )
            .await;

            let template_arn =
                analysis_template_arn(&emulator, &joined.id, &format!("job-destination-{index}"))
                    .await;
            let mut body = minimal_job_body(&template_arn);
            if let Some(requested) = case.requested.clone() {
                body["resultConfiguration"] = requested;
            }
            let (status, answered) = start_job(&emulator, &joined.id, body).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {answered}"
            );
            assert_eq!(
                answered["protectedJob"]["resultConfiguration"], case.reported,
                "case {label:?}: expected the destination the call named to be reported: \
                 {answered}"
            );

            // The location the rows are written at is the one the destination resolves to, which
            // the reported configuration does not always spell.
            let job_id = at(&answered, "/protectedJob/id").to_string();
            let state = emulator.store();
            let store = state.lock();
            let record = store
                .protected_jobs
                .get(&job_id)
                .unwrap_or_else(|| panic!("case {label:?}: the job was not persisted"));
            let written = record
                .result_target
                .as_ref()
                .map(|target| (target.bucket.clone(), target.key_prefix.clone()));
            let expected = case
                .written_to
                .map(|(bucket, prefix)| (bucket.to_string(), Some(prefix.to_string())));
            assert_eq!(
                written, expected,
                "case {label:?}: expected the results to be written at {expected:?}, got \
                 {written:?}"
            );
            // A location that resolved carries the format and the role that membership
            // configured for its job results; one that did not carries neither.
            assert_eq!(
                record.result_format.is_some(),
                case.written_to.is_some(),
                "case {label:?}: the format follows the location, got {:?}",
                record.result_format
            );
            assert_eq!(
                record.run_as_role_arn.is_some(),
                case.written_to.is_some(),
                "case {label:?}: the role follows the location, got {:?}",
                record.run_as_role_arn
            );
        }
    }

    /// RULE: a protected job is addressed under the membership that started it, so an identifier
    /// that names no job of the membership in the path is a missing resource — even when
    /// another membership holds a job under it.
    #[tokio::test]
    async fn get_protected_job_is_addressed_under_the_membership_that_started_it() {
        let emulator = Emulator::new();
        let owner = membership(&emulator, "job-read-collab").await;
        let other = membership(&emulator, "other-job-read-collab").await;

        let template_arn = analysis_template_arn(&emulator, &owner.id, "job-read").await;
        let (status, started) =
            start_job(&emulator, &owner.id, minimal_job_body(&template_arn)).await;
        assert_eq!(status, 200, "setup: StartProtectedJob answered {started}");
        let job_id = at(&started, "/protectedJob/id").to_string();

        let rows = [
            ("the job of another membership", other.id.clone(), job_id.clone()),
            ("a job id nothing was created under", owner.id.clone(), st::new_uuid()),
        ];
        for (label, membership_id, addressed) in rows {
            let (status, answered) = get_job(&emulator, &membership_id, &addressed).await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ResourceNotFoundException",
                "case {label:?}: unexpected error code: {answered}"
            );
            let expected = st::protected_job_not_found_message(&addressed);
            assert_eq!(
                error_message(&answered),
                expected,
                "case {label:?}: expected {expected:?}: {answered}"
            );
            assert_eq!(
                at(&answered, "/resourceId"),
                addressed,
                "case {label:?}: the refusal must name the job addressed: {answered}"
            );
        }

        // And the membership that started it reads it.
        let (status, answered) = get_job(&emulator, &owner.id, &job_id).await;
        assert_eq!(status, 200, "the owning membership reads its own job: {answered}");
        assert_eq!(at(&answered, "/protectedJob/id"), job_id);
    }

    /// RULE: the analysis a job runs is the STORED analysis template its parameters name, read
    /// again when the run falls due, so a job whose template is no longer stored by then settles
    /// in FAILED reporting the category of a referenced resource that does not exist — never a
    /// SUCCESS with results nothing computed.
    ///
    /// A start naming a template the collaboration does not hold is refused outright, so the
    /// only way a job reaches its run without one is for the template to be DELETED after the
    /// job was accepted, which is what this drives.
    #[tokio::test]
    async fn a_job_naming_an_analysis_template_nothing_holds_fails_as_a_missing_resource() {
        let emulator = Emulator::new();
        let joined = membership(&emulator, "job-missing-analysis-collab").await;
        let arn = analysis_template_arn(&emulator, &joined.id, "job-missing-analysis").await;
        let body = minimal_job_body(&arn);

        let (status, started) = start_job(&emulator, &joined.id, body).await;
        assert_eq!(status, 200, "setup: StartProtectedJob answered {started}");

        // The analysis goes away before the run the clock owes this job falls due: nothing has
        // read the job yet, and only a read performs that run.
        let (status, deleted) = emulator
            .cleanrooms(
                "DELETE",
                &format!(
                    "/memberships/{}/analysistemplates/{}",
                    joined.id,
                    st::analysis_template_id_of_arn(&arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 204,
            "setup: DeleteAnalysisTemplate answered {status}: {deleted}"
        );
        let job_id = at(&started, "/protectedJob/id").to_string();

        let job = settled(&emulator, &joined.id, &job_id).await;
        assert_eq!(
            at(&job, "/status"),
            st::PROTECTED_JOB_STATUS_FAILED,
            "a job whose analysis does not exist did not run, got {job}"
        );
        assert_eq!(
            at(&job, "/error/code"),
            st::PROTECTED_JOB_ERROR_CODE_RESOURCE_NOT_FOUND,
            "unexpected failure category, got {job}"
        );
        assert!(
            at(&job, "/error/message").contains(&arn),
            "the failure must name the analysis template it could not find, got {job}"
        );
        assert_eq!(
            job["error"]["retry"]["retryable"].as_bool(),
            Some(false),
            "a job naming a template nothing holds is no more runnable on a retry, got {job}"
        );
        assert!(
            job.get("result").is_none(),
            "a job that produced nothing reports no result, got {job}"
        );
        // Its processing still ENDED, so the duration it occupied is reported: the statistics
        // are about the job's execution, not about what it produced.
        assert!(
            job["statistics"]["totalDurationInMillis"]
                .as_i64()
                .is_some_and(|millis| millis > 0),
            "a job whose run ended in a failure still reports how long it took, got {job}"
        );
    }
}
