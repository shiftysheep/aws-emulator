// SPDX-License-Identifier: CC0-1.0

//! The threat model JOBS started from a stored threat model: each "a threat model job,
//! which is an execution instance of a threat model" (source: the `ThreatModelJob` shape
//! doc).
//!
//! One concern, one module: the record a start writes, the projections every threat model
//! job response is answered from, the form the job's id takes, how many one threat model
//! may hold, and the one clock-owed transition a job's status follows. Every operation of a
//! threat model job — the start, the batch read, and the stop and listing paths implemented
//! after them — reads and writes THIS record, so none of them keeps a second copy of a job.
//!
//! Unlike the threat model it runs ([`super::ThreatModelRecord`]), a job is not a
//! configuration: it is reported in a non-terminal status while it runs and is owed a
//! terminal one by the clock ([`super::JOB_SETTLE_AFTER`]), so the instant that outcome
//! falls due is stored on the record and materialised by the next call that reads it, never
//! slept on.
//!
//! The members this emulator leaves absent, or reports as EMPTY, on every projection are the
//! RESULTS of the analysis: the system overview, and the steps, the execution context and the
//! document locations of the execution. Nothing analyses the configured inputs here, so
//! reporting an entry of any of them would be reporting an outcome no work produced — the
//! three collections are still PRESENT on the wire, as empty arrays, because that is how a
//! job that holds no entry of one reports it. The error information is a result too, but one
//! this emulator does produce: a job the caller STOPPED ended for a reason the store knows.

use std::time::SystemTime;

use crate::ops::types::{
    CloudWatchLog, DocumentInfo, ErrorInformation, IntegratedRepository, ReportDestination,
    SourceCodeRepository, ThreatModelJob, ThreatModelJobSummary,
};

use super::{
    resolved_documents, scoped_documents, stopped_by_user, timestamp, ThreatModelRecord,
    JOB_SETTLE_AFTER, JOB_STATUS_COMPLETED, JOB_STATUS_IN_PROGRESS, JOB_STATUS_STOPPED,
    JOB_STATUS_STOPPING,
};

/// The prefix every `threatModelJobId` this service hands out carries.
///
/// RECORDED, not modelled: `StartThreatModelJobOutput$threatModelJobId` targets the prelude
/// `String` and carries neither a `@pattern` nor a `@length`, but the recorded starts of
/// three independent threat model jobs all answer an id of this form — this prefix, then a
/// hyphenated uuid body freshly generated for that one job — so the prefix is part of the
/// class's id FORM rather than one run's value. Distinct from the threat model's own prefix
/// ([`super::THREAT_MODEL_ID_PREFIX`]), so a client can tell a job's id from the id of the
/// threat model it runs.
pub const THREAT_MODEL_JOB_ID_PREFIX: &str = "tj-";

/// The most threat model jobs ONE threat model holds before `StartThreatModelJob` answers
/// the service's `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited, for the same reason as
/// [`super::MAX_CODE_REVIEW_JOBS_PER_CODE_REVIEW`]: every job is a stored record carrying
/// the configuration snapshot it runs under, and a job is never removed by the start path,
/// so this bounds what repeated starts can accumulate.
pub const MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL: usize = 100;

/// The sentence a refusal of a threat model job the named agent space does not hold states,
/// where the request addresses the job through its `threatModelJobId` member.
///
/// CHOSEN, not recorded: the corpus carries no such refusal for a threat model job addressed
/// that way, so the sentence takes the form the threat model class's own recorded one takes
/// ([`super::THREAT_MODEL_NOT_FOUND`]) — it names the resource class and carries nothing the
/// caller sent. Stated here once, so every operation that fails to resolve a
/// `threatModelJobId` answers the same sentence.
pub const THREAT_MODEL_JOB_NOT_FOUND: &str = "Threat model job not found";

/// The sentence a refusal of a THREAT JOB the named agent space does not hold states: the
/// job as the threat operations address it, through their `threatJobId` member.
///
/// RECORDED, not modelled: `CreateThreat` declares no error at all
/// (`smithy_query(query="operation",operation="CreateThreat")` gives `errors: []`), and the
/// recorded 404 for a `threatJobId` that resolves to nothing states THIS sentence — the
/// whole of it is fixed text, carrying nothing the caller sent. It names the resource as the
/// request addresses it, which is why it is not the sentence an operation addressing the same
/// job through `threatModelJobId` states ([`THREAT_MODEL_JOB_NOT_FOUND`]). Stated here once,
/// so every operation that fails to resolve a `threatJobId` answers the same sentence.
pub const THREAT_JOB_NOT_FOUND: &str = "Threat job not found";

/// One stored threat model job: an execution instance of a threat model, carrying the
/// configuration SNAPSHOT it runs under.
///
/// The snapshot is taken from the threat model when the job starts, member for member (the
/// job's own members are the model's, with the `Assets` lists flattened — compare
/// `smithy_query(query="shape",shape="ThreatModelJob,Assets")`), so a later change to the
/// threat model does not rewrite the configuration a job already started under.
///
/// A job belongs to exactly ONE agent space — every operation that names a job names the
/// space beside it — so the owning id is part of the record and a read resolves the PAIR
/// rather than the job id alone.
#[derive(Debug, Clone)]
pub struct ThreatModelJobRecord {
    pub threat_model_job_id: String,
    /// The agent space the job's threat model lives in.
    pub agent_space_id: String,
    /// The threat model this job is an execution of.
    pub threat_model_id: String,
    pub title: String,
    /// The job's `JobStatus`.
    pub status: String,
    pub source_code: Option<Vec<SourceCodeRepository>>,
    pub integrated_repositories: Option<Vec<IntegratedRepository>>,
    pub documents: Option<Vec<DocumentInfo>>,
    pub scope_docs: Option<Vec<DocumentInfo>>,
    /// The IAM role this job assumes to reach the customer's resources: the one the threat
    /// model it runs was configured with, snapshotted at the start like the rest of the
    /// configuration.
    pub service_role: Option<String>,
    /// Where this job's logs go: the threat model's own CloudWatch Logs configuration.
    pub log_config: Option<CloudWatchLog>,
    /// Why this job ended, once it has ended for a reason there is information about: a job
    /// the caller stopped. `None` while the job is running and on a job that ran to the end
    /// of its own work.
    pub error_information: Option<ErrorInformation>,
    pub report_destination: Option<ReportDestination>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// When this job's execution began: the instant the start put it in a running status,
    /// so the window a read reports is the run the record itself holds.
    pub execution_start_time: SystemTime,
    /// When this job's execution ended, i.e. the instant it reached a terminal status, or
    /// `None` while it is still running.
    pub execution_end_time: Option<SystemTime>,
    /// When the status change the clock owes this job is due, and the `JobStatus` it
    /// settles to, or `None` when nothing is in flight. Stored rather than slept on: the
    /// next call that reads this record materialises the outcome the clock has made due.
    pub settles_at: Option<SystemTime>,
    /// See [`Self::settles_at`].
    pub settled_status: Option<String>,
    /// The error information the status change this record is waiting on brings with it, or
    /// `None` when the outcome it settles to needs none. Settled with the status, so the
    /// reason a job ended appears exactly when the status that ended it does.
    pub settled_error_information: Option<ErrorInformation>,
}

impl ThreatModelJobRecord {
    /// A job just started from `threat_model`: `IN_PROGRESS`, carrying the model's own
    /// title and a snapshot of the inputs it analyses, and owed its terminal status once
    /// the analysis span has passed.
    pub fn started(
        threat_model_job_id: String,
        threat_model: &ThreatModelRecord,
        at: SystemTime,
    ) -> Self {
        let assets = threat_model.assets.clone();
        Self {
            threat_model_job_id,
            agent_space_id: threat_model.agent_space_id.clone(),
            threat_model_id: threat_model.threat_model_id.clone(),
            // A job is an execution of the threat model, so it runs under the model's
            // title rather than one of its own: the model gives a start no title to
            // supply.
            title: threat_model.title.clone(),
            status: JOB_STATUS_IN_PROGRESS.to_string(),
            source_code: assets.source_code,
            integrated_repositories: assets.integrated_repositories,
            documents: assets.documents,
            scope_docs: threat_model.scope_docs.clone(),
            service_role: threat_model.service_role.clone(),
            log_config: threat_model.log_config.clone(),
            // Nothing has ended this job, so there is nothing to report about why.
            error_information: None,
            report_destination: threat_model.report_destination.clone(),
            created_at: at,
            // Nothing has changed the job since it was started.
            updated_at: at,
            // The run begins with the call that started it, and has not ended yet.
            execution_start_time: at,
            execution_end_time: None,
            // A job the caller started runs and then ends: the status it ends in is owed
            // by the clock from the start call, so a caller that polls the job sees it
            // reach a terminal status without anything else being asked for.
            settles_at: Some(at + JOB_SETTLE_AFTER),
            settled_status: Some(JOB_STATUS_COMPLETED.to_string()),
            // A job that ran to the end of its own work ended for no reason to report.
            settled_error_information: None,
        }
    }

    /// Whether this job is RUNNING, i.e. whether a stop still has work to do: "Stops a
    /// running threat model job" (source: the `StopThreatModelJob` operation doc). A job in
    /// any other status is not moved by a stop — either because the stop it asks for has
    /// already taken effect ([`Self::stop_already_applied`]) or because the status is one no
    /// stop produced.
    pub fn is_stoppable(&self) -> bool {
        self.status == JOB_STATUS_IN_PROGRESS
    }

    /// Whether a stop of this job has ALREADY taken effect: the job is being torn down
    /// (`STOPPING`) or has settled in the status a user stop ends it in (`STOPPED`).
    ///
    /// A stop asks for exactly that outcome, so a job already in it has nothing left for
    /// another stop to do: the repeat is the success the first stop was, not a conflict with
    /// the state that stop itself produced.
    pub fn stop_already_applied(&self) -> bool {
        self.status == JOB_STATUS_STOPPING || self.status == JOB_STATUS_STOPPED
    }

    /// Ask for this job to stop at `at`: it moves to the transient status now and is owed
    /// `STOPPED` — with the reason it ended — [`JOB_SETTLE_AFTER`] later.
    ///
    /// The transition does not settle within this call, so the caller sees the transient
    /// status the real service shows while the run is torn down, and the stop REPLACES the
    /// terminal status the start owed this job: a job the caller stopped never completes.
    pub fn request_stop(&mut self, at: SystemTime) {
        self.status = JOB_STATUS_STOPPING.to_string();
        self.settles_at = Some(at + JOB_SETTLE_AFTER);
        self.settled_status = Some(JOB_STATUS_STOPPED.to_string());
        self.settled_error_information = Some(stopped_by_user());
        self.updated_at = at;
    }

    /// Materialise the status change this record is waiting on once the clock has made it
    /// due by `now`; a record with nothing in flight, or one whose outcome is not due yet,
    /// is left exactly as it was.
    ///
    /// The record changed at the instant the outcome was DUE, not at the instant some later
    /// call happened to materialise it, so that is what `updated_at` and the end of the run
    /// carry.
    pub fn settle(&mut self, now: SystemTime) {
        let Some(due) = self.settles_at else {
            return;
        };
        if now < due {
            return;
        }
        if let Some(status) = self.settled_status.take() {
            self.status = status;
        }
        if let Some(error_information) = self.settled_error_information.take() {
            self.error_information = Some(error_information);
        }
        self.settles_at = None;
        self.updated_at = due;
        // The run ends with the status that ends it, at the instant that status fell due.
        self.execution_end_time = Some(due);
    }

    /// This threat model job projected onto the [`ThreatModelJob`] shape every threat model
    /// job response carries: the stored record's own fields, never request input.
    ///
    /// The batch read is answered through THIS projection, so what the start left on the
    /// record — and what the clock has since made due on it — is what a later read of the
    /// store reports.
    pub fn modelled(&self) -> ThreatModelJob {
        ThreatModelJob {
            threat_model_job_id: Some(self.threat_model_job_id.clone()),
            threat_model_id: Some(self.threat_model_id.clone()),
            agent_space_id: Some(self.agent_space_id.clone()),
            title: Some(self.title.clone()),
            status: Some(self.status.clone()),
            created_at: Some(timestamp(self.created_at)),
            updated_at: Some(timestamp(self.updated_at)),
            execution_start_time: Some(timestamp(self.execution_start_time)),
            execution_end_time: self.execution_end_time.map(timestamp),
            // Every collection of a job is reported PRESENT: one the record holds nothing
            // in is an empty array rather than an absent member, so a client iterates it
            // instead of telling "not returned" from "returned empty". The document lists
            // are reported RESOLVED, each entry carrying where that document lives (see
            // `super::resolved_document`).
            source_code: Some(self.source_code.clone().unwrap_or_default()),
            integrated_repositories: Some(self.integrated_repositories.clone().unwrap_or_default()),
            documents: Some(resolved_documents(self.documents.as_ref())),
            // The SCOPED documents carry, beside where each lives, what it is there for (see
            // `super::scoped_document`).
            scope_docs: Some(scoped_documents(self.scope_docs.as_ref())),
            // Why the job ended, when something ended it: the store's own record of the
            // stop, never a result of an analysis.
            error_information: self.error_information.clone(),
            // A result of the analysis, which nothing ran: see the module's own note.
            system_overview: None,
            report_destination: self.report_destination.clone(),
            // The account every resource of this emulator belongs to, as every other record
            // of this service reports its owner (compare `super::AgentSpaceRecord::modelled`).
            owner_id: ::engine::emulator_account_id().to_string(),
            // The agent INSTANCE backing the job's agent space is that space: the service's
            // own name for an agent space is an agent instance — its ARN's resource type is
            // `agent-instance/<agentSpaceId>` (see `super::agent_space_arn`) and
            // `BatchGetAgentSpaces` answers the same records under `agentInstances` with
            // `id` equal to `agentSpaceId` — so the instance's id is the space's id.
            agent_instance_id: self.agent_space_id.clone(),
            service_role: self.service_role.clone(),
            log: self.log_config.clone(),
            // The collections of the execution itself. Nothing analysed the configured
            // inputs, so each is EMPTY rather than carrying an entry no work produced; see
            // the module's own note.
            steps: Vec::new(),
            execution_context: Vec::new(),
            document_locations: Vec::new(),
        }
    }

    /// This threat model job projected onto the [`ThreatModelJobSummary`] shape a listing of
    /// a threat model's jobs carries: the seven members that shape declares
    /// (`smithy_query(query="shape",shape="ThreatModelJobSummary")`), every one of them read
    /// off the stored record.
    ///
    /// A summary is the SAME record [`Self::modelled`] projects, narrowed to the members the
    /// summary shape declares, so a listing and a batch read of one job can never disagree
    /// about its id, the threat model it runs, the space that holds it, its title, its status
    /// or its timestamps.
    pub fn summary(&self) -> ThreatModelJobSummary {
        let modelled = self.modelled();
        ThreatModelJobSummary {
            threat_model_job_id: self.threat_model_job_id.clone(),
            threat_model_id: self.threat_model_id.clone(),
            agent_space_id: modelled.agent_space_id,
            title: modelled.title,
            status: modelled.status,
            created_at: modelled.created_at,
            updated_at: modelled.updated_at,
        }
    }
}
