// SPDX-License-Identifier: CC0-1.0

//! The dataset-generation plane's state: the generations this service holds, and the WINDOW
//! each one reads sessions from.
//!
//! A generation is MINTED by `StartDatasetGeneration` — the call that starts it names the
//! dataset the examples are added to and where the sessions are read from, and this emulator
//! mints the `generationId` ([`mint_dataset_generation_id`]). `GetDatasetGeneration` reports
//! one of them back, so a `generationId` the dataset the path names holds none for is refused
//! with the sentence naming the generation as the missing resource
//! ([`DATASET_GENERATION_NOT_FOUND_MESSAGE`]), and a `datasetId` the account holds no dataset
//! under with the one naming the dataset ([`GENERATION_DATASET_NOT_FOUND_MESSAGE`]).
//!
//! THE WINDOW the sessions come from is settled by the START, not by the read: both trace
//! sources that state one leave `startTime` and `endTime` optional and the model documents what
//! the service fills in for an absent one — "The default is the time the generation starts" for
//! the end, and "The default is 7 days before `endTime`" for the start
//! (`smithy_query(query="doc", shape="CloudWatchLogsSourceConfig", member="endTime")` and
//! `member="startTime"`, the same two sentences on `OnlineEvaluationSourceConfig`). So the
//! window is DEFAULTED first and only then judged, which is the order
//! [`generation_window`] applies and the order its refusal states: a window whose start is not
//! earlier than its end selects no sessions at all, whichever side of it the request spelled.
//!
//! A generation's `status` is read off the CLOCK rather than stored: the operation "returns
//! immediately" and the generation it accepted is `IN_PROGRESS`, reaching its terminal status
//! one [`DATASET_GENERATION_TRANSITION_SPAN`] later, with no call needed to make it so
//! ([`DatasetGenerationRecord::status_as_of`]). Nothing is slept for and nothing is written by
//! a read: the instant the transition falls due follows from the instant the generation was
//! started.
//!
//! A dataset "can have only one generation in progress at a time", so a start addressed to a
//! dataset that already has one is the modelled conflict
//! ([`DATASET_GENERATION_IN_PROGRESS_MESSAGE`]) rather than a second generation.
//!
//! The plane has an explicit ceiling: `StartDatasetGeneration` is its growth site and a caller
//! chooses both the names it starts generations under and the `clientToken` each insert is
//! recorded with, so it is bounded by [`MAX_DATASET_GENERATIONS`] and
//! [`MAX_DATASET_GENERATION_IDEMPOTENCY_RECORDS`], each evicting its least recently started
//! record once that maximum is passed.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

use crate::ops::types::{
    CloudWatchLogsSourceConfig, DatasetGenerationSummary, GenerationErrorDetail, GenerationFilters,
    GenerationIdentifierCounts, GenerationResults, GenerationSelection, GenerationSelectionRecord,
    GenerationSource, GenerationSourceRecord, OnlineEvaluationSourceConfig,
    StartDatasetGenerationInput, TraceGenerationRecord, TraceSourceConfig, TurnCountRange,
};

use super::ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState;

/// The most dataset generations this emulator retains; the least recently started one is
/// evicted once the store passes it.
///
/// An EMULATOR ceiling, not an AWS quota: every `StartDatasetGeneration` appends a record, so
/// without one a caller looping on the start would grow the process heap without end.
pub const MAX_DATASET_GENERATIONS: usize = 256;

/// The most `StartDatasetGeneration` `clientToken` records this emulator retains.
pub const MAX_DATASET_GENERATION_IDEMPOTENCY_RECORDS: usize = 1_000;

/// How long a dataset generation runs for: `IN_PROGRESS` until one span has passed, terminal
/// from then on.
///
/// "The operation returns immediately. To track progress, call `GetDatasetGeneration`" — the
/// generation is accepted rather than finished — and AWS publishes no duration for how long
/// generating examples from a set of traces takes, so this span is the EMULATOR's own: long
/// enough that a caller which starts a generation and reads it back at once still observes the
/// transient status, short enough not to hold a test suite up.
pub const DATASET_GENERATION_TRANSITION_SPAN: Duration = Duration::from_secs(3);

/// `DatasetGenerationStatus` for a generation that has been accepted and is running (source:
/// smithy_query query="shape" shape="DatasetGenerationStatus", values IN_PROGRESS | COMPLETED |
/// COMPLETED_WITH_ERRORS | FAILED | DELETING).
pub const DATASET_GENERATION_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// `DatasetGenerationStatus` for a generation that has run to its end, from the same enum.
pub const DATASET_GENERATION_STATUS_COMPLETED: &str = "COMPLETED";

/// `DatasetGenerationStatus` for a generation whose record is on its way out: "the generation
/// record is being deleted", which is what `DeleteDatasetGeneration` answers for the deletion it
/// accepted.
pub const DATASET_GENERATION_STATUS_DELETING: &str = "DELETING";

/// `ScenarioType` for a generation that produces dynamic scenarios, which is what a request
/// naming no type produces: "If you don't specify a value, the generation produces `DYNAMIC`
/// scenarios" (source: smithy_query query="doc" shape="StartDatasetGenerationRequest"
/// member="scenarioType"). The other member of that enum is `FIXED`.
pub const SCENARIO_TYPE_DYNAMIC: &str = "DYNAMIC";

/// How far back a source window that states no `startTime` reaches: "The default is 7 days
/// before `endTime`" (source: smithy_query query="doc" shape="CloudWatchLogsSourceConfig"
/// member="startTime", and the same sentence on `OnlineEvaluationSourceConfig`).
pub const DEFAULT_GENERATION_WINDOW: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// How a start is refused when the window it reads sessions from does not run forwards.
///
/// The service DEFAULTS the open side of the window before it judges it — the end to the
/// instant the generation starts, the start to [`DEFAULT_GENERATION_WINDOW`] before that end —
/// so the sentence states the rule over the DEFAULTED window rather than over the two members
/// the request happened to carry. It has no variable part: it states what has to hold of the
/// window, not what either side of it was.
pub const GENERATION_WINDOW_ORDER_MESSAGE: &str =
    "startTime must be earlier than endTime after window defaulting";

/// How a start is refused when the dataset it addresses already has a generation running: "A
/// dataset can have only one generation in progress at a time" (source: smithy_query
/// query="doc" shape="StartDatasetGeneration"). The dataset the request addressed is the
/// sentence's only variable part.
pub fn dataset_generation_in_progress(dataset_id: &str) -> String {
    format!(
        "Dataset {dataset_id} already has a generation in progress. A dataset can have only one \
         generation in progress at a time."
    )
}

/// How `StartDatasetGeneration` refuses a `clientToken` that already started a generation from
/// a DIFFERENT request.
///
/// An `@idempotencyToken` identifies ONE request, so a token coming back beside another payload
/// is not a replay of the generation it started and cannot be answered with it: the operation
/// models `ConflictException` (HTTP 409), and the sentence has no variable part — it states
/// what is wrong with the pair, not what either side of it carried.
pub const DATASET_GENERATION_CLIENT_TOKEN_PAYLOAD_DIFFERS_MESSAGE: &str =
    "A different request was already submitted with this clientToken";

/// The window a generation reads sessions from, as the START settled it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerationWindow {
    /// The first instant a session may have been recorded at.
    pub start: SystemTime,
    /// The instant the window ends, which is the start of the generation for a request that
    /// states no end of its own.
    pub end: SystemTime,
}

/// The window `source` reads sessions from, defaulted as the model documents and then judged,
/// or [`GENERATION_WINDOW_ORDER_MESSAGE`] where the defaulted window does not run forwards.
///
/// `Ok(None)` is a source that states no window at all: a generation reading the sessions of a
/// batch evaluation takes the sessions of that job, so there is no window of its own to settle.
pub fn generation_window(
    source: &GenerationSource,
    now: SystemTime,
) -> Result<Option<GenerationWindow>, &'static str> {
    let GenerationSource::traceGeneration(trace) = source;
    let stated = match &trace.source_config {
        TraceSourceConfig::cloudWatchLogs(logs) => (logs.start_time, logs.end_time),
        TraceSourceConfig::onlineEvaluation(online) => (online.start_time, online.end_time),
        TraceSourceConfig::batchEvaluation(_) => return Ok(None),
    };
    // The END first: the start's default is stated relative to it, so a request that states
    // neither reaches back one default window from the instant the generation starts.
    let end = match stated.1 {
        Some(stated_end) => instant_of(stated_end),
        None => now,
    };
    let start = match stated.0 {
        Some(stated_start) => instant_of(stated_start),
        None => end
            .checked_sub(DEFAULT_GENERATION_WINDOW)
            .unwrap_or(SystemTime::UNIX_EPOCH),
    };
    if start >= end {
        return Err(GENERATION_WINDOW_ORDER_MESSAGE);
    }
    Ok(Some(GenerationWindow { start, end }))
}

/// The instant a modelled timestamp names, as a [`SystemTime`].
///
/// A timestamp carries seconds and subsecond nanos either side of the epoch, so an instant
/// before it is read back from the epoch rather than clamped to it.
fn instant_of(at: ::aws_smithy_types::DateTime) -> SystemTime {
    let seconds = at.secs();
    let nanos = u64::from(at.subsec_nanos());
    let from_epoch = Duration::new(seconds.unsigned_abs(), 0);
    let shifted = match seconds < 0 {
        true => SystemTime::UNIX_EPOCH.checked_sub(from_epoch),
        false => SystemTime::UNIX_EPOCH.checked_add(from_epoch),
    };
    shifted
        .and_then(|instant| instant.checked_add(Duration::from_nanos(nanos)))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// The sentence a call ADDRESSED TO a dataset — a start of a generation on it, or a listing of
/// the generations it holds — is refused with when the account holds no dataset under the id the
/// path named.
///
/// Entirely FIXED text: the data plane names the resource that did not resolve and no value of
/// the request — the caller already knows the `datasetId` it sent, and the remedy does not
/// depend on it. (The CONTROL plane words the same condition in a sentence of its own, which
/// names the member to verify; the two planes are recorded wording the refusal differently, so
/// the generation surface states its own.)
pub const GENERATION_DATASET_NOT_FOUND_MESSAGE: &str = "Dataset not found";

/// The sentence a call on ONE generation of a dataset is refused with when the path resolves no
/// generation.
///
/// Entirely FIXED text, for the same reason [`GENERATION_DATASET_NOT_FOUND_MESSAGE`] is: the
/// surface names the resource that did not resolve and quotes no value of the request back.
/// `DeleteDatasetGeneration` states it for ANY path that resolves no generation, the dataset's
/// own absence included: the delete is `@idempotent`, so what a repeated or raced delete is told
/// is that this generation's record is gone, and the parent it was nested under is never what a
/// delete of a generation reports missing.
pub const DATASET_GENERATION_NOT_FOUND_MESSAGE: &str = "Dataset generation not found";

/// Whether the account holds a dataset under `dataset_id` at `now`, read off the component that
/// OWNS datasets.
///
/// A READ of that store, materialising the dataset removals the clock already made due — which
/// were owed at this instant whether or not anybody called — and changing nothing else.
///
/// `true` where that component cannot be reached at all: a refusal naming the dataset as the
/// missing resource has to be grounded in what the owning service said, so an emulator with no
/// control plane mounted refuses nothing on its behalf. Call it with NO guard on this service's
/// own state held.
#[must_use]
pub fn generation_dataset_is_held<Eng: Send + Sync + 'static>(
    engine: &Eng,
    dataset_id: &str,
    now: SystemTime,
) -> bool {
    let Some(control) = control_plane::state::service_state(engine) else {
        return true;
    };
    let mut store = control.lock();
    store.expire_deleted_datasets(now);
    store.datasets.contains_key(dataset_id)
}

/// Why the dataset a `StartDatasetGeneration` addressed cannot have a generation started on
/// it, with the sentence it is refused with. Which modelled error carries the sentence is the
/// operation's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationDatasetUnavailable {
    /// The account holds no dataset under that id: the modelled `ResourceNotFoundException`.
    NotFound(String),
    /// The dataset is there and is not ready to take generated examples: the modelled
    /// `ConflictException`, which is what a request conflicting with the current state of the
    /// resource earns.
    NotActive(String),
    /// The component that owns datasets could not be reached, which is this emulator's fault
    /// and not the request's: a modelled `InternalServerException`.
    StoreUnavailable(String),
}

/// Resolve the dataset a generation would add its examples to, read off the component that
/// OWNS datasets.
///
/// A dataset is not this data plane's resource — this plane creates none — so it is resolved
/// against the control plane that does, exactly as a batch evaluation's dataset run is
/// ([`super::resolve_dataset_execution`]). What the model documents of it is enforced here, in
/// one place: "The dataset must be ACTIVE" (source: smithy_query query="doc"
/// shape="StartDatasetGeneration").
///
/// A READ of that store: it materialises the dataset removals the clock already made due,
/// which were owed at this instant whether or not anybody called, and changes nothing else.
pub fn resolve_generation_dataset<Eng: Send + Sync + 'static>(
    engine: &Eng,
    dataset_id: &str,
    now: SystemTime,
) -> Result<(), GenerationDatasetUnavailable> {
    let Some(control) = control_plane::state::service_state(engine) else {
        return Err(GenerationDatasetUnavailable::StoreUnavailable(
            // The sentence this service already states when the component that owns datasets
            // cannot be reached, so one condition reads the same wherever it is reported.
            super::DATASET_EXECUTION_STORE_UNAVAILABLE.to_string(),
        ));
    };
    let mut store = control.lock();
    store.expire_deleted_datasets(now);
    let Some(held) = store.datasets.get(dataset_id) else {
        return Err(GenerationDatasetUnavailable::NotFound(
            GENERATION_DATASET_NOT_FOUND_MESSAGE.to_string(),
        ));
    };
    let status = held.status_at(now);
    if status != control_plane::state::DATASET_STATUS_ACTIVE {
        return Err(GenerationDatasetUnavailable::NotActive(format!(
            "Dataset {dataset_id} is {status}. A dataset generation can only be started for a \
             dataset that is {}.",
            control_plane::state::DATASET_STATUS_ACTIVE
        )));
    }
    Ok(())
}

/// One dataset generation: what `StartDatasetGeneration` persisted, which is what every later
/// read of the generation reports.
#[derive(Debug, Clone)]
pub struct DatasetGenerationRecord {
    /// Minted by [`mint_dataset_generation_id`]; never client-supplied.
    pub generation_id: String,
    /// The dataset the generated examples are added to, as the request addressed it.
    pub dataset_id: String,
    pub name: String,
    pub description: Option<String>,
    /// `ScenarioType`: which kind of scenario this generation produces
    /// ([`SCENARIO_TYPE_DYNAMIC`] for a request that named none).
    pub scenario_type: String,
    /// Where the sessions are read from, as the starting request asked for it.
    pub source: GenerationSource,
    /// The window the sessions are read from, defaulted at the instant the generation started
    /// ([`generation_window`]); `None` for a source that states no window.
    pub window: Option<GenerationWindow>,
    /// What the generation made of the sessions its source held inside that window, counted
    /// when the generation was started ([`super::generation_results_of`]) and reported by every
    /// read of it, so two reads of one generation cannot report different counts.
    pub results: GenerationResults,
    pub created_at: SystemTime,
    /// The value [`ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState::next_seq`] handed
    /// this generation: its eviction order, and what keeps two generations started in the same
    /// millisecond apart.
    pub seq: u64,
}

impl DatasetGenerationRecord {
    /// A generation as the call that starts it leaves it: what `requested` asked for, with the
    /// window settled at `created_at` and nothing yet counted — the start fills
    /// [`Self::results`] in as soon as it has read the source
    /// ([`super::generation_results_of`]).
    pub fn started(
        seq: u64,
        requested: &StartDatasetGenerationInput,
        window: Option<GenerationWindow>,
        created_at: SystemTime,
    ) -> Self {
        Self {
            generation_id: mint_dataset_generation_id(&requested.name, created_at, seq),
            dataset_id: requested.dataset_id.clone(),
            name: requested.name.clone(),
            description: requested.description.clone(),
            scenario_type: requested
                .scenario_type
                .clone()
                .unwrap_or_else(|| SCENARIO_TYPE_DYNAMIC.to_string()),
            source: requested.source.clone(),
            window,
            results: GenerationResults::default(),
            created_at,
            seq,
        }
    }

    /// The instant this generation has run to its end, or `None` when that instant is not
    /// representable (so nothing can be past it).
    pub fn finished_at(&self) -> Option<SystemTime> {
        self.created_at.checked_add(DATASET_GENERATION_TRANSITION_SPAN)
    }

    /// This generation's `DatasetGenerationStatus` at `now`: `IN_PROGRESS` until it has run to
    /// its end, `COMPLETED` from then on. Read off the stored start instant and the clock, so a
    /// report of the generation states the transition that was already due without writing
    /// anything.
    pub fn status_as_of(&self, now: SystemTime) -> &'static str {
        match self.finished_at() {
            Some(finished_at) if now >= finished_at => DATASET_GENERATION_STATUS_COMPLETED,
            _ => DATASET_GENERATION_STATUS_IN_PROGRESS,
        }
    }

    /// The instant this generation finished, for a report made at `now`, and `None` while it is
    /// still running: a generation that has not finished has no completion instant to report.
    pub fn completed_at_as_of(&self, now: SystemTime) -> Option<SystemTime> {
        self.finished_at().filter(|finished_at| now >= *finished_at)
    }

    /// When this generation last changed at `now`: the instant of the most recent transition
    /// the clock has made due, which is its start instant while it is still running.
    pub fn updated_at_as_of(&self, now: SystemTime) -> SystemTime {
        self.completed_at_as_of(now).unwrap_or(self.created_at)
    }

    /// Whether this generation was started by the request these members describe: every member
    /// of `StartDatasetGeneration`'s payload beside the `clientToken` itself, compared by
    /// VALUE, so two requests that ask for the same work match however they were spelled on the
    /// wire.
    ///
    /// What an `@idempotencyToken` replay is decided against: the same token beside the same
    /// payload is a replay of this generation, and the same token beside any other payload is a
    /// second request ([`DATASET_GENERATION_CLIENT_TOKEN_PAYLOAD_DIFFERS_MESSAGE`]).
    pub fn was_started_with(
        &self,
        dataset_id: &str,
        name: &str,
        description: Option<&str>,
        scenario_type: Option<&str>,
        source: &GenerationSource,
    ) -> bool {
        self.dataset_id == dataset_id
            && self.name == name
            && self.description.as_deref() == description
            // A request that names no scenario type asks for the type the service fills in,
            // so it replays the generation that was started under that default.
            && self.scenario_type == scenario_type.unwrap_or(SCENARIO_TYPE_DYNAMIC)
            && &self.source == source
    }

    /// The source as a READ of this generation reports it
    /// (`GetDatasetGenerationResponse$source`): the configuration the start was given, with the
    /// selection reported as the record shape states it — a filter selection as the filters
    /// themselves, and an identifier selection as how MANY identifiers of each kind it named,
    /// which is what `GenerationIdentifierCounts` reports.
    pub fn reported_source(&self) -> GenerationSourceRecord {
        let GenerationSource::traceGeneration(trace) = &self.source;
        GenerationSourceRecord::traceGeneration(TraceGenerationRecord {
            source_config: Some(self.reported_source_config()),
            selection: trace.selection.as_ref().map(reported_selection),
            sampling: trace.sampling.clone(),
            ground_truth: trace.ground_truth.clone(),
            redaction_configuration: trace.redaction_configuration.clone(),
        })
    }

    /// The source configuration as a read reports it: the one the start was given, carrying the
    /// window the START SETTLED rather than the sides the request happened to spell.
    ///
    /// `$source` is "the source the generation was started with, including the resolved time
    /// window" and `TraceGenerationRecord$sourceConfig` is "where the generation reads sessions
    /// from, including the resolved time window" (source: `smithy_query(query="shape",
    /// shape="TraceGenerationRecord")`), so a request that left either side open reads back the
    /// instant the service filled in for it — which is the one piece of information a client
    /// needs to tell which span was actually read. A source that settles no window of its own is
    /// reported exactly as it arrived.
    fn reported_source_config(&self) -> TraceSourceConfig {
        let GenerationSource::traceGeneration(trace) = &self.source;
        let Some(window) = self.window else {
            return trace.source_config.clone();
        };
        let start = Some(super::reported_instant(window.start));
        let end = Some(super::reported_instant(window.end));
        match &trace.source_config {
            TraceSourceConfig::cloudWatchLogs(logs) => {
                TraceSourceConfig::cloudWatchLogs(CloudWatchLogsSourceConfig {
                    start_time: start,
                    end_time: end,
                    ..logs.clone()
                })
            }
            TraceSourceConfig::onlineEvaluation(online) => {
                TraceSourceConfig::onlineEvaluation(OnlineEvaluationSourceConfig {
                    start_time: start,
                    end_time: end,
                    ..online.clone()
                })
            }
            TraceSourceConfig::batchEvaluation(job) => {
                TraceSourceConfig::batchEvaluation(job.clone())
            }
        }
    }

    /// The total order dataset generations are reported in: newest first, with the start
    /// sequence breaking a tie between two started in the same millisecond.
    pub fn order_key(&self) -> (SystemTime, u64) {
        (self.created_at, self.seq)
    }

    /// This generation as a LISTING reports it (`DatasetGenerationSummary`): its identity, the
    /// dataset it belongs to and what the start was given, with the status and the completion
    /// instant the clock has carried it to by `now` — the same readings a full read of it
    /// reports, so the two surfaces cannot disagree. "To get a generation's counts and the
    /// request it was started with, call `GetDatasetGeneration`": a summary carries neither.
    pub fn summary(&self, now: SystemTime) -> DatasetGenerationSummary {
        DatasetGenerationSummary {
            generation_id: self.generation_id.clone(),
            dataset_id: self.dataset_id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            scenario_type: self.scenario_type.clone(),
            status: self.status_as_of(now).to_string(),
            created_at: super::reported_instant(self.created_at),
            completed_at: self.completed_at_as_of(now).map(super::reported_instant),
        }
    }

    /// What this generation has produced, as a read of it reports
    /// (`GetDatasetGenerationResponse$generationResults`): one count per stage of the
    /// generation, each over the sessions its trace source held inside the settled window.
    ///
    /// Counted ONCE, when the generation was started ([`super::generation_results_of`]): the
    /// window the start settled is what the sessions were read for, so every read of the
    /// generation reports the same counts and no read of it goes back to the source. They are
    /// reported from the start, while the generation is still running, because a count of what
    /// has been produced so far is what a caller tracking progress reads.
    pub fn generation_results(&self) -> GenerationResults {
        self.results.clone()
    }

    /// What went wrong while this generation ran, as a read of it reports
    /// (`GetDatasetGenerationResponse$errorDetails`): one entry per error class, and the empty
    /// list for a generation that has hit none — which is every generation here, since no
    /// session was read for one to fail on.
    pub fn error_details(&self) -> Vec<GenerationErrorDetail> {
        Vec::new()
    }
}

/// One selection as a read of the generation reports it; see
/// [`DatasetGenerationRecord::reported_source`].
///
/// "Filters are returned as submitted, with the resolved maximum turn count" (source:
/// `smithy_query(query="shape", shape="GenerationSelectionRecord")`), so a turn-count condition
/// that left its upper bound open reads back with the bound the service applies to it
/// ([`super::MAX_SESSION_TURNS`], "the default is 100"); a selection that stated no turn count
/// at all stated no bound to resolve.
fn reported_selection(selection: &GenerationSelection) -> GenerationSelectionRecord {
    match selection {
        GenerationSelection::Filters(filters) => {
            GenerationSelectionRecord::Filters(GenerationFilters {
                turn_count: filters.turn_count.as_ref().map(|turns| TurnCountRange {
                    min: turns.min,
                    max: Some(turns.max.unwrap_or(super::MAX_SESSION_TURNS)),
                }),
                ..filters.clone()
            })
        }
        GenerationSelection::Identifiers(identifiers) => {
            GenerationSelectionRecord::Identifiers(GenerationIdentifierCounts {
                session_id_count: identifiers
                    .session_ids
                    .as_ref()
                    .map(|ids| i32::try_from(ids.len()).unwrap_or(i32::MAX)),
                trace_id_count: identifiers
                    .trace_ids
                    .as_ref()
                    .map(|ids| i32::try_from(ids.len()).unwrap_or(i32::MAX)),
            })
        }
    }
}

/// Mint a `generationId` for a generation of `name` started at `created_at`.
///
/// "The generation ID starts with this name" (source: smithy_query query="doc"
/// shape="StartDatasetGenerationRequest" member="name"), and `DatasetGenerationId` publishes the
/// pattern every named resource of this service uses, so the id is this service's one form for
/// that pattern ([`super::mint_named_resource_id`]).
pub fn mint_dataset_generation_id(name: &str, created_at: SystemTime, seq: u64) -> String {
    super::mint_named_resource_id(name, created_at, seq)
}

impl ComAmazonawsBedrockagentcoreAmazonbedrockagentcoreState {
    /// The dataset generation this `StartDatasetGeneration` `clientToken` already started, or
    /// `None` when it has started none this store still holds.
    pub fn dataset_generation_for_token(
        &self,
        client_token: &str,
    ) -> Option<&DatasetGenerationRecord> {
        self.dataset_generation_idempotency
            .get(client_token)
            .and_then(|generation_id| self.dataset_generations.get(generation_id))
    }

    /// The generation of `dataset_id` that is still running at `now`, for the rule that a
    /// dataset has only one generation in progress at a time.
    pub fn dataset_generation_in_progress(
        &self,
        dataset_id: &str,
        now: SystemTime,
    ) -> Option<&DatasetGenerationRecord> {
        self.dataset_generations.values().find(|held| {
            held.dataset_id == dataset_id
                && held.status_as_of(now) == DATASET_GENERATION_STATUS_IN_PROGRESS
        })
    }

    /// Store a started dataset generation, recording `client_token` as the token that started
    /// it, and hold every bound this plane declares.
    pub fn insert_dataset_generation(
        &mut self,
        record: DatasetGenerationRecord,
        client_token: Option<String>,
    ) {
        if let Some(token) = client_token {
            self.dataset_generation_idempotency
                .insert(token, record.generation_id.clone());
        }
        self.dataset_generations
            .insert(record.generation_id.clone(), record);

        while self.dataset_generations.len() > MAX_DATASET_GENERATIONS {
            // The least recently started generation gives way first; the ones a live workflow
            // just started are the ones that stay readable.
            let Some(oldest) = self
                .dataset_generations
                .values()
                .min_by_key(|held| held.seq)
                .map(|held| held.generation_id.clone())
            else {
                break;
            };
            self.dataset_generations.remove(&oldest);
            // The tokens that pointed at it go with it: a token whose generation is gone would
            // otherwise let a replayed start mint a SECOND generation instead of answering with
            // the one it already started.
            self.dataset_generation_idempotency
                .retain(|_, held| held != &oldest);
        }
        while self.dataset_generation_idempotency.len()
            > MAX_DATASET_GENERATION_IDEMPOTENCY_RECORDS
        {
            // A token whose generation is already gone is of no use to a replay, so it gives
            // way before one that can still be answered.
            let Some(oldest) = self
                .dataset_generation_idempotency
                .iter()
                .min_by_key(|(token, generation_id)| {
                    (
                        self.dataset_generations
                            .get(*generation_id)
                            .map_or(0, |held| held.seq),
                        (*token).clone(),
                    )
                })
                .map(|(token, _)| token.clone())
            else {
                break;
            };
            self.dataset_generation_idempotency.remove(&oldest);
        }
    }

    /// The generations of ONE dataset, newest first ([`DatasetGenerationRecord::order_key`]),
    /// which is the order `ListDatasetGenerations` pages over: "AgentCore keeps a generation
    /// until you delete it with `DeleteDatasetGeneration` or delete the dataset", so a listing
    /// reports every generation this plane still holds for that dataset.
    pub fn dataset_generations_newest_first(
        &self,
        dataset_id: &str,
    ) -> Vec<&DatasetGenerationRecord> {
        let mut held: Vec<&DatasetGenerationRecord> = self
            .dataset_generations
            .values()
            .filter(|generation| generation.dataset_id == dataset_id)
            .collect();
        held.sort_by_key(|generation| ::std::cmp::Reverse(generation.order_key()));
        held
    }

    /// The dataset generation a call addressed, or the sentence naming the GENERATION as the
    /// missing resource ([`DATASET_GENERATION_NOT_FOUND_MESSAGE`]).
    ///
    /// Addressed BY its dataset: a `generationId` of another dataset resolves nothing here, for
    /// the same reason it resolves nothing at AWS — the generation is a resource OF the dataset
    /// the path names. Whether that DATASET is there at all is resolved first, by the component
    /// that owns it ([`generation_dataset_is_held`]), so this answers only for a dataset that
    /// holds no such generation.
    pub fn resolve_dataset_generation(
        &self,
        dataset_id: &str,
        generation_id: &str,
    ) -> Result<&DatasetGenerationRecord, String> {
        self.dataset_generations
            .get(generation_id)
            .filter(|held| held.dataset_id == dataset_id)
            .ok_or_else(|| DATASET_GENERATION_NOT_FOUND_MESSAGE.to_string())
    }

    /// Remove the dataset generation `DeleteDatasetGeneration` accepted a deletion of, or the
    /// sentence naming the generation as the missing resource.
    ///
    /// "Deletes the record of a dataset generation" — the RECORD is what goes, so the generation
    /// stops resolving and a later read of it is the modelled 404, while the examples it added
    /// stay in the dataset's draft. The tokens that pointed at it go with it, for the same
    /// reason an evicted generation's do: a token whose generation is gone would otherwise let a
    /// replayed start mint a second generation instead of answering with the one it started.
    pub fn remove_dataset_generation(
        &mut self,
        dataset_id: &str,
        generation_id: &str,
    ) -> Result<DatasetGenerationRecord, String> {
        self.resolve_dataset_generation(dataset_id, generation_id)?;
        let removed = self
            .dataset_generations
            .remove(generation_id)
            .ok_or_else(|| DATASET_GENERATION_NOT_FOUND_MESSAGE.to_string())?;
        self.dataset_generation_idempotency
            .retain(|_, held| held != generation_id);
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{CloudWatchLogsSourceConfig, TraceGenerationSource};

    /// One row of [`a_window_is_defaulted_before_it_is_judged`]: the two sides the request
    /// states, as seconds from the epoch, and the window they settle to — or the sentence the
    /// pair is refused with.
    type WindowRow = (&'static str, Option<i64>, Option<i64>, WindowVerdict);

    /// What a row expects of the settled window; see [`WindowRow`].
    type WindowVerdict = Result<(i64, i64), &'static str>;

    /// The instant a row states, as a modelled timestamp.
    fn at(seconds: i64) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_secs(seconds)
    }

    /// A trace source stating `start` and `end`, each as a number of seconds from the epoch.
    fn source(start: Option<i64>, end: Option<i64>) -> GenerationSource {
        GenerationSource::traceGeneration(TraceGenerationSource {
            source_config: TraceSourceConfig::cloudWatchLogs(CloudWatchLogsSourceConfig {
                service_names: vec!["checkout-agent".to_string()],
                start_time: start.map(at),
                end_time: end.map(at),
                ..CloudWatchLogsSourceConfig::default()
            }),
            selection: None,
            sampling: None,
            ground_truth: None,
            redaction_configuration: None,
        })
    }

    /// RULE: the open side of the window is DEFAULTED — the end to the instant the generation
    /// starts, the start to [`DEFAULT_GENERATION_WINDOW`] before that end — and the defaulted
    /// pair then has to run forwards.
    ///
    /// Rows span what the rule generalises over: which side the request states, the width of
    /// the window (down to one second) and the boundary the rule excludes (the two instants
    /// equal). The expected window is stated as seconds from the epoch, so the DEFAULTS
    /// themselves are pinned and not only the verdict.
    #[test]
    fn a_window_is_defaulted_before_it_is_judged() {
        // The instant each row's generation starts, far enough from the epoch that a default
        // window of 7 days before it is representable.
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let now_seconds = 1_800_000_000_i64;
        let default_window = i64::try_from(DEFAULT_GENERATION_WINDOW.as_secs())
            .expect("the default window is representable");
        // (case, the stated start, the stated end, the window it settles to)
        let rows: [WindowRow; 7] = [
            (
                "both sides stated, a week apart",
                Some(1_700_000_000),
                Some(1_700_604_800),
                Ok((1_700_000_000, 1_700_604_800)),
            ),
            (
                "both sides stated, one second apart",
                Some(1_700_000_000),
                Some(1_700_000_001),
                Ok((1_700_000_000, 1_700_000_001)),
            ),
            (
                "the two instants equal, the boundary the rule excludes",
                Some(1_700_000_000),
                Some(1_700_000_000),
                Err(GENERATION_WINDOW_ORDER_MESSAGE),
            ),
            (
                "stated backwards",
                Some(1_700_604_800),
                Some(1_700_000_000),
                Err(GENERATION_WINDOW_ORDER_MESSAGE),
            ),
            (
                "neither side stated: the end is the generation's start and the start one \
                 default window before it",
                None,
                None,
                Ok((now_seconds - default_window, now_seconds)),
            ),
            (
                "only the end stated: the start is one default window before THAT end",
                None,
                Some(1_700_604_800),
                Ok((1_700_604_800 - default_window, 1_700_604_800)),
            ),
            (
                "only a start after the generation's own start, which the defaulted end \
                 cannot be later than",
                Some(now_seconds + 1),
                None,
                Err(GENERATION_WINDOW_ORDER_MESSAGE),
            ),
        ];
        for (case, start, end, expected) in rows {
            let settled = generation_window(&source(start, end), now);
            let actual = settled.as_ref().map(|window| {
                window.map(|window| {
                    (
                        seconds_from_epoch(window.start),
                        seconds_from_epoch(window.end),
                    )
                })
            });
            match expected {
                Ok(window) => assert_eq!(
                    actual,
                    Ok(Some(window)),
                    "case {case:?}: expected the window {window:?}, got {actual:?}"
                ),
                Err(said) => assert_eq!(
                    settled.err(),
                    Some(said),
                    "case {case:?}: expected the window refused with {said:?}, got {actual:?}"
                ),
            }
        }
    }

    /// A source that states no window at all settles none: a generation reading the sessions of
    /// a batch evaluation takes that job's sessions, so there is no window of its own.
    #[test]
    fn a_source_that_states_no_window_settles_none() {
        let settled = generation_window(
            &GenerationSource::traceGeneration(TraceGenerationSource {
                source_config: TraceSourceConfig::batchEvaluation(
                    crate::ops::types::BatchEvaluationSourceConfig {
                        batch_evaluation_arn: "arn:aws:bedrock-agentcore:us-west-2:000000000000:\
                                               batch-evaluate/nightly-1a2b3c4d5e"
                            .to_string(),
                    },
                ),
                selection: None,
                sampling: None,
                ground_truth: None,
                redaction_configuration: None,
            }),
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000),
        );
        assert_eq!(
            settled,
            Ok(None),
            "case \"a batch-evaluation source\": expected no window of its own, got {settled:?}"
        );
    }

    /// How many seconds from the epoch an instant is, for a row to state.
    fn seconds_from_epoch(at: SystemTime) -> i64 {
        at.duration_since(SystemTime::UNIX_EPOCH)
            .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
            .unwrap_or_default()
    }
}
