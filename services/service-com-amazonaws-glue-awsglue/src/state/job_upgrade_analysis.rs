// SPDX-License-Identifier: CC0-1.0

//! The auto-upgrade ASSESSMENT a job sitting on the automatic release channel is observed by.
//!
//! "Set `GlueVersion` to `auto` to turn on automatic version upgrades for the job"
//! (`Job$GlueVersion`), and a job configured that way carries "the auto-upgrade assessment
//! information for a job configured with glueVersion=auto" (`Job$AutoUpgradeMetadata`), "null
//! when the job is not configured to auto". So an assessment EXISTS for exactly as long as the
//! definition sits on that channel: a write that puts a job on it begins one, a write that
//! pins a concrete release ends the one that was observing, and a later write back onto the
//! channel begins another.
//!
//! The analysis is a resource of its own, addressed by the `AnalysisId` the job reports
//! together with the job it belongs to (`GetJobUpgradeAnalysis`,
//! `StopJobUpgradeAnalysis`), which is why it is held on the job definition: both operations
//! name the job as well, so an analysis is reclaimed with the definition it observes.

use super::*;
use crate::ops::types::{
    AutoUpgradeMetadata, GetJobUpgradeAnalysisOutput, UpgradeAnalysisEncryptionSettings,
    UpgradeAnalysisLogConfiguration, UpgradeAnalysisRunConfiguration,
    UpgradeAnalysisValidationConfigurations,
};

/// The lifecycle status of an analysis that is OBSERVING the job: "the current auto-upgrade
/// lifecycle status" (`AutoUpgradeMetadata$Status`), the state an assessment of a job that has
/// just been put on the channel is in.
pub const AUTO_UPGRADE_STATUS_OBSERVING: &str = "OBSERVING";

/// The status of an analysis that is waiting for the caller's answer, which
/// `StartJobUpgradeAnalysis`'s `UpgradeConsent` is what gives
/// (`AutoUpgradeMetadata$Status`).
pub const AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT: &str = "WAITING_FOR_CONSENT";

/// The status of an analysis whose upgrade is under way, which an APPROVING consent moves it
/// to (`AutoUpgradeMetadata$Status`).
pub const AUTO_UPGRADE_STATUS_UPGRADING: &str = "UPGRADING";

/// The status of an analysis whose upgrade is DONE: "the current status of an upgrade
/// analysis" (`Status`), which is what a read of the analysis then reports.
///
/// The JOB's own record of the same assessment names that phase differently
/// ([`auto_upgrade_status_of`]): `AutoUpgradeStatus` and `Status` share every other value and
/// disagree on the terminal ones.
pub const AUTO_UPGRADE_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// The value `AutoUpgradeMetadata$Status` names that phase by (`AutoUpgradeStatus`).
pub const AUTO_UPGRADE_STATUS_UPGRADE_SUCCEEDED: &str = "UPGRADE_SUCCEEDED";

/// The `Status` of an analysis whose upgrade did not come off, and the `AutoUpgradeStatus` the
/// job reports the same phase under.
pub const AUTO_UPGRADE_STATUS_FAILED: &str = "FAILED";
/// See [`AUTO_UPGRADE_STATUS_FAILED`].
pub const AUTO_UPGRADE_STATUS_UPGRADE_FAILED: &str = "UPGRADE_FAILED";

/// The `AutoUpgradeStatus` the JOB reports for an assessment whose own `Status` is `status`.
///
/// The two enums name the same lifecycle: `AutoUpgradeStatus` is "the current auto-upgrade
/// lifecycle status (OBSERVING, UPGRADING, UPGRADE_SUCCEEDED, UPGRADE_FAILED, STOPPED,
/// WAITING_FOR_CONSENT)" (`AutoUpgradeMetadata$Status`) and `Status` is "the current status of
/// an upgrade analysis … OBSERVING, WAITING_FOR_CONSENT, UPGRADING, SUCCEEDED, FAILED, TIMEOUT,
/// and STOPPED". They agree on every phase before the upgrade and differ on the ones after it,
/// so the terminal values are translated and every other is the one value both declare. An
/// analysis that ran out of time came to no upgrade, which is the failed phase on the job's
/// side.
#[must_use]
pub fn auto_upgrade_status_of(status: &str) -> &str {
    match status {
        AUTO_UPGRADE_STATUS_SUCCEEDED => AUTO_UPGRADE_STATUS_UPGRADE_SUCCEEDED,
        AUTO_UPGRADE_STATUS_FAILED | ANALYSIS_STATUS_TIMEOUT => AUTO_UPGRADE_STATUS_UPGRADE_FAILED,
        named => named,
    }
}

/// The `Status` of an analysis the service gave up on, which the job reports as the failed
/// phase ([`auto_upgrade_status_of`]).
pub const ANALYSIS_STATUS_TIMEOUT: &str = "TIMEOUT";

/// The status of an analysis that was ENDED before it reached an upgrade
/// (`AutoUpgradeMetadata$Status`): the state a submitted stop, a write that pins a concrete
/// release and a DECLINING consent each leave it in.
pub const AUTO_UPGRADE_STATUS_STOPPED: &str = "STOPPED";

/// `StartJobUpgradeAnalysis$UpgradeConsent` approving the upgrade the analysis proposes
/// (`UpgradeConsent`'s enum).
pub const UPGRADE_CONSENT_APPROVE: &str = "APPROVE";

/// The other value that enum admits: the caller declining the proposed upgrade.
pub const UPGRADE_CONSENT_DECLINE: &str = "DECLINE";

/// How long an assessment OBSERVES the job before it proposes an upgrade and asks for the
/// caller's decision on it.
///
/// CHOSEN, not documented: Glue publishes no duration for the observing phase, so this is the
/// emulator's own window. It is deliberately long enough that a client polling the job for the
/// assessment's own `OBSERVING` status sees it before the assessment proposes anything — that
/// status is what a client driving the auto-upgrade workflow waits for — while still letting a
/// client that waits for the proposal get one without a call of its own. The due instant is
/// stored on the analysis and materialised by whichever later call reads it
/// ([`JobUpgradeAnalysis::ask_for_consent_if_due`]); nothing sleeps for it.
pub const JOB_UPGRADE_ANALYSIS_OBSERVES_FOR: Duration = Duration::from_secs(60);

/// How long the upgrade an APPROVED analysis asked about takes.
///
/// CHOSEN, not documented: Glue publishes no duration for the upgrade itself, so this is the
/// emulator's own span, the one every transition this service owes a record takes
/// ([`JOB_RUN_SETTLES_AFTER`]). It is deliberately neither zero nor sub-second: a client that
/// reads the analysis straight after approving it still observes the upgrade under way. The due
/// instant is stored on the analysis and materialised by whichever later call reads it
/// ([`JobUpgradeAnalysis::complete_upgrade_if_due`]); nothing sleeps for it.
///
/// What the upgrade DOES is already true of the job: the definition stays on the channel, and
/// the release a job on the channel runs on is the one the analysis names as its target
/// ([`effective_glue_version`]) — so the upgrade this completes moves nothing else, and the
/// assessment of that upgrade is over.
pub const JOB_UPGRADE_ANALYSIS_UPGRADES_FOR: Duration = JOB_RUN_SETTLES_AFTER;

/// "The type of upgrade analysis. For auto-upgrade jobs, this value is `AUTO_UPGRADE`"
/// (`AnalysisType`), which is the only kind this service's auto channel produces.
pub const ANALYSIS_TYPE_AUTO_UPGRADE: &str = "AUTO_UPGRADE";

/// The data quality check an assessment of a job on the automatic release channel validates the
/// upgrade it proposes against.
///
/// RECORDED: every read of such an analysis answers the validation block with this value. The
/// check is a property of the analysis's CONFIGURATION, and nothing on this surface configures
/// one — neither the write that begins an analysis nor the call that resumes it names a check —
/// so every analysis this service begins runs under the one the service applies when none is
/// asked for ([`JobUpgradeAnalysis::to_upgrade_analysis_report`]).
pub const DATA_QUALITY_CHECK_TYPE_NONE: &str = "NONE";

/// The job argument that names where a job's own artefacts are written: "specifies an Amazon S3
/// path to a bucket that can be used as a temporary directory for the job" (the `--TempDir`
/// special job parameter), which is the location a definition states for the service to write
/// under.
pub const JOB_TEMP_DIR_ARGUMENT: &str = "--TempDir";

/// The location a DEFINITION states for the service to write its artefacts under, which an
/// assessment of it writes its results under too, or `None` when the definition states none.
///
/// "Specifies an Amazon S3 path to a bucket that can be used as a temporary directory for the
/// job" (the `--TempDir` special job parameter, [`JOB_TEMP_DIR_ARGUMENT`]) is where the service
/// writes for a job that states one. The arguments are the definition's EFFECTIVE ones, resolved
/// the one way this crate resolves them ([`effective_job_run_arguments`]), so the directory a run
/// of the job is given and the one its assessment writes under cannot disagree.
#[must_use]
pub fn stated_upgrade_analysis_result_path(job: &JobEntry) -> Option<String> {
    effective_job_run_arguments(job, None)
        .get(JOB_TEMP_DIR_ARGUMENT)
        .map(|location| location.trim().to_string())
        .filter(|location| !location.is_empty())
}

/// Where an assessment the automatic release channel runs BY ITSELF writes its results, for the
/// analysis `analysis_id` read in `region`.
///
/// CHOSEN, not documented: Glue publishes no location for the results of an assessment nobody
/// asked for — nothing on this surface configures one, neither the write that begins an analysis
/// nor the call that resumes it names a path — so this is the emulator's own: the service's
/// assets prefix for the account every resource here belongs to
/// ([`::engine::emulator_account_id`]) and the Region the endpoint serves, under the analysis's
/// own id, so the location is unique to the analysis and the same at every read of it.
#[must_use]
pub fn managed_upgrade_analysis_result_path(region: &str, analysis_id: &str) -> String {
    format!(
        "s3://aws-glue-assets-{}-{region}/upgrade-analysis/{analysis_id}/",
        ::engine::emulator_account_id()
    )
}

/// The marker every `AnalysisId` this service mints begins with, as
/// `StartJobUpgradeAnalysisRequest$AnalysisId` publishes the form
/// (`^ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`, `length 39`): the
/// prefix and then a hyphenated 128-bit value in lower-case hexadecimal.
pub const ANALYSIS_ID_PREFIX: &str = "ja-";

/// How many analyses ONE job definition keeps.
///
/// CHOSEN, not an AWS limit: a client that switches a job between the channel and a pinned
/// release repeatedly would otherwise grow the record without bound. Past this many the
/// OLDEST is dropped, so the analyses a job reports are the recent ones and the one that is
/// observing is always among them.
pub const MAX_JOB_UPGRADE_ANALYSES: usize = 8;

/// How many analyses of DELETED job definitions one process keeps
/// ([`ComAmazonawsGlueAwsglueState::retired_job_upgrade_analyses`]).
///
/// CHOSEN for the reason above: the delete stops an analysis rather than removing it, so a
/// client that creates and deletes jobs on the channel repeatedly would otherwise grow this
/// record without bound. Past this many the analysis that ENDED longest ago is dropped.
pub const MAX_RETIRED_JOB_UPGRADE_ANALYSES: usize = 64;

/// ONE analysis of a job definition a delete removed, with the job name it was observing.
///
/// The name is kept beside the analysis because an analysis is addressed by the PAIRING of its
/// id and the job it belongs to, and the definition that held it is gone.
#[derive(Debug, Clone)]
pub struct RetiredJobUpgradeAnalysis {
    /// The name of the job definition this analysis was observing.
    pub job_name: String,
    /// The analysis itself, in the status the delete left it in.
    pub analysis: JobUpgradeAnalysis,
}

/// A fresh `AnalysisId`, in the form the member publishes.
///
/// Server-minted, through this crate's ONE generated-identifier source
/// ([`new_generated_identifier`]), so two analyses of one job never share an id and no id is
/// derived from the request that began the analysis.
#[must_use]
pub fn new_analysis_id() -> String {
    format!("{ANALYSIS_ID_PREFIX}{}", new_generated_identifier())
}

/// ONE auto-upgrade assessment of a job: the release it would move the job to, the release it
/// was on when the channel was turned on, and where in its lifecycle it is.
#[derive(Debug, Clone)]
pub struct JobUpgradeAnalysis {
    /// `AutoUpgradeMetadata$AnalysisId`, minted by [`new_analysis_id`].
    pub analysis_id: String,
    /// "The target Glue runtime version the job is being upgraded to"
    /// (`AutoUpgradeMetadata$TargetVersion`): the release the service runs a job on the
    /// channel on ([`effective_glue_version`]).
    pub target_version: String,
    /// "The source Glue runtime version the job was running before auto-version was enabled"
    /// (`AutoUpgradeMetadata$SourceVersion`): the release the definition was pinned to when the
    /// channel was turned on, which is what this assessment would upgrade it FROM.
    pub source_version: Option<String>,
    /// One of the `AutoUpgradeStatus` values above.
    pub status: String,
    /// Server-set: the instant the write that began this analysis was made.
    pub began_at: SystemTime,
    /// Server-set: the instant this analysis last CHANGED — the write that began it, the
    /// decision that was recorded against it, the transition the clock made due, or the end it
    /// came to. Held on the record rather than read off the clock at a read, so two reads of
    /// one analysis report the same instant and a report changes nothing.
    pub last_changed_at: SystemTime,
    /// The instant this analysis is DUE to stop observing the job and ask for the caller's
    /// decision on the upgrade it proposes ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]), and `None`
    /// once it has left `OBSERVING`.
    pub waits_for_consent_at: Option<SystemTime>,
    /// The instant the upgrade an APPROVED analysis asked about is DUE to be done
    /// ([`JOB_UPGRADE_ANALYSIS_UPGRADES_FOR`]), and `None` while no decision has approved one.
    pub completes_at: Option<SystemTime>,
    /// Server-set: the instant this analysis ENDED, and `None` while it has not.
    pub ended_at: Option<SystemTime>,
    /// Where this analysis writes its results, as the DEFINITION stated it when the analysis
    /// began ([`stated_upgrade_analysis_result_path`]), and `None` for a definition that stated
    /// no location — whose assessment writes under the service's own
    /// ([`managed_upgrade_analysis_result_path`]).
    ///
    /// Read when the analysis BEGINS and kept here, so a later write to the definition does not
    /// move the results of an assessment already under way, two reads of one analysis report the
    /// same location, and an analysis whose definition a delete removed still reports where its
    /// results went.
    pub result_path: Option<String>,
}

impl JobUpgradeAnalysis {
    /// Begin an analysis of a job the write at `now` moved onto the channel, which was pinned
    /// to `source_version` before that write.
    ///
    /// It begins OBSERVING: the service watches the job on the channel before it proposes an
    /// upgrade, which is the state `AutoUpgradeMetadata$Status` names first, and asks for the
    /// caller's decision one window later ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]). `result_path`
    /// is the location the definition stated for the service to write under
    /// ([`stated_upgrade_analysis_result_path`]).
    #[must_use]
    pub fn begin(
        target_version: String,
        source_version: Option<String>,
        result_path: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            analysis_id: new_analysis_id(),
            target_version,
            source_version,
            status: AUTO_UPGRADE_STATUS_OBSERVING.to_string(),
            began_at: now,
            last_changed_at: now,
            waits_for_consent_at: now.checked_add(JOB_UPGRADE_ANALYSIS_OBSERVES_FOR),
            completes_at: None,
            ended_at: None,
            result_path,
        }
    }

    /// Record the caller's APPROVING decision at `now`: the upgrade this analysis asked about
    /// is under way, and is done one span later ([`JOB_UPGRADE_ANALYSIS_UPGRADES_FOR`]).
    pub fn approve_upgrade(&mut self, now: SystemTime) {
        self.status = AUTO_UPGRADE_STATUS_UPGRADING.to_string();
        self.waits_for_consent_at = None;
        self.completes_at = now.checked_add(JOB_UPGRADE_ANALYSIS_UPGRADES_FOR);
        self.record_change_at(now);
    }

    /// Record that this analysis CHANGED at `at`.
    ///
    /// Never earlier than the change before it: the instants a record reports run forward, so
    /// the analysis is never last modified before it was created, however the clock behaved.
    fn record_change_at(&mut self, at: SystemTime) {
        self.last_changed_at = at.max(self.last_changed_at);
    }

    /// Finish the upgrade this analysis asked about, if the span it takes had passed by `now`.
    ///
    /// The upgrade was owed from the instant it was approved and became due one span later
    /// whether or not anybody called, so materialising it on read reports what the clock had
    /// already reached. It ENDS the assessment: the job is on the release the analysis named as
    /// its target, so there is nothing further for this assessment to observe.
    pub fn complete_upgrade_if_due(&mut self, now: SystemTime) {
        let Some(due) = self.completes_at else {
            return;
        };
        if due > now {
            return;
        }
        self.completes_at = None;
        self.end(AUTO_UPGRADE_STATUS_SUCCEEDED, due);
    }

    /// Ask for the caller's decision, if the window this analysis observes the job for had run
    /// out by `now`.
    ///
    /// The proposal was owed from the instant the analysis began and became due one window
    /// later whether or not anybody called, so materialising it on read reports what the clock
    /// had already reached. An analysis that has ended proposes nothing further.
    pub fn ask_for_consent_if_due(&mut self, now: SystemTime) {
        let Some(due) = self.waits_for_consent_at else {
            return;
        };
        if due > now || !self.is_live() {
            return;
        }
        self.waits_for_consent_at = None;
        self.status = AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT.to_string();
        // The change was owed at the instant it became DUE, not at the call that materialised
        // it, so the instant this record reports is the same however late the next call comes.
        self.record_change_at(due);
    }

    /// Whether this analysis is still in progress rather than having been ended: one the
    /// service is still observing the job for, one waiting for the caller's decision, and one
    /// whose upgrade is under way.
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.ended_at.is_none()
    }

    /// End this analysis in `status` at `now`, unless it has already ended.
    ///
    /// Answers whether this call is what ended it, so a second stop of the same analysis
    /// neither moves it again nor reports a change it did not make.
    pub fn end(&mut self, status: &str, now: SystemTime) -> bool {
        if self.ended_at.is_some() {
            return false;
        }
        self.status = status.to_string();
        self.waits_for_consent_at = None;
        self.completes_at = None;
        self.ended_at = Some(now);
        self.record_change_at(now);
        true
    }

    /// This analysis as the metadata a read of the JOB reports it in
    /// (`Job$AutoUpgradeMetadata`), whose status is the phase named as that record names it
    /// ([`auto_upgrade_status_of`]).
    #[must_use]
    pub fn to_auto_upgrade_metadata(&self) -> AutoUpgradeMetadata {
        AutoUpgradeMetadata {
            analysis_id: Some(self.analysis_id.clone()),
            target_version: Some(self.target_version.clone()),
            source_version: self.source_version.clone(),
            status: Some(auto_upgrade_status_of(&self.status).to_string()),
        }
    }

    /// The release the job this assessment observes is RUNNING.
    ///
    /// "The source Glue runtime version the job was running before auto-version was enabled"
    /// (`AutoUpgradeMetadata$SourceVersion`) is the release the job keeps for as long as the
    /// upgrade this assessment proposes has not been carried out — one still observing the job,
    /// one waiting for the caller's decision and one that ENDED all leave the job where it was —
    /// and the TARGET release once that upgrade has succeeded, which is what the upgrade moved it
    /// to. That is the reading the definition's own current release is made by
    /// ([`JobEntry::current_glue_version`]), stated over the analysis's own record so an analysis
    /// whose definition a delete removed reports it as well. An assessment that names no release
    /// it came from would upgrade the job from nothing, and reports none.
    #[must_use]
    pub fn current_version(&self) -> Option<&str> {
        if self.status == AUTO_UPGRADE_STATUS_SUCCEEDED {
            return Some(&self.target_version);
        }
        self.source_version.as_deref()
    }

    /// This analysis as a READ of it answers (`GetJobUpgradeAnalysis`), under the job name it
    /// belongs to and in the Region the endpoint serving the read is in.
    ///
    /// The answer is the WHOLE stored record: the identity and status members beside the
    /// instants it was created and last changed at, the release the job is running
    /// ([`Self::current_version`]), the location its artefacts are written at
    /// ([`Self::result_path`], else the service's own for the Region the read came in on) and the
    /// configuration blocks it runs under — the
    /// encryption, logging and run settings an assessment the channel runs by itself states none
    /// of its own, and the data quality check it validates the upgrade against
    /// ([`DATA_QUALITY_CHECK_TYPE_NONE`]).
    ///
    /// The two SUMMARIES are what an evaluation of the job's own scripts produced, and the error
    /// message what an upgrade that failed ended on. This emulator runs no such evaluation and no
    /// analysis here has failed, so none of the three is reported rather than a summary nothing
    /// produced.
    #[must_use]
    pub fn to_upgrade_analysis_report(
        &self,
        job_name: String,
        region: &str,
    ) -> GetJobUpgradeAnalysisOutput {
        GetJobUpgradeAnalysisOutput {
            job_name,
            analysis_id: self.analysis_id.clone(),
            status: self.status.clone(),
            source_version: self.source_version.clone(),
            target_version: self.target_version.clone(),
            // "The type of upgrade analysis. For auto-upgrade jobs, this value is
            // `AUTO_UPGRADE`" (`AnalysisType`), which is the only kind the automatic release
            // channel produces.
            analysis_type: Some(ANALYSIS_TYPE_AUTO_UPGRADE.to_string()),
            auto_upgrade_evaluation_summary: None,
            error_message: None,
            auto_upgrade_eligibility_summary: None,
            created_on: Some(to_date_time(self.began_at)),
            last_modified_on: Some(to_date_time(self.last_changed_at)),
            current_version: self.current_version().map(str::to_string),
            result_path: Some(self.result_path.clone().unwrap_or_else(|| {
                managed_upgrade_analysis_result_path(region, &self.analysis_id)
            })),
            encryption_settings: Some(UpgradeAnalysisEncryptionSettings {}),
            log_configuration: Some(UpgradeAnalysisLogConfiguration {}),
            run_configuration: Some(UpgradeAnalysisRunConfiguration {}),
            validation_configurations: Some(UpgradeAnalysisValidationConfigurations {
                data_quality_check_type: Some(DATA_QUALITY_CHECK_TYPE_NONE.to_string()),
            }),
        }
    }
}

/// Why the service refuses a submitted job DEFINITION that asks for the automatic release
/// channel, or `None` when the definition meets the channel's own requirements.
///
/// "Set `GlueVersion` to `auto` to turn on automatic version upgrades for the job … for the
/// job requirements, see Before you start" (`Job$GlueVersion`): the channel moves a job's
/// SPARK ETL runtime between releases and leans on the job's own retry budget to take a run
/// that fails on a new release again — so a definition the channel cannot serve
/// (any other command, or a job with no retry to take) is refused rather than stored on it.
///
/// `glue_version` is the version the write leaves the definition ON — the one it states, else
/// the one an update's definition retains — so a job already on the channel is held to the
/// same requirements by every later write to it. `CreateJob` and `UpdateJob` submit the same
/// three members under the same documentation, so both judge them here.
#[must_use]
pub fn auto_glue_version_defect(
    glue_version: Option<&str>,
    command: &JobCommand,
    max_retries: i32,
) -> Option<String> {
    if glue_version.map(str::trim) != Some(AUTO_GLUE_VERSION) {
        return None;
    }
    let command_name = command.name.as_deref().unwrap_or_default();
    if command_name != SPARK_ETL_COMMAND {
        return Some(messages::AUTO_GLUE_VERSION_REQUIRES_SPARK_ETL.to_string());
    }
    if max_retries < 1 {
        return Some(messages::AUTO_GLUE_VERSION_REQUIRES_RETRIES.to_string());
    }
    None
}

impl JobEntry {
    /// The analysis of this job that is still in progress, or `None` when none is.
    #[must_use]
    pub fn live_upgrade_analysis(&self) -> Option<&JobUpgradeAnalysis> {
        self.upgrade_analyses
            .iter()
            .rev()
            .find(|analysis| analysis.is_live())
    }

    /// The assessment a read of this job REPORTS (`Job$AutoUpgradeMetadata`): the latest one of
    /// a definition on the automatic release channel, whatever status it has reached, and
    /// `None` for a definition that is not on the channel — "this field is null when the job is
    /// not configured to auto".
    ///
    /// It is the latest rather than the live one because an assessment that has ENDED is still
    /// this definition's assessment: `AutoUpgradeStatus` names the statuses an ended one is in
    /// (`STOPPED`, `UPGRADE_SUCCEEDED`, `UPGRADE_FAILED`), and a job could never report those
    /// if the record disappeared with the assessment's own end. Pinning a concrete release is
    /// what makes a job report none.
    #[must_use]
    pub fn reported_upgrade_analysis(&self) -> Option<&JobUpgradeAnalysis> {
        if !self.is_on_auto_glue_version() {
            return None;
        }
        self.upgrade_analyses.last()
    }

    /// The analysis of this job with this `AnalysisId`, or `None` when this job has none.
    #[must_use]
    pub fn upgrade_analysis(&self, analysis_id: &str) -> Option<&JobUpgradeAnalysis> {
        self.upgrade_analyses
            .iter()
            .find(|analysis| analysis.analysis_id == analysis_id)
    }

    /// The same analysis, to write to.
    pub fn upgrade_analysis_mut(&mut self, analysis_id: &str) -> Option<&mut JobUpgradeAnalysis> {
        self.upgrade_analyses
            .iter_mut()
            .find(|analysis| analysis.analysis_id == analysis_id)
    }

    /// Whether this definition sits on the automatic release channel.
    #[must_use]
    pub fn is_on_auto_glue_version(&self) -> bool {
        self.glue_version.trim() == AUTO_GLUE_VERSION
    }

    /// Bring the analyses of this definition in line with the release it is now on, for a
    /// write made at `now` that left the definition on `self.glue_version` and found it on
    /// `was_on` before.
    ///
    /// This is the ONE place the assessment follows the definition, so every write to a job
    /// (its create, its update and the synchronization of its source control) leaves the same
    /// relation between the two.
    ///
    /// An assessment is of an UPGRADE: "the source Glue runtime version the job was running
    /// before auto-version was enabled" (`AutoUpgradeMetadata$SourceVersion`) is what it would
    /// move the job FROM, so the write that owes one is the write that MOVED the definition
    /// onto the channel from a pinned release. A definition created on the channel was running
    /// no release before it and so is assessed by nothing, and one already on the channel keeps
    /// the assessment it has — reading or re-writing it unchanged does not restart one.
    ///
    /// RECORDED: a job CREATED on the channel reads back with no assessment at all, where a job
    /// SWITCHED onto it reads back naming one, OBSERVING, in the very next read — the two are
    /// recorded side by side, so being on the channel is not by itself what an assessment
    /// follows from, and the assessment a switch does owe exists from that write rather than a
    /// span later.
    ///
    /// Pinning a concrete release ENDS the assessment: the job no longer sits on the channel,
    /// so there is nothing left to assess — "`AutoUpgradeMetadata` … is null when the job is
    /// not configured to auto".
    pub fn reconcile_upgrade_analysis(&mut self, was_on: Option<&str>, now: SystemTime) {
        if !self.is_on_auto_glue_version() {
            self.end_upgrade_analyses(now);
            return;
        }
        if self.live_upgrade_analysis().is_some() {
            return;
        }
        // The release the job came FROM is what the assessment would move it off, so a write
        // that found the definition on no pinned release moved it onto the channel from
        // nothing and owes no assessment at all.
        let Some(source_version) = was_on
            .map(str::trim)
            .filter(|version| !version.is_empty() && *version != AUTO_GLUE_VERSION)
            .map(str::to_string)
        else {
            return;
        };
        self.upgrade_analysis_source_version = Some(source_version.clone());
        // RECORDED: the assessment EXISTS from the write that asked for the channel — a read
        // taken straight after it names the analysis, OBSERVING — so it is begun here rather
        // than owed to the clock. What the clock owes it is its own progress: the decision it
        // asks for once it has observed the job for its window
        // ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]), and the upgrade an approval starts.
        let target_version = effective_glue_version(&self.glue_version).to_string();
        let result_path = stated_upgrade_analysis_result_path(self);
        self.record_upgrade_analysis(JobUpgradeAnalysis::begin(
            target_version,
            Some(source_version),
            result_path,
            now,
        ));
    }

    /// The Glue release this definition RUNS ON now.
    ///
    /// A definition pinned to a release runs on it. A definition on the automatic release
    /// channel names no runtime of its own, and the release it is running is the one the
    /// assessment of its upgrade has reached: "the source Glue runtime version the job WAS
    /// RUNNING before auto-version was enabled" (`AutoUpgradeMetadata$SourceVersion`) is still
    /// the release it runs on while that upgrade has not been carried out — an assessment that
    /// is observing it, one waiting for the caller's decision, one that was stopped and one the
    /// caller declined all leave the job where it was — and the TARGET release once an upgrade
    /// has succeeded, which is what the upgrade moved it to.
    ///
    /// This is the ONE reading of that question, so the release a RUN of such a job reports
    /// having run on ([`JobRunEntry::glue_version`]) and the one the definition reports as its
    /// current release (`Job$CurrentGlueVersion`) cannot disagree.
    #[must_use]
    pub fn current_glue_version(&self) -> &str {
        let channel_release = effective_glue_version(&self.glue_version);
        if !self.is_on_auto_glue_version() {
            return channel_release;
        }
        let upgraded = self
            .upgrade_analyses
            .iter()
            .any(|analysis| analysis.status == AUTO_UPGRADE_STATUS_SUCCEEDED);
        if upgraded {
            return channel_release;
        }
        self.upgrade_analysis_source_version
            .as_deref()
            .unwrap_or(channel_release)
    }

    /// Give this job's assessment every state the CLOCK already owed it at `now`: the decision
    /// the assessment asks for once it has observed the job for its window
    /// ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]), and the upgrade an approval started
    /// ([`JOB_UPGRADE_ANALYSIS_UPGRADES_FOR`]).
    pub fn settle_due_upgrade_analysis(&mut self, now: SystemTime) {
        for analysis in &mut self.upgrade_analyses {
            analysis.ask_for_consent_if_due(now);
            analysis.complete_upgrade_if_due(now);
        }
    }

    /// End every analysis of this job that is still observing, in [`AUTO_UPGRADE_STATUS_STOPPED`].
    ///
    /// What a write that pins a release leaves, and what the DELETE of the definition leaves:
    /// the assessment is of a job on the channel, so it stops with the job's place on it.
    pub fn end_upgrade_analyses(&mut self, now: SystemTime) {
        for analysis in &mut self.upgrade_analyses {
            analysis.end(AUTO_UPGRADE_STATUS_STOPPED, now);
        }
    }

    /// Keep `analysis`, dropping the oldest past [`MAX_JOB_UPGRADE_ANALYSES`].
    pub fn record_upgrade_analysis(&mut self, analysis: JobUpgradeAnalysis) {
        self.upgrade_analyses.push(analysis);
        if self.upgrade_analyses.len() > MAX_JOB_UPGRADE_ANALYSES {
            let overflow = self.upgrade_analyses.len() - MAX_JOB_UPGRADE_ANALYSES;
            self.upgrade_analyses.drain(..overflow);
        }
    }
}

impl ComAmazonawsGlueAwsglueState {
    /// The record a call on a job's upgrade ANALYSIS resolves through: the live definition of
    /// that name, else — once a delete has removed the definition — the record that delete
    /// retained ([`Self::job_runs_mut`]).
    ///
    /// An analysis OUTLIVES the definition it observed, exactly as a RUN of it does: the delete
    /// ENDS the analysis ([`JobEntry::end_upgrade_analyses`]) and a read of it then reports the
    /// status that end left, rather than the miss a read of the DEFINITION answers. The lookup
    /// is the same one a run resolves through, named here for the resource that reads it.
    pub fn job_upgrade_analyses_mut(
        &mut self,
        region: &str,
        name: &str,
    ) -> Option<&mut JobEntry> {
        self.job_runs_mut(region, name)
    }

    /// Keep every analysis of `job`, which a delete removed, so a read still reports it.
    ///
    /// The record the delete retains beside the job's runs is dropped as soon as a create takes
    /// the name again ([`Self::insert_job`]) — a run of the definition that is gone is no run of
    /// the new one — but an ANALYSIS is addressed by an id of its own, which no later analysis
    /// of any job shares, so it stays readable under the job name it observed however many
    /// definitions are created under that name afterwards.
    ///
    /// Bounded by [`MAX_RETIRED_JOB_UPGRADE_ANALYSES`]: past that many the one that ended
    /// longest ago is dropped, so one process holds a bounded number of them however many jobs
    /// are switched onto the channel and deleted through it.
    pub fn retire_job_upgrade_analyses(&mut self, region: &str, job: &JobEntry) {
        if job.upgrade_analyses.is_empty() {
            return;
        }
        let retired = self
            .retired_job_upgrade_analyses
            .entry(region.to_string())
            .or_default();
        for analysis in &job.upgrade_analyses {
            retired.insert(
                analysis.analysis_id.clone(),
                RetiredJobUpgradeAnalysis {
                    job_name: job.name.clone(),
                    analysis: analysis.clone(),
                },
            );
        }
        while self.retired_job_upgrade_analyses_held() > MAX_RETIRED_JOB_UPGRADE_ANALYSES {
            let Some((oldest_region, oldest_id)) = self
                .retired_job_upgrade_analyses
                .iter()
                .flat_map(|(region, held)| {
                    held.iter().map(move |(analysis_id, retired)| {
                        (region, analysis_id, retired.analysis.ended_at)
                    })
                })
                .min_by_key(|(_, _, ended_at)| *ended_at)
                .map(|(region, analysis_id, _)| (region.clone(), analysis_id.clone()))
            else {
                break;
            };
            if let Some(held) = self.retired_job_upgrade_analyses.get_mut(&oldest_region) {
                held.remove(&oldest_id);
                if held.is_empty() {
                    self.retired_job_upgrade_analyses.remove(&oldest_region);
                }
            }
        }
    }

    /// How many analyses of deleted definitions this store holds, across every Region. The walk
    /// is over the Regions one process has been addressed in, so it is bounded.
    #[must_use]
    pub fn retired_job_upgrade_analyses_held(&self) -> usize {
        self.retired_job_upgrade_analyses
            .values()
            .map(BTreeMap::len)
            .sum()
    }

    /// The analysis `analysis_id` a delete retained under the job name `job_name`, or `None`
    /// when this store holds no such pairing.
    ///
    /// The PAIRING is what is matched, exactly as it is on a live definition: an analysis is
    /// addressed by its id together with the job it observed, so an id retained under another
    /// job's name names no analysis of this one.
    #[must_use]
    pub fn retired_job_upgrade_analysis(
        &self,
        region: &str,
        job_name: &str,
        analysis_id: &str,
    ) -> Option<&RetiredJobUpgradeAnalysis> {
        self.retired_job_upgrade_analyses
            .get(region)?
            .get(analysis_id)
            .filter(|retired| retired.job_name == job_name)
    }

    /// Give every assessment in `region` the state the CLOCK had already made due by `now`.
    ///
    /// The one write a reporting operation performs here: each state an assessment reaches after
    /// the write that began it — the decision it asks for once it has observed its job for its
    /// window, the upgrade an approval starts — became due a span later whether or not anybody
    /// called ([`JobEntry::settle_due_upgrade_analysis`]), so materialising it on read reports
    /// what the clock had already reached. The walk is over the job definitions this Region
    /// holds, which is bounded ([`MAX_JOBS`]).
    pub fn settle_due_job_upgrade_analyses(&mut self, region: &str, now: SystemTime) {
        if let Some(jobs) = self.jobs.get_mut(region) {
            for job in jobs.values_mut() {
                job.settle_due_upgrade_analysis(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every id this service mints has the form `StartJobUpgradeAnalysisRequest$AnalysisId`
    /// publishes — the marker, then a hyphenated 128-bit value in lower-case hexadecimal, 39
    /// characters in all — and no two mintings agree.
    #[test]
    fn a_minted_analysis_id_has_the_published_form() {
        let mut minted: Vec<String> = Vec::new();
        for _ in 0..8 {
            let id = new_analysis_id();
            assert_eq!(
                id.len(),
                39,
                "case a minted id: the member publishes a length of 39, got {id:?}"
            );
            assert!(
                id.starts_with(ANALYSIS_ID_PREFIX),
                "case a minted id: expected the published marker, got {id:?}"
            );
            let body = &id[ANALYSIS_ID_PREFIX.len()..];
            assert!(
                body.split('-').map(str::len).eq([8, 4, 4, 4, 12]),
                "case a minted id: expected the published hyphenation, got {id:?}"
            );
            assert!(
                body.chars().all(|held| held == '-'
                    || held.is_ascii_hexdigit() && !held.is_ascii_uppercase()),
                "case a minted id: expected lower-case hexadecimal, got {id:?}"
            );
            assert!(
                !minted.contains(&id),
                "case a minted id: two mintings must not agree, got {id:?} twice"
            );
            minted.push(id);
        }
    }

    /// An assessment OBSERVES the job for its window and then asks for the caller's decision,
    /// and an assessment that has ENDED proposes nothing further — whichever status ended it.
    ///
    /// The rows are the instants either side of the window's own end, and the two ways an
    /// assessment ends.
    #[test]
    fn an_assessment_asks_for_a_decision_once_its_window_has_passed() {
        let began = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let due = began + JOB_UPGRADE_ANALYSIS_OBSERVES_FOR;
        // (case, the instant the analysis is read at, the status it then reports)
        let cases: [(&str, SystemTime, &str); 4] = [
            ("the instant it began", began, AUTO_UPGRADE_STATUS_OBSERVING),
            (
                "one second before the window ends",
                due - Duration::from_secs(1),
                AUTO_UPGRADE_STATUS_OBSERVING,
            ),
            (
                "the instant the window ends",
                due,
                AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT,
            ),
            (
                "well past the window",
                due + Duration::from_secs(3_600),
                AUTO_UPGRADE_STATUS_WAITING_FOR_CONSENT,
            ),
        ];
        for (case, read_at, reported) in cases {
            let mut analysis =
                JobUpgradeAnalysis::begin("6.0".to_string(), Some("4.0".to_string()), None, began);
            analysis.ask_for_consent_if_due(read_at);
            assert_eq!(
                analysis.status, reported,
                "case {case}: expected the status {reported}, got {:?}",
                analysis.status
            );
            assert!(
                analysis.is_live(),
                "case {case}: an assessment that has not ended is live, got {analysis:?}"
            );
        }

        // An assessment that has ended keeps the status that ended it, and a second end neither
        // moves it again nor reports a change it did not make.
        for status in [
            AUTO_UPGRADE_STATUS_STOPPED,
            AUTO_UPGRADE_STATUS_UPGRADING,
        ] {
            let mut analysis =
                JobUpgradeAnalysis::begin("6.0".to_string(), None, None, began);
            assert!(
                analysis.end(status, due),
                "case {status}: the first end is what ended it"
            );
            analysis.ask_for_consent_if_due(due + Duration::from_secs(3_600));
            assert_eq!(
                analysis.status, status,
                "case {status}: an ended assessment proposes nothing further, got {:?}",
                analysis.status
            );
            assert!(
                !analysis.end(AUTO_UPGRADE_STATUS_STOPPED, due),
                "case {status}: a second end reports no change"
            );
        }
    }
}
