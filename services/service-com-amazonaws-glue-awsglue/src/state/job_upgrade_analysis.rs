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
use crate::ops::types::AutoUpgradeMetadata;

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
pub const AUTO_UPGRADE_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// The status of an analysis that was ENDED before it reached an upgrade
/// (`AutoUpgradeMetadata$Status`): the state a submitted stop, a write that pins a concrete
/// release and a DECLINING consent each leave it in.
pub const AUTO_UPGRADE_STATUS_STOPPED: &str = "STOPPED";

/// `StartJobUpgradeAnalysis$UpgradeConsent` approving the upgrade the analysis proposes
/// (`UpgradeConsent`'s enum).
pub const UPGRADE_CONSENT_APPROVE: &str = "APPROVE";

/// The other value that enum admits: the caller declining the proposed upgrade.
pub const UPGRADE_CONSENT_DECLINE: &str = "DECLINE";

/// How long after the write that puts a job on the automatic release channel the service's
/// own assessment of it BEGINS.
///
/// CHOSEN, not documented: Glue publishes no duration for standing an assessment up, so this
/// is the emulator's own span, the one every transition this service owes a record takes
/// ([`JOB_RUN_SETTLES_AFTER`]). It is deliberately neither zero nor sub-second: a client that
/// reads the job straight after the write still sees a definition on the channel with no
/// assessment named yet, which is what a client driving the auto-upgrade workflow polls for.
/// The due instant is stored on the job and materialised by whichever later call reads it
/// ([`JobEntry::begin_due_upgrade_analysis`]); nothing sleeps for it.
pub const JOB_UPGRADE_ANALYSIS_BEGINS_AFTER: Duration = JOB_RUN_SETTLES_AFTER;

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
    /// The instant this analysis is DUE to stop observing the job and ask for the caller's
    /// decision on the upgrade it proposes ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]), and `None`
    /// once it has left `OBSERVING`.
    pub waits_for_consent_at: Option<SystemTime>,
    /// The instant the upgrade an APPROVED analysis asked about is DUE to be done
    /// ([`JOB_UPGRADE_ANALYSIS_UPGRADES_FOR`]), and `None` while no decision has approved one.
    pub completes_at: Option<SystemTime>,
    /// Server-set: the instant this analysis ENDED, and `None` while it has not.
    pub ended_at: Option<SystemTime>,
}

impl JobUpgradeAnalysis {
    /// Begin an analysis of a job the write at `now` moved onto the channel, which was pinned
    /// to `source_version` before that write.
    ///
    /// It begins OBSERVING: the service watches the job on the channel before it proposes an
    /// upgrade, which is the state `AutoUpgradeMetadata$Status` names first, and asks for the
    /// caller's decision one window later ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]).
    #[must_use]
    pub fn begin(target_version: String, source_version: Option<String>, now: SystemTime) -> Self {
        Self {
            analysis_id: new_analysis_id(),
            target_version,
            source_version,
            status: AUTO_UPGRADE_STATUS_OBSERVING.to_string(),
            began_at: now,
            waits_for_consent_at: now.checked_add(JOB_UPGRADE_ANALYSIS_OBSERVES_FOR),
            completes_at: None,
            ended_at: None,
        }
    }

    /// Record the caller's APPROVING decision at `now`: the upgrade this analysis asked about
    /// is under way, and is done one span later ([`JOB_UPGRADE_ANALYSIS_UPGRADES_FOR`]).
    pub fn approve_upgrade(&mut self, now: SystemTime) {
        self.status = AUTO_UPGRADE_STATUS_UPGRADING.to_string();
        self.waits_for_consent_at = None;
        self.completes_at = now.checked_add(JOB_UPGRADE_ANALYSIS_UPGRADES_FOR);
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
        true
    }

    /// This analysis as the metadata a read of the JOB reports it in
    /// (`Job$AutoUpgradeMetadata`).
    #[must_use]
    pub fn to_auto_upgrade_metadata(&self) -> AutoUpgradeMetadata {
        AutoUpgradeMetadata {
            analysis_id: Some(self.analysis_id.clone()),
            target_version: Some(self.target_version.clone()),
            source_version: self.source_version.clone(),
            status: Some(self.status.clone()),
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
    /// SWITCHED onto it reads back naming one — the two are recorded side by side, so being on
    /// the channel is not by itself what an assessment follows from.
    ///
    /// Pinning a concrete release ENDS the assessment: the job no longer sits on the channel,
    /// so there is nothing left to assess — "`AutoUpgradeMetadata` … is null when the job is
    /// not configured to auto".
    pub fn reconcile_upgrade_analysis(&mut self, was_on: Option<&str>, now: SystemTime) {
        if !self.is_on_auto_glue_version() {
            self.upgrade_analysis_due_at = None;
            self.end_upgrade_analyses(now);
            return;
        }
        if self.live_upgrade_analysis().is_some() || self.upgrade_analysis_due_at.is_some() {
            return;
        }
        // The release the job came FROM is remembered with the assessment that is OWED, so the
        // assessment that begins a span later names it even though this write is over. A write
        // that found the definition on no pinned release moved it onto the channel from
        // nothing, so it owes no assessment at all.
        let Some(source_version) = was_on
            .map(str::trim)
            .filter(|version| !version.is_empty() && *version != AUTO_GLUE_VERSION)
            .map(str::to_string)
        else {
            return;
        };
        self.upgrade_analysis_source_version = Some(source_version);
        self.upgrade_analysis_due_at = now.checked_add(JOB_UPGRADE_ANALYSIS_BEGINS_AFTER);
    }

    /// Give this job's assessment every state the CLOCK already owed it at `now`: the
    /// assessment a write onto the channel owed ([`JOB_UPGRADE_ANALYSIS_BEGINS_AFTER`]), and
    /// then the proposal the assessment itself owes once it has observed the job for its window
    /// ([`JOB_UPGRADE_ANALYSIS_OBSERVES_FOR`]).
    pub fn settle_due_upgrade_analysis(&mut self, now: SystemTime) {
        self.begin_due_upgrade_analysis(now);
        for analysis in &mut self.upgrade_analyses {
            analysis.ask_for_consent_if_due(now);
            analysis.complete_upgrade_if_due(now);
        }
    }

    /// Begin the assessment this job was owed, if the clock had made it due by `now`.
    ///
    /// The assessment was owed from the write that put the job on the channel and became due
    /// one span later ([`JOB_UPGRADE_ANALYSIS_BEGINS_AFTER`]) whether or not anybody called, so
    /// materialising it on read reports what the clock had already reached. It never begins one
    /// because something was read: a job off the channel owes none, and one already being
    /// assessed is not assessed twice.
    pub fn begin_due_upgrade_analysis(&mut self, now: SystemTime) {
        let Some(due) = self.upgrade_analysis_due_at else {
            return;
        };
        if due > now {
            return;
        }
        self.upgrade_analysis_due_at = None;
        if !self.is_on_auto_glue_version() || self.live_upgrade_analysis().is_some() {
            return;
        }
        let source_version = self.upgrade_analysis_source_version.clone();
        let target_version = effective_glue_version(&self.glue_version).to_string();
        self.record_upgrade_analysis(JobUpgradeAnalysis::begin(
            target_version,
            source_version,
            due,
        ));
    }

    /// End every analysis of this job that is still observing, in [`AUTO_UPGRADE_STATUS_STOPPED`].
    ///
    /// What a write that pins a release leaves, and what the DELETE of the definition leaves:
    /// the assessment is of a job on the channel, so it stops with the job's place on it.
    pub fn end_upgrade_analyses(&mut self, now: SystemTime) {
        self.upgrade_analysis_due_at = None;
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

    /// Give every assessment in `region` the state the CLOCK had already made due by `now`.
    ///
    /// The one write a reporting operation performs here: an assessment was owed from the write
    /// that put its job on the automatic release channel, and each later state of it — the
    /// decision it asks for, the upgrade an approval starts — became due a span later whether or
    /// not anybody called ([`JobEntry::settle_due_upgrade_analysis`]), so materialising it on
    /// read reports what the clock had already reached. The walk is over the job definitions
    /// this Region holds, which is bounded ([`MAX_JOBS`]).
    pub fn begin_due_job_upgrade_analyses(&mut self, region: &str, now: SystemTime) {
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
                JobUpgradeAnalysis::begin("6.0".to_string(), Some("4.0".to_string()), began);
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
                JobUpgradeAnalysis::begin("6.0".to_string(), None, began);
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
