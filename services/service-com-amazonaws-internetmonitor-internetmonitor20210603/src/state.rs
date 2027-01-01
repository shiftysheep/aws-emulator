// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-internetmonitor-internetmonitor20210603 service.
//!
//! The service's primary resource is the **monitor**: `CreateMonitor` stores one here and
//! every other monitor operation (`GetMonitor`, `ListMonitors`, `UpdateMonitor`,
//! `DeleteMonitor`, `TagResource`, `UntagResource`, `ListTagsForResource`) computes its
//! answer from this one store, so a create is observable from a get/list and a delete is
//! observable as an absence.
//!
//! A monitor's **health events** live beside it, in one store keyed by
//! `(MonitorName, EventId)`, so `ListHealthEvents` reports exactly the events recorded for
//! the monitor it names and a monitor nothing has recorded an event for reports none.
//! The service's **internet events** (see [`InternetEventRecord`]), which
//! `ListInternetEvents` and `GetInternetEvent` report, live in their own store beside
//! them, holding the feed [`internet_event_feed`] observes for the service itself (an
//! internet event is a global observation every account reads, not a resource a caller
//! creates).
//!
//! The query interface's **queries** (see [`QueryRecord`]) live in one store keyed by
//! `QueryId`: `StartQuery` mints one, `GetQueryStatus` reports its status and `StopQuery`
//! cancels it, so a started query is observable from a poll and a cancel is observable in
//! what the next poll reports.
//!
//! The small helpers below (region, ARN, wire timestamp, epoch seconds, page token) live
//! beside the store rather than in one operation's file because several handlers need
//! exactly the same rule and two copies of it would be two rules.

mod internet_event_feed;

pub use internet_event_feed::{
    seed_event_id, seed_internet_events, INTERNET_EVENT_FEED_WINDOW, SEEDED_INTERNET_EVENTS,
};

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    ClientLocation, FilterParameter, HealthEventsConfig, ImpactedLocation,
    InternetMeasurementsLogDelivery, ValidationException,
};

/// `MonitorConfigState` members, as the model spells them (see
/// `crate::ops::types::MONITOR_CONFIG_STATE_VALUES`).
pub const MONITOR_STATE_PENDING: &str = "PENDING";
/// See [`MONITOR_STATE_PENDING`].
pub const MONITOR_STATE_ACTIVE: &str = "ACTIVE";
/// See [`MONITOR_STATE_PENDING`].
pub const MONITOR_STATE_INACTIVE: &str = "INACTIVE";

/// The `MonitorProcessingStatusCode` every monitor this emulator holds reports (see
/// `crate::ops::types::MONITOR_PROCESSING_STATUS_CODE_VALUES`).
///
/// `ProcessingStatus` is "the health of the data processing for the monitor" — a property
/// of the measurement pipeline, not of the monitor's configuration state. This emulator
/// runs exactly one pipeline state: a monitor's measurements are being gathered and no
/// insight has yet been produced from them, which is what `COLLECTING_DATA` reports.
pub const PROCESSING_STATUS_COLLECTING_DATA: &str = "COLLECTING_DATA";

/// The `ProcessingStatusInfo` that goes with [`PROCESSING_STATUS_COLLECTING_DATA`]: the
/// sentence AWS words this processing state with. It is fixed text — the member carries no
/// part of the request and no value from this service's state.
pub const PROCESSING_STATUS_INFO_COLLECTING_DATA: &str =
    "The monitor is OK and is collecting data-points to produce insights";

/// `HealthEventStatus` members, as the model spells them (see
/// `crate::ops::types::HEALTH_EVENT_STATUS_VALUES`).
pub const HEALTH_EVENT_STATUS_ACTIVE: &str = "ACTIVE";
/// See [`HEALTH_EVENT_STATUS_ACTIVE`].
pub const HEALTH_EVENT_STATUS_RESOLVED: &str = "RESOLVED";

/// The region an emulated ARN carries when the request names none.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The ARN namespace of this service, as `OPERATIONS.md` records it.
pub const ARN_NAMESPACE: &str = "internetmonitor";

/// How long a monitor reports `PENDING` before the clock owes it the configuration state
/// a call asked it into.
///
/// Every call that asks a monitor into a configuration state answers with the non-terminal
/// `PENDING` state — `CreateMonitor`, which asks for `ACTIVE`, and `UpdateMonitor`, which
/// asks for the state its request carried — so that transition is owed by the clock rather
/// than by any later call. The span is chosen (AWS documents no duration for it) and is
/// deliberately non-zero, so a caller polling immediately after the call still observes
/// `PENDING`.
pub const MONITOR_ACTIVATION_DELAY: Duration = Duration::from_millis(400);

/// The most monitors this emulator holds for its one account.
///
/// A bound on the store, not a claim about an AWS quota: the store lives as long as the
/// process and grows one record per `CreateMonitor`, so the request path needs a ceiling.
/// `CreateMonitor` answers its own modelled `LimitExceededException` (HTTP 403, "The
/// request exceeded a service quota") at the ceiling rather than growing without limit.
pub const MAX_MONITORS: usize = 200;

/// The most `ClientToken` records this emulator keeps per operation.
///
/// The backstop that bounds the idempotency maps even inside one retention window: a
/// caller can send a fresh token on every `UpdateMonitor` call, and an update creates no
/// resource whose deletion would release the record.
pub const MAX_CLIENT_TOKENS: usize = 1024;

/// How long a `ClientToken` record is honoured before the clock expires it.
///
/// A chosen window (AWS documents no retention for this service's idempotency tokens),
/// long enough that a client's own retries are still de-duplicated.
pub const CLIENT_TOKEN_RETENTION: Duration = Duration::from_secs(24 * 60 * 60);

/// The most resources one monitor holds.
///
/// `Resources` / `ResourcesToAdd` are `SetOfARNs` lists the model gives no length
/// constraint, and the set they merge into lives as long as the process, so the per-record
/// collection needs a ceiling just as the record count does. A bound on this emulator's
/// store, not a claim about an AWS quota: `CreateMonitor` and `UpdateMonitor` answer their
/// modelled `LimitExceededException` (HTTP 403, "The request exceeded a service quota")
/// rather than growing past it.
pub const MAX_RESOURCES_PER_MONITOR: usize = 100;

/// The most tags one monitor holds, which the model states: "The tags for a monitor. You
/// can add a maximum of 50 tags in Internet Monitor."
/// (`smithy_query(query="doc",shape="CreateMonitorInput",member="Tags")`). `TagMap`'s own
/// 0..200 length bounds one REQUEST, not the stored map that `TagResource` merges into.
pub const MAX_TAGS_PER_MONITOR: usize = 50;

/// `InternetEventStatus` members, as the model spells them (see
/// `crate::ops::types::INTERNET_EVENT_STATUS_VALUES`).
pub const INTERNET_EVENT_STATUS_ACTIVE: &str = "ACTIVE";
/// See [`INTERNET_EVENT_STATUS_ACTIVE`].
pub const INTERNET_EVENT_STATUS_RESOLVED: &str = "RESOLVED";

/// The most internet events this emulator holds.
///
/// A bound on the store, not a claim about an AWS quota: the store lives as long as the
/// process, so [`ComAmazonawsInternetmonitorInternetmonitor20210603State::record_internet_event`]
/// keeps the most recently started events and drops the rest once the ceiling is reached.
pub const MAX_INTERNET_EVENTS: usize = 1024;

/// The most health events this emulator holds for one monitor.
///
/// A bound on the store, not a claim about an AWS quota: [`HealthEventRecord`]s live as
/// long as the process, so the collection needs a ceiling just as the monitor store does.
/// [`ComAmazonawsInternetmonitorInternetmonitor20210603State::record_health_event`]
/// refuses a record past the ceiling rather than growing without limit.
pub const MAX_HEALTH_EVENTS_PER_MONITOR: usize = 100;

/// `QueryStatus` members, as the model spells them (see
/// `crate::ops::types::QUERY_STATUS_VALUES`), with the meaning the model documents for
/// each: `QUEUED` is scheduled to run, `RUNNING` in progress, `SUCCEEDED` complete,
/// `FAILED` ended in an error and `CANCELED` stopped by its caller.
pub const QUERY_STATUS_QUEUED: &str = "QUEUED";
/// See [`QUERY_STATUS_QUEUED`].
pub const QUERY_STATUS_RUNNING: &str = "RUNNING";
/// See [`QUERY_STATUS_QUEUED`].
pub const QUERY_STATUS_SUCCEEDED: &str = "SUCCEEDED";
/// See [`QUERY_STATUS_QUEUED`].
pub const QUERY_STATUS_FAILED: &str = "FAILED";
/// See [`QUERY_STATUS_QUEUED`].
pub const QUERY_STATUS_CANCELED: &str = "CANCELED";

/// How long each step of a started query's lifecycle takes before the clock owes the next
/// one: `QUEUED` -> `RUNNING` after one span, `RUNNING` -> `SUCCEEDED` after the second.
///
/// `StartQuery` answers with the query in the non-terminal `QUEUED` state, so both
/// transitions are owed by the clock rather than by any later call. The span is chosen
/// (AWS documents no duration for it) and is deliberately non-zero, so a caller polling
/// immediately after the start still observes `QUEUED`.
pub const QUERY_STEP_DELAY: Duration = Duration::from_secs(3);

/// The most queries this emulator holds.
///
/// A bound on the store, not a claim about an AWS quota: the store lives as long as the
/// process and grows one record per `StartQuery`, so
/// [`ComAmazonawsInternetmonitorInternetmonitor20210603State::record_query`] evicts the
/// queries started longest ago rather than growing without limit.
pub const MAX_QUERIES: usize = 256;

/// One idempotency record: the monitor a `ClientToken` acted on, and when it did, so the
/// record can be expired and evicted.
#[derive(Debug, Clone)]
pub struct ClientTokenRecord {
    /// The `MonitorName` the call carrying this token created or updated.
    pub monitor_name: String,
    /// When the token was recorded.
    pub recorded_at: SystemTime,
}

/// The configuration state the clock owes a monitor, and the instant from which it is
/// due.
///
/// A call that asks a monitor into a configuration state does not apply it: the monitor
/// reports [`MONITOR_STATE_PENDING`] and reaches the asked-for state once
/// [`MONITOR_ACTIVATION_DELAY`] has passed, which [`MonitorRecord::settle`] materialises.
/// The pair lives in one value so the state and its due instant cannot drift apart.
#[derive(Debug, Clone)]
pub struct OwedConfigState {
    /// The `MonitorConfigState` the monitor reaches when the clock owes it.
    pub status: String,
    /// The instant from which [`Self::status`] is due.
    pub due: SystemTime,
}

/// One stored monitor: every member `GetMonitor` reports, plus the configuration state the
/// clock still owes it.
#[derive(Debug, Clone)]
pub struct MonitorRecord {
    /// `MonitorName` — the store's key, kept on the record so a value-only scan can
    /// report it.
    pub name: String,
    /// `MonitorArn`, built by [`monitor_arn`].
    pub arn: String,
    /// `Resources`. A `SetOfARNs` in the model, so it is stored as a set: duplicates
    /// collapse and `UpdateMonitor`'s add/remove are a union/difference.
    pub resources: BTreeSet<String>,
    /// `Status`, one of [`MONITOR_STATE_PENDING`] / [`MONITOR_STATE_ACTIVE`] /
    /// [`MONITOR_STATE_INACTIVE`].
    pub status: String,
    /// `ProcessingStatus` — the health of this monitor's data processing, which is a
    /// property of the measurement pipeline and not of [`Self::status`] (see
    /// [`PROCESSING_STATUS_COLLECTING_DATA`]).
    pub processing_status: Option<String>,
    /// `ProcessingStatusInfo`, the text that goes with [`Self::processing_status`].
    pub processing_status_info: Option<String>,
    /// `CreatedAt`.
    pub created_at: SystemTime,
    /// `ModifiedAt`, bumped by every call that mutates the record.
    pub modified_at: SystemTime,
    /// When set, the configuration state the clock still owes this monitor;
    /// [`MonitorRecord::settle`] materialises it. `None` once the monitor has reached a
    /// state the clock owes nothing from.
    pub owed_status: Option<OwedConfigState>,
    /// `Tags`, shared by `GetMonitor`, `TagResource`, `UntagResource` and
    /// `ListTagsForResource`.
    pub tags: BTreeMap<String, String>,
    /// `MaxCityNetworksToMonitor`.
    pub max_city_networks_to_monitor: Option<i32>,
    /// `TrafficPercentageToMonitor`.
    pub traffic_percentage_to_monitor: Option<i32>,
    /// `InternetMeasurementsLogDelivery`. Not optional on the record: a monitor always
    /// HAS a log-delivery configuration, and one nothing has been published to is the
    /// empty configuration rather than no configuration at all, so `GetMonitor` reports
    /// the structure whether or not a call has filled it in.
    pub internet_measurements_log_delivery: InternetMeasurementsLogDelivery,
    /// `HealthEventsConfig`, as the call that stored it carried it: a monitor nothing has
    /// configured carries no configuration at all, and a configuration carries only the
    /// members its own call named, so what a read reports is the configuration this record
    /// holds and never a member the caller never set.
    pub health_events_config: Option<HealthEventsConfig>,
}

impl MonitorRecord {
    /// Materialise the transition the clock already owed at `now`.
    ///
    /// A reporting operation calls this before it reads: the monitor would have reached
    /// the owed state at this instant whether or not anybody called, so making it so is
    /// not a mutation driven by the read. A monitor the clock owes nothing is left where
    /// it is.
    pub fn settle(&mut self, now: SystemTime) {
        if let Some(owed) = self.owed_status.as_ref() {
            if now >= owed.due {
                self.status = owed.status.clone();
                self.owed_status = None;
            }
        }
    }

    /// The configuration state this monitor settles into: the state the clock owes it when
    /// one is owed, and its current state otherwise.
    ///
    /// What a call that changes a configuration but asks for no state leaves the monitor
    /// headed for.
    pub fn settled_status(&self) -> &str {
        self.owed_status
            .as_ref()
            .map_or(self.status.as_str(), |owed| owed.status.as_str())
    }

    /// Record that a call asked this monitor into `status`: the configuration change is
    /// applied asynchronously, so the monitor reports [`MONITOR_STATE_PENDING`] from now
    /// and the clock owes it `status` once [`MONITOR_ACTIVATION_DELAY`] has passed.
    ///
    /// One rule for every call that changes a monitor's configuration — `CreateMonitor`
    /// (which asks for [`MONITOR_STATE_ACTIVE`]) and `UpdateMonitor` (which asks for the
    /// state its request carried, or for [`Self::settled_status`] when it carried none) —
    /// so a client polling for the documented `PENDING` -> settled transition observes it
    /// whichever call started it.
    pub fn request_config_state(&mut self, status: impl Into<String>, now: SystemTime) {
        self.status = MONITOR_STATE_PENDING.to_string();
        self.owed_status = Some(OwedConfigState {
            status: status.into(),
            due: now + MONITOR_ACTIVATION_DELAY,
        });
    }
}

/// One started query of the query interface: which monitor it queries, what it asked for,
/// and where it is in the lifecycle the model documents (`QUEUED` -> `RUNNING` ->
/// `SUCCEEDED`).
///
/// `StartQuery` mints one of these — the model documents it as starting a query and
/// returning "the internally-generated identifier of a specific query" — and
/// `GetQueryStatus` reports it, `StopQuery` cancels it. The two instants below are the
/// clock-owed transitions, materialised by [`QueryRecord::settle`] rather than by a timer.
#[derive(Debug, Clone)]
pub struct QueryRecord {
    /// `QueryId` — the store's key, kept on the record so a value-only scan can report it.
    pub query_id: String,
    /// The `MonitorName` the query runs against: a `QueryId` is reportable only through
    /// the monitor it was started for, so both halves have to match for a lookup to
    /// resolve (see
    /// [`ComAmazonawsInternetmonitorInternetmonitor20210603State::query_for`]).
    pub monitor_name: String,
    /// `QueryType`, one of `crate::ops::types::QUERY_TYPE_VALUES`.
    pub query_type: String,
    /// The requested `StartTime`, on the scale [`epoch_seconds`] uses.
    pub start_time: f64,
    /// The requested `EndTime`, on the same scale as [`Self::start_time`].
    pub end_time: f64,
    /// The `FilterParameters` the request carried, which define what the query returns.
    pub filter_parameters: Vec<FilterParameter>,
    /// `Status`, one of [`QUERY_STATUS_QUEUED`] / [`QUERY_STATUS_RUNNING`] /
    /// [`QUERY_STATUS_SUCCEEDED`] / [`QUERY_STATUS_FAILED`] / [`QUERY_STATUS_CANCELED`].
    pub status: String,
    /// When the query was started.
    pub created_at: SystemTime,
    /// When set, the instant from which this query's `QUEUED` -> `RUNNING` transition is
    /// due. `None` once it is no longer owed.
    pub running_at: Option<SystemTime>,
    /// When set, the instant from which this query's `RUNNING` -> `SUCCEEDED` transition
    /// is due. `None` once it is no longer owed.
    pub succeeded_at: Option<SystemTime>,
}

impl QueryRecord {
    /// A freshly started query of `monitor_name`, `QUEUED` and owed both of the
    /// transitions the model's lifecycle documents.
    pub fn new(
        query_id: impl Into<String>,
        monitor_name: impl Into<String>,
        query_type: impl Into<String>,
        start_time: f64,
        end_time: f64,
        filter_parameters: Vec<FilterParameter>,
        now: SystemTime,
    ) -> Self {
        Self {
            query_id: query_id.into(),
            monitor_name: monitor_name.into(),
            query_type: query_type.into(),
            start_time,
            end_time,
            filter_parameters,
            status: QUERY_STATUS_QUEUED.to_string(),
            created_at: now,
            running_at: Some(now + QUERY_STEP_DELAY),
            succeeded_at: Some(now + QUERY_STEP_DELAY + QUERY_STEP_DELAY),
        }
    }

    /// Materialise the transitions the clock already owed at `now`.
    ///
    /// A reporting operation calls this before it reads, for the same reason
    /// [`MonitorRecord::settle`] exists: the query would have reached this status at this
    /// instant whether or not anybody polled. A query that has reached a terminal status
    /// is owed nothing, so nothing moves it again.
    pub fn settle(&mut self, now: SystemTime) {
        if self.is_terminal() {
            return;
        }
        if let Some(due) = self.running_at {
            if now >= due {
                self.status = QUERY_STATUS_RUNNING.to_string();
                self.running_at = None;
            }
        }
        if let Some(due) = self.succeeded_at {
            if now >= due {
                self.status = QUERY_STATUS_SUCCEEDED.to_string();
                self.succeeded_at = None;
            }
        }
    }

    /// Whether this query has reached a status nothing moves it out of.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            QUERY_STATUS_SUCCEEDED | QUERY_STATUS_FAILED | QUERY_STATUS_CANCELED
        )
    }

    /// Stop a query that is still in progress, which is what `StopQuery` does ("Stop a
    /// query that is progress for a specific monitor"): it becomes `CANCELED` and the
    /// clock owes it nothing further. A query that has already reached a terminal status
    /// keeps it — stopping cannot un-finish work that is done.
    pub fn cancel(&mut self) {
        if self.is_terminal() {
            return;
        }
        self.status = QUERY_STATUS_CANCELED.to_string();
        self.running_at = None;
        self.succeeded_at = None;
    }
}

/// One internet event the service knows about: an issue on the public internet that
/// degrades performance or availability for a client location.
///
/// Internet events are the service's own observations of the global internet, never
/// something a caller creates: the model declares no operation that creates, updates or
/// deletes one, and both operations that report them (`ListInternetEvents`,
/// `GetInternetEvent`) are `@readonly`. The feed every account reads is therefore a
/// property of the service, held in this store from the moment it exists (see
/// [`seed_internet_events`]), and the reporting operations answer from exactly the records
/// it holds.
#[derive(Debug, Clone)]
pub struct InternetEventRecord {
    /// `EventId` — the store's key, kept on the record so a value-only scan can report
    /// it.
    pub event_id: String,
    /// `EventArn`, built by [`internet_event_arn`].
    pub event_arn: String,
    /// `StartedAt`: when the event started. Every time filter in
    /// `ListInternetEvents` bounds THIS instant ("Both start time and end time specify
    /// the time when an event started").
    pub started_at: SystemTime,
    /// `EndedAt`, which the model leaves empty until the event ends: "The time when an
    /// internet event ended. If the event hasn't ended yet, this value is empty."
    /// [`InternetEventRecord::status`] is derived from it.
    pub ended_at: Option<SystemTime>,
    /// `ClientLocation`: the impacted location.
    pub client_location: ClientLocation,
    /// `EventType`, one of `crate::ops::types::INTERNET_EVENT_TYPE_VALUES`.
    pub event_type: String,
}

impl InternetEventRecord {
    /// A record for the event `event_id`, with its ARN built once by
    /// [`internet_event_arn`] so every reporting operation reports the same one.
    pub fn new(
        event_id: impl Into<String>,
        started_at: SystemTime,
        ended_at: Option<SystemTime>,
        client_location: ClientLocation,
        event_type: impl Into<String>,
    ) -> Self {
        let event_id = event_id.into();
        Self {
            event_arn: internet_event_arn(&event_id),
            event_id,
            started_at,
            ended_at,
            client_location,
            event_type: event_type.into(),
        }
    }

    /// `EventStatus`, derived rather than stored: an event the model still reports with no
    /// `EndedAt` has not ended, so it is `ACTIVE`; one that has an end instant is
    /// `RESOLVED`. Deriving it is what keeps the two members from disagreeing.
    pub fn status(&self) -> &'static str {
        if self.ended_at.is_some() {
            INTERNET_EVENT_STATUS_RESOLVED
        } else {
            INTERNET_EVENT_STATUS_ACTIVE
        }
    }
}

/// One stored health event of one monitor: every member a health-event report carries.
///
/// Internet Monitor raises these itself, from the internet-measurement pipeline it runs
/// behind a monitor, and its API has no operation that creates one — so this store holds
/// exactly the events something recorded here, and a monitor nothing has recorded an event
/// for has none. `Status` is NOT stored: it follows from whether the event has ended (see
/// [`HealthEventRecord::status`]), so one record cannot disagree with itself.
#[derive(Debug, Clone)]
pub struct HealthEventRecord {
    /// The `MonitorName` this event belongs to — half of the store's key, kept on the
    /// record so a value-only scan can report it.
    pub monitor_name: String,
    /// `EventId`, the other half of the store's key.
    pub event_id: String,
    /// `EventArn`, built by [`health_event_arn`].
    pub arn: String,
    /// `StartedAt`.
    pub started_at: SystemTime,
    /// `EndedAt`: unset while the event is still ongoing, which is also what makes it
    /// report `ACTIVE`.
    pub ended_at: Option<SystemTime>,
    /// `CreatedAt`.
    pub created_at: SystemTime,
    /// `LastUpdatedAt`.
    pub last_updated_at: SystemTime,
    /// `ImpactedLocations`.
    pub impacted_locations: Vec<ImpactedLocation>,
    /// `ImpactType`, one of `crate::ops::types::HEALTH_EVENT_IMPACT_TYPE_VALUES`.
    pub impact_type: String,
    /// `PercentOfTotalTrafficImpacted`.
    pub percent_of_total_traffic_impacted: Option<f64>,
    /// `HealthScoreThreshold`, whose modelled default is 0.
    pub health_score_threshold: f64,
}

impl HealthEventRecord {
    /// A record for `event_id` of `monitor_name`, started at `started_at` and still
    /// ongoing, with the ARN this service mints for it. A caller then sets the members
    /// its event actually carries.
    pub fn new(
        region: &str,
        monitor_name: &str,
        event_id: &str,
        impact_type: &str,
        started_at: SystemTime,
    ) -> Self {
        Self {
            monitor_name: monitor_name.to_string(),
            event_id: event_id.to_string(),
            arn: health_event_arn(region, monitor_name, event_id),
            started_at,
            ended_at: None,
            created_at: started_at,
            last_updated_at: started_at,
            impacted_locations: Vec::new(),
            impact_type: impact_type.to_string(),
            percent_of_total_traffic_impacted: None,
            health_score_threshold: 0.0,
        }
    }

    /// `Status`: an event that has not ended is still `ACTIVE`, and one that has is
    /// `RESOLVED`.
    pub fn status(&self) -> &'static str {
        if self.ended_at.is_some() {
            HEALTH_EVENT_STATUS_RESOLVED
        } else {
            HEALTH_EVENT_STATUS_ACTIVE
        }
    }

    /// The instant this event's own interval ends: when it ended, or `now` for an event
    /// that is still ongoing — never before it started.
    pub fn interval_end(&self, now: SystemTime) -> SystemTime {
        self.ended_at.unwrap_or(now).max(self.started_at)
    }
}

/// Per-service state for com-amazonaws-internetmonitor-internetmonitor20210603. A handler reaches it through [`service_state`].
///
/// Every map here is explicitly bounded, because this store lives for the whole life of
/// the process and grows on the request path: `monitors` is capped at [`MAX_MONITORS`]
/// (`CreateMonitor` answers its modelled `LimitExceededException` at the cap), and the two
/// idempotency maps are capped at [`MAX_CLIENT_TOKENS`] entries each and expire after
/// [`CLIENT_TOKEN_RETENTION`] (see [`Self::record_create_token`]).
///
/// A fresh store holds no monitor, no query and no health event — those exist only once a
/// caller creates them — but it DOES hold the service's own internet-event feed, which no
/// caller creates (see [`Default`] and [`seed_internet_events`]).
#[derive(Debug)]
pub struct ComAmazonawsInternetmonitorInternetmonitor20210603State {
    /// Every monitor, keyed by `MonitorName`. A `BTreeMap` so `ListMonitors` pages over a
    /// stable total order and its `NextToken` can name a resume point. Bounded by
    /// [`MAX_MONITORS`].
    pub monitors: BTreeMap<String, MonitorRecord>,
    /// `CreateMonitor` `ClientToken` -> the monitor that call created. Bounded; reach it
    /// through [`Self::record_create_token`] / [`Self::create_token_target`].
    pub create_client_tokens: HashMap<String, ClientTokenRecord>,
    /// `UpdateMonitor` `ClientToken` -> the monitor that call updated. Kept apart from
    /// [`Self::create_client_tokens`] so one token reused across the two operations cannot
    /// make an update look already-applied. Bounded the same way.
    pub update_client_tokens: HashMap<String, ClientTokenRecord>,
    /// Every internet event the service knows about, keyed by `EventId`. A `BTreeMap` so
    /// `ListInternetEvents` pages over a stable total order and its `NextToken` can name a
    /// resume point. Bounded by [`MAX_INTERNET_EVENTS`] and written through
    /// [`Self::record_internet_event`]; a fresh store already holds the service's own feed
    /// (see [`seed_internet_events`]), because an internet event is an observation the
    /// service makes of the public internet rather than anything a caller creates (see
    /// [`InternetEventRecord`]).
    pub internet_events: BTreeMap<String, InternetEventRecord>,
    /// Every health event, keyed by `(MonitorName, EventId)`. A `BTreeMap` so one
    /// monitor's events are a contiguous range in a stable total order, which is what lets
    /// `ListHealthEvents` page over them with a `NextToken` that names a resume point.
    /// Bounded by [`MAX_HEALTH_EVENTS_PER_MONITOR`] per monitor; reach it through
    /// [`Self::health_events_for`] / [`Self::record_health_event`].
    pub health_events: BTreeMap<(String, String), HealthEventRecord>,
    /// Every started query, keyed by `QueryId`. Bounded by [`MAX_QUERIES`] and written
    /// through [`Self::record_query`]; read through [`Self::query_for`], which also
    /// checks the monitor the query belongs to.
    pub queries: BTreeMap<String, QueryRecord>,
}

impl Default for ComAmazonawsInternetmonitorInternetmonitor20210603State {
    /// A fresh store: no monitor, query, health event or idempotency record — a caller
    /// has created none yet — and the service's own internet-event feed, which no caller
    /// creates and which every account therefore reads from the first call (see
    /// [`seed_internet_events`]).
    fn default() -> Self {
        let mut store = Self {
            monitors: BTreeMap::new(),
            create_client_tokens: HashMap::new(),
            update_client_tokens: HashMap::new(),
            internet_events: BTreeMap::new(),
            health_events: BTreeMap::new(),
            queries: BTreeMap::new(),
        };
        for event in seed_internet_events(SystemTime::now()) {
            store.record_internet_event(event);
        }
        store
    }
}

impl ComAmazonawsInternetmonitorInternetmonitor20210603State {
    /// Materialise every clock-owed monitor and query transition due at `now`.
    pub fn settle_all(&mut self, now: SystemTime) {
        for monitor in self.monitors.values_mut() {
            monitor.settle(now);
        }
        for query in self.queries.values_mut() {
            query.settle(now);
        }
    }

    /// The query `query_id` of `monitor_name`, or `None` when no query of that monitor
    /// carries that id.
    ///
    /// A `QueryId` is "an internally-generated identifier for a specific query" of one
    /// monitor, so a request has to name both: one lookup, so every operation of the query
    /// interface refuses an id it cannot resolve from the same place.
    pub fn query_for(&self, monitor_name: &str, query_id: &str) -> Option<&QueryRecord> {
        self.queries
            .get(query_id)
            .filter(|query| query.monitor_name == monitor_name)
    }

    /// [`Self::query_for`], for a caller that mutates what it finds.
    pub fn query_for_mut(
        &mut self,
        monitor_name: &str,
        query_id: &str,
    ) -> Option<&mut QueryRecord> {
        self.queries
            .get_mut(query_id)
            .filter(|query| query.monitor_name == monitor_name)
    }

    /// Hold `record` as a started query, keeping the map bounded by [`MAX_QUERIES`]: the
    /// queries started longest ago are evicted to make room BEFORE the insert (as
    /// [`Self::record_internet_event`] does), so the record this call stores is never the
    /// one dropped.
    pub fn record_query(&mut self, record: QueryRecord) {
        while !self.queries.contains_key(&record.query_id) && self.queries.len() >= MAX_QUERIES {
            let Some(oldest) = self
                .queries
                .values()
                .min_by_key(|query| (query.created_at, query.query_id.as_str()))
                .map(|query| query.query_id.clone())
            else {
                break;
            };
            self.queries.remove(&oldest);
        }
        self.queries.insert(record.query_id.clone(), record);
    }

    /// Forget every query of `monitor_name`, for a monitor that no longer exists: its
    /// queries are no longer reportable, and a monitor later created with the same name is
    /// a new monitor that has started none.
    pub fn forget_queries_for(&mut self, monitor_name: &str) {
        self.queries
            .retain(|_, query| query.monitor_name != monitor_name);
    }

    /// The monitor whose ARN is `arn`, for the tagging operations that identify a monitor
    /// by ARN rather than by name. One lookup, so a caller needs no second one and has one
    /// place to answer `NotFoundException` from.
    pub fn monitor_by_arn(&self, arn: &str) -> Option<&MonitorRecord> {
        self.monitors.values().find(|monitor| monitor.arn == arn)
    }

    /// [`Self::monitor_by_arn`], for a caller that mutates what it finds.
    pub fn monitor_by_arn_mut(&mut self, arn: &str) -> Option<&mut MonitorRecord> {
        self.monitors.values_mut().find(|monitor| monitor.arn == arn)
    }

    /// The monitor a `CreateMonitor` `ClientToken` already created, if that token is still
    /// held.
    pub fn create_token_target(&self, token: &str) -> Option<String> {
        self.create_client_tokens
            .get(token)
            .map(|record| record.monitor_name.clone())
    }

    /// The monitor an `UpdateMonitor` `ClientToken` already updated, if that token is
    /// still held.
    pub fn update_token_target(&self, token: &str) -> Option<String> {
        self.update_client_tokens
            .get(token)
            .map(|record| record.monitor_name.clone())
    }

    /// Remember that `token` created `monitor_name` at `now`, expiring and evicting so the
    /// map stays bounded.
    pub fn record_create_token(&mut self, token: String, monitor_name: String, now: SystemTime) {
        Self::record_token(&mut self.create_client_tokens, token, monitor_name, now);
    }

    /// Remember that `token` updated `monitor_name` at `now`, expiring and evicting so the
    /// map stays bounded.
    pub fn record_update_token(&mut self, token: String, monitor_name: String, now: SystemTime) {
        Self::record_token(&mut self.update_client_tokens, token, monitor_name, now);
    }

    /// Every health event of `monitor_name`, in `EventId` order.
    pub fn health_events_for<'a>(
        &'a self,
        monitor_name: &'a str,
    ) -> impl Iterator<Item = &'a HealthEventRecord> + 'a {
        self.health_events
            .range((monitor_name.to_string(), String::new())..)
            .take_while(move |((name, _), _)| name == monitor_name)
            .map(|(_, record)| record)
    }

    /// Store `record`, replacing any earlier record of the same event of the same monitor.
    ///
    /// Answers `false`, storing nothing, when the monitor already holds
    /// [`MAX_HEALTH_EVENTS_PER_MONITOR`] other events: the store is bounded.
    pub fn record_health_event(&mut self, record: HealthEventRecord) -> bool {
        let key = (record.monitor_name.clone(), record.event_id.clone());
        if !self.health_events.contains_key(&key)
            && self.health_events_for(&record.monitor_name).count() >= MAX_HEALTH_EVENTS_PER_MONITOR
        {
            return false;
        }
        self.health_events.insert(key, record);
        true
    }

    /// Forget every health event of `monitor_name`, for a monitor that no longer exists:
    /// its events are no longer reportable, and a monitor later created with the same name
    /// is a new monitor that has had none.
    pub fn forget_health_events_for(&mut self, monitor_name: &str) {
        self.health_events
            .retain(|(name, _), _| name != monitor_name);
    }

    /// Forget every idempotency record that names `monitor_name`, for a monitor that no
    /// longer exists and so can no longer be reported.
    pub fn forget_tokens_for(&mut self, monitor_name: &str) {
        self.create_client_tokens
            .retain(|_, record| record.monitor_name != monitor_name);
        self.update_client_tokens
            .retain(|_, record| record.monitor_name != monitor_name);
    }

    /// Drop every idempotency record the clock has already expired at `now`, then, if the
    /// map is still over [`MAX_CLIENT_TOKENS`], the oldest records until it is not.
    ///
    /// Expiring a record the retention window already ended is owed by the clock, not by
    /// this call: the record would have been gone at this instant whether or not anybody
    /// called. The size cap is the backstop that makes the map bounded even inside one
    /// retention window.
    pub fn prune_client_tokens(&mut self, now: SystemTime) {
        Self::prune(&mut self.create_client_tokens, now);
        Self::prune(&mut self.update_client_tokens, now);
    }

    /// Hold `record` as a known internet event, keeping the map bounded by
    /// [`MAX_INTERNET_EVENTS`]: the events that started longest ago are evicted to make
    /// room BEFORE the insert (as [`Self::record_token`] does), so the record this call
    /// stores is never the one dropped and what is held is the most recent view of
    /// internet health.
    ///
    /// The API models no operation that creates an internet event, so the writers are this
    /// store's own construction — which seeds the feed the service observes for itself
    /// (see [`seed_internet_events`]) — and tests. Any future writer belongs here rather
    /// than beside it, so one store stays the single source of truth for both reporting
    /// operations.
    pub fn record_internet_event(&mut self, record: InternetEventRecord) {
        // One eviction per record over the ceiling, each found as a running minimum rather
        // than by sorting the whole map.
        while !self.internet_events.contains_key(&record.event_id)
            && self.internet_events.len() >= MAX_INTERNET_EVENTS
        {
            let Some(oldest) = self
                .internet_events
                .values()
                .min_by_key(|event| event.started_at)
                .map(|event| event.event_id.clone())
            else {
                break;
            };
            self.internet_events.remove(&oldest);
        }
        self.internet_events.insert(record.event_id.clone(), record);
    }

    fn record_token(
        tokens: &mut HashMap<String, ClientTokenRecord>,
        token: String,
        monitor_name: String,
        now: SystemTime,
    ) {
        // Make room for the record that is about to exist, rather than inserting it and
        // then evicting again (which could evict the new record itself): pruning to one
        // below the cap leaves the map at [`MAX_CLIENT_TOKENS`] once the insert lands.
        Self::prune_to(tokens, now, MAX_CLIENT_TOKENS.saturating_sub(1));
        tokens.insert(
            token,
            ClientTokenRecord {
                monitor_name,
                recorded_at: now,
            },
        );
    }

    fn prune(tokens: &mut HashMap<String, ClientTokenRecord>, now: SystemTime) {
        Self::prune_to(tokens, now, MAX_CLIENT_TOKENS);
    }

    fn prune_to(tokens: &mut HashMap<String, ClientTokenRecord>, now: SystemTime, cap: usize) {
        tokens.retain(|_, record| {
            now.duration_since(record.recorded_at)
                .is_ok_and(|age| age < CLIENT_TOKEN_RETENTION)
                || record.recorded_at > now
        });
        if tokens.len() <= cap {
            return;
        }
        let mut oldest_first: Vec<(SystemTime, String)> = tokens
            .iter()
            .map(|(token, record)| (record.recorded_at, token.clone()))
            .collect();
        oldest_first.sort();
        let excess = tokens.len() - cap;
        for (_, token) in oldest_first.into_iter().take(excess) {
            tokens.remove(&token);
        }
    }
}

/// The region the request was signed for, defaulting to [`DEFAULT_REGION`] when the
/// request carries no SigV4 credential scope (an unsigned call).
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// A monitor's ARN: `arn:aws:internetmonitor:<region>:<account>:monitor/<MonitorName>`.
///
/// Its resource half is [`monitor_resource_path`], so the ARN and the messages that name
/// the same resource cannot spell it differently.
pub fn monitor_arn(region: &str, monitor_name: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &monitor_resource_path(monitor_name),
    )
}

/// An internet event's ARN:
/// `arn:aws:internetmonitor::<account>:internet-event/<EventId>`.
///
/// The region segment is EMPTY, as it is for every global AWS resource: an internet event
/// is a global observation of the public internet, shown on one outages map to every
/// customer, not a resource that lives in the region the request was signed for.
pub fn internet_event_arn(event_id: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, "", &internet_event_resource_path(event_id))
}

/// The resource path an internet event is identified by: the resource half of
/// [`internet_event_arn`]. It is an ARN segment and nothing else — no message of this
/// service states it, because the resource-key form is not part of the API.
pub fn internet_event_resource_path(event_id: &str) -> String {
    format!("internet-event/{event_id}")
}

/// A health event's ARN:
/// `arn:aws:internetmonitor:<region>:<account>:monitor/<MonitorName>/health-event/<EventId>`
/// — an event is a child of its monitor, so its ARN extends the monitor's resource path.
pub fn health_event_arn(region: &str, monitor_name: &str, event_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("monitor/{monitor_name}/health-event/{event_id}"),
    )
}

/// A stored instant as the wire timestamp the model's `Timestamp` members carry.
pub fn wire_timestamp(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    ::aws_smithy_types::DateTime::from_secs_f64(since_epoch.as_secs_f64())
}

/// A stored instant as seconds since the Unix epoch, negative before it.
///
/// The common scale on which a handler compares a stored instant with a `Timestamp` the
/// request carried (`::aws_smithy_types::DateTime::as_secs_f64`), so a time-window filter
/// needs no fallible `SystemTime` arithmetic. Every listing that bounds a stored instant
/// by a requested one (`ListHealthEvents`, `ListInternetEvents`) compares on this scale,
/// so there is one rule for all of them.
pub fn epoch_seconds(at: SystemTime) -> f64 {
    match at.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since_epoch) => since_epoch.as_secs_f64(),
        Err(before_epoch) => -before_epoch.duration().as_secs_f64(),
    }
}

/// How many bytes of entropy a minted [`mint_query_id`] carries: 48, which base64url
/// encodes as exactly [`QUERY_ID_LENGTH`] characters with no padding.
pub const QUERY_ID_ENTROPY_BYTES: usize = 48;

/// How many characters a minted `QueryId` carries.
pub const QUERY_ID_LENGTH: usize = QUERY_ID_ENTROPY_BYTES / 3 * 4;

/// The `QueryId` `StartQuery` hands back for the query it starts: "the
/// internally-generated identifier of a specific query", or `None` where the operating
/// system hands over no entropy at all.
///
/// Internet Monitor hands back a long, opaque token: [`QUERY_ID_LENGTH`] characters of
/// unpadded base64url (RFC 4648 §5, so every character is one a URI path segment carries
/// unescaped — the id travels as the `{QueryId}` `@httpLabel` of `GetQueryStatus`,
/// `GetQueryResults` and `StopQuery`). It is drawn from the operating system's own
/// entropy, so it carries no account, no clock and no sequence a caller could read a
/// query count out of or step to another caller's query — which is what the cross-monitor
/// scoping of a query rests on.
///
/// Being unguessable is what the identifier IS, so there is no second source to fall back
/// on: anything this service could derive from its own state (a counter, the clock) would
/// be the enumerable id again. An entropy source that answers nothing therefore mints
/// nothing, and the caller answers the server error its own model declares.
pub fn mint_query_id() -> Option<String> {
    let mut bytes = [0_u8; QUERY_ID_ENTROPY_BYTES];
    ::getrandom::fill(&mut bytes).ok()?;
    // This workspace's own base64url codec (`service_common`), unpadded, rather than a
    // second encoder written here.
    Some(::service_common::jwt::encode_base64url(&bytes))
}

/// The message AWS words a not-found monitor with, built from the request and the
/// caller's account: it names the account the lookup was made in and the monitor's own
/// resource path (`monitor/<MonitorName>`, the resource half of [`monitor_arn`]).
///
/// One rule for every operation whose addressed resource IS the monitor the request names
/// (`GetMonitor`, `UpdateMonitor`), so the two cannot word the same refusal differently.
pub fn monitor_not_found_message(monitor_name: &str) -> String {
    format!(
        "No resource found for account {} and resource {}",
        ::engine::emulator_account_id(),
        monitor_resource_path(monitor_name)
    )
}

/// The message this service words a request it refuses as failing input validation with —
/// a value outside a constraint the model declares, or a documented limit on what one
/// request may carry. The refusal names no member: the service states the class of the
/// failure, and the shape it carries is `BadRequestException` (HTTP 400).
pub const INVALID_REQUEST_BODY_MESSAGE: &str = "Invalid request body";

/// The message the query interface words a `QueryId` it cannot resolve for the monitor the
/// request named with, carried by the modelled `ValidationException` (HTTP 400).
pub const INVALID_QUERY_ID_MESSAGE: &str = "Invalid query ID provided";

/// The message the query interface words a `NextToken` it did not issue with, carried by
/// the modelled `ValidationException` (HTTP 400).
///
/// Fixed text, like [`INVALID_QUERY_ID_MESSAGE`]: the query interface states the class of
/// the failure — the token it was handed is not one of its own — and interpolates neither
/// the token, nor a member name, nor anything from state. One rule for every token the
/// query interface issues, so a page token and a query id it cannot resolve are refused in
/// the same voice.
pub const INVALID_NEXT_TOKEN_MESSAGE: &str = "Invalid next-token provided";

/// The message this service words a request whose time window selects no instant with,
/// carried by the modelled `ValidationException` (HTTP 400). The text is fixed: it states
/// the class of the failure and names neither bound, nor a member, nor any value from the
/// request.
pub const INVALID_TIME_WINDOW_MESSAGE: &str = "Invalid time window specified";

/// The message this service words a monitor name whose characters fall outside the set the
/// model's monitor-name pattern declares with, carried by the modelled `ValidationException`
/// (HTTP 400).
///
/// Fixed text, like [`INVALID_TIME_WINDOW_MESSAGE`]: it states the class of the failure —
/// the name carries a character a monitor's name cannot — and interpolates neither the
/// rejected name, nor the pattern, nor a member name. Where it applies is
/// [`crate::service::addressed_monitor`].
pub const INVALID_MONITOR_NAME_MESSAGE: &str = "Monitor name contains invalid characters";

/// The message this service words a health event's id whose characters fall outside the set
/// the model's `HealthEventName` pattern declares with, carried by the modelled
/// `ValidationException` (HTTP 400).
///
/// Fixed text, like [`INVALID_MONITOR_NAME_MESSAGE`]: it states the class of the failure —
/// the id carries a character a health event's id cannot — and interpolates neither the
/// rejected id, nor the pattern, nor a member name. Where it applies is
/// [`crate::service::addressed_health_event`].
pub const INVALID_HEALTH_EVENT_ID_MESSAGE: &str = "Health event ID contains invalid characters";

/// The message this service words an internet event's id whose characters fall outside the
/// set the model's `InternetEventId` pattern declares with, carried by the modelled
/// `ValidationException` (HTTP 400).
///
/// Fixed text, like [`INVALID_MONITOR_NAME_MESSAGE`], and lower-cased as Internet Monitor
/// words this one: it states the class of the failure — the id carries a character an event
/// id cannot — and interpolates neither the rejected id, nor the pattern, nor a member
/// name. Where it applies is [`crate::service::addressed_internet_event`].
pub const INVALID_INTERNET_EVENT_ID_MESSAGE: &str = "invalid internet event id";

/// The message `ListInternetEvents` words a page size outside the range its own page-size
/// member publishes with, carried by the modelled `ValidationException` (HTTP 400).
///
/// Fixed text, like [`INVALID_TIME_WINDOW_MESSAGE`]: it states the class of the failure and
/// interpolates neither the rejected size nor either bound. Where it applies is
/// [`crate::service::enforced_bounds`].
pub const INVALID_MAX_RESULTS_MESSAGE: &str = "Invalid max results";

/// The name a refusal of a page size states that page size by.
///
/// NOT the member the model binds it to (`MaxResults`): the listings that state the bound
/// they will not serve a page beyond name the page size itself, which is the name AWS words
/// those two refusals with.
pub const PAGE_SIZE_MEMBER: &str = "PageSize";

/// The message a listing words a page size ABOVE the maximum its page-size member publishes
/// with, carried by the modelled `ValidationException` (HTTP 400): fixed text apart from the
/// bound, which is the modelled maximum of that member rather than anything the request
/// carried.
///
/// One rule for every listing whose page size targets the model's `MaxResults` shape
/// (`ListMonitors` and `ListHealthEvents`, whose `MaxResults` members both target it —
/// `smithy_query(query="shape",shape="MaxResults")`, `@range` 1..25), so the two cannot word
/// the same refusal differently. Where it applies is [`crate::service::enforced_bounds`].
pub fn page_size_above_maximum_message(maximum: i64) -> String {
    format!("{PAGE_SIZE_MEMBER} must be less than or equal to {maximum}")
}

/// The message those same listings word a page size BELOW the minimum their page-size member
/// publishes with: the counterpart of [`page_size_above_maximum_message`], stating the floor
/// STRICTLY — a page size has to be greater than the largest value the member does not admit,
/// which is the value just below its published minimum.
pub fn page_size_below_minimum_message(minimum: i64) -> String {
    format!(
        "{PAGE_SIZE_MEMBER} must be greater than {}",
        minimum.saturating_sub(1)
    )
}

/// The least a percentage of a monitor's health-event configuration may be: the minimum
/// `Percentage` publishes (`smithy_query(query="shape",shape="Percentage")` — `double`,
/// `@range` 0..100, `@default` 0), which is also every such member's modelled default.
pub const PERCENTAGE_MIN: f64 = 0.0;

/// The maximum `Percentage` publishes (see [`PERCENTAGE_MIN`]), and the first value a
/// health-event percentage is refused at: Internet Monitor stores such a percentage below
/// the whole 100%, so the accepted interval is [`PERCENTAGE_MIN`] up to but NOT including
/// this bound. Both bounds are what a refusal states ([`percentage_out_of_range_message`]).
pub const PERCENTAGE_MAX: f64 = 100.0;

/// How a refusal closes the interval of a SCORE threshold — the health-event thresholds of
/// a monitor's configuration — stating a maximum the member's values stop below.
pub const PERCENTAGE_MAX_EXCLUDED: char = ')';

/// How a refusal closes the interval of the traffic share a local health event needs
/// (`MinTrafficImpact`), stating the maximum as one of that member's own values. The bound
/// enforced is the same ([`stored_percentage`]); only the interval this service states for
/// the member differs, as Internet Monitor words each of them.
pub const PERCENTAGE_MAX_INCLUDED: char = ']';

/// Whether `value` is a health-event percentage this service stores: at least
/// [`PERCENTAGE_MIN`] and below [`PERCENTAGE_MAX`].
///
/// One rule for every percentage of a monitor's health-event configuration — the two
/// thresholds `HealthEventsConfig` carries and the two members of each
/// `LocalHealthEventsConfig` under it — so no two of them are bounded differently.
pub fn stored_percentage(value: f64) -> bool {
    (PERCENTAGE_MIN..PERCENTAGE_MAX).contains(&value)
}

/// Whether `value` is inside the range `Percentage` PUBLISHES, both bounds included.
///
/// That range is what the framework's own boundary walk measures a percentage against, and
/// it refuses a value outside it as the input-validation failure this service words with
/// [`INVALID_REQUEST_BODY_MESSAGE`]. So a value has to be inside the published range before
/// this service's own, narrower bound ([`stored_percentage`]) is the one that refuses it —
/// which is the only class [`percentage_out_of_range_message`] states.
pub fn modelled_percentage(value: f64) -> bool {
    (PERCENTAGE_MIN..=PERCENTAGE_MAX).contains(&value)
}

/// The message this service words a health-event percentage it will not store with, carried
/// by the modelled `ValidationException` (HTTP 400): the member `member_path` names, the
/// interval that member's values lie in, and the value the request carried.
///
/// The fixed text is the frame around them; the member path comes from the request's own
/// configuration (the member under `HealthEventsConfig` that carried the value, and the
/// local configuration it sits in), the bounds are the published ones, `closing` is how the
/// interval of that member ends ([`PERCENTAGE_MAX_EXCLUDED`], [`PERCENTAGE_MAX_INCLUDED`]),
/// and the value is rendered to six fractional digits as this service renders a rejected
/// percentage.
pub fn percentage_out_of_range_message(member_path: &str, closing: char, value: f64) -> String {
    format!(
        "{member_path} not within expected range [{PERCENTAGE_MIN:?}; {PERCENTAGE_MAX:?}{closing}: \
         {value:.6}"
    )
}

/// The sentence refusing the first health-event percentage `config` carries that this
/// service will not store, or `None` when every percentage it carries is one this service
/// stores.
///
/// ONE walk of the configuration for every operation whose body carries one
/// (`CreateMonitor`, `UpdateMonitor`), so the two cannot measure the same member
/// differently. The configuration's own thresholds are measured before those of the local
/// configurations under it, in the order the model declares them, so a request carrying
/// several such values is refused on the first of them
/// (`smithy_query(query="shape",shape="HealthEventsConfig,LocalHealthEventsConfig")`).
///
/// A value the PUBLISHED range does not admit never reaches here: the framework's boundary
/// walk refuses it ahead of the handler as the input-validation failure this service words
/// with [`INVALID_REQUEST_BODY_MESSAGE`], so what is left to measure is the narrower bound
/// this service stores by ([`stored_percentage`]).
///
/// It is judged INSIDE the handler, after the operation has resolved the resource its
/// request addresses: the resource a request is addressed to is resolved before the VALUE of
/// any body member is judged, so a request naming a monitor this endpoint holds no record of
/// is answered as that absence whatever its body carries.
pub fn health_events_percentage_violation(
    config: &crate::ops::types::HealthEventsConfig,
) -> Option<String> {
    let refused = |value: f64| modelled_percentage(value) && !stored_percentage(value);
    // A threshold the configuration does not carry has no value to measure: the member is
    // unset, which is not a percentage this walk judges.
    let thresholds: [(&str, Option<f64>, char); 2] = [
        (
            "AvailabilityScoreThreshold",
            config.availability_score_threshold,
            PERCENTAGE_MAX_EXCLUDED,
        ),
        (
            "PerformanceScoreThreshold",
            config.performance_score_threshold,
            PERCENTAGE_MAX_EXCLUDED,
        ),
    ];
    for (member, carried, closing) in thresholds {
        if let Some(value) = carried.filter(|value| refused(*value)) {
            return Some(percentage_out_of_range_message(member, closing, value));
        }
    }
    let locals: [(&str, Option<&crate::ops::types::LocalHealthEventsConfig>); 2] = [
        (
            "AvailabilityLocalHealthEventsConfig",
            config.availability_local_health_events_config.as_ref(),
        ),
        (
            "PerformanceLocalHealthEventsConfig",
            config.performance_local_health_events_config.as_ref(),
        ),
    ];
    for (name, carried) in locals {
        let Some(carried) = carried else {
            continue;
        };
        let members: [(&str, f64, char); 2] = [
            (
                "HealthScoreThreshold",
                carried.health_score_threshold,
                PERCENTAGE_MAX_EXCLUDED,
            ),
            (
                "MinTrafficImpact",
                carried.min_traffic_impact,
                PERCENTAGE_MAX_INCLUDED,
            ),
        ];
        for (member, value, closing) in members {
            if refused(value) {
                return Some(percentage_out_of_range_message(
                    &format!("{name}.{member}"),
                    closing,
                    value,
                ));
            }
        }
    }
    None
}

/// Refuse a time window whose start instant lies after its end instant, which selects no
/// instant at all.
///
/// One rule — and so one wording, [`INVALID_TIME_WINDOW_MESSAGE`] — for every operation
/// that bounds the data it answers by a window the request carries (`ListInternetEvents`,
/// `ListHealthEvents` and `StartQuery`), so none of them can word the same refusal
/// differently. Both bounds are optional where the model makes them so: a window with only
/// one bound, or with neither, holds instants and is not refused; `StartQuery` requires
/// both and so always passes two. The caller lifts the returned exception into its own
/// operation's error channel, the only part that differs between them.
pub fn ordered_time_window(start: Option<f64>, end: Option<f64>) -> Result<(), ValidationException> {
    match (start, end) {
        (Some(start), Some(end)) if start > end => Err(ValidationException {
            message: Some(INVALID_TIME_WINDOW_MESSAGE.to_string()),
        }),
        _ => Ok(()),
    }
}

/// The message this service words a resource id the request named but this account does
/// not hold with, carried by the modelled `ValidationException` (HTTP 400): it states the
/// resource PATH the request named, which is what identifies the resource inside the
/// account (`health-event/<MonitorName>/<EventId>` for a health event,
/// `monitor/<MonitorName>` for a monitor).
///
/// One rule for every operation whose addressed resource is a child of the monitor the
/// request reaches it through, so they cannot word the same refusal differently. An
/// INTERNET event is not such a resource — it belongs to no account and is reached through
/// no monitor — so a lookup that misses one is the not-found condition
/// [`internet_event_not_found_message`] words, not this one.
pub fn invalid_resource_id_message(resource_path: &str) -> String {
    format!("resourceID is invalid: {resource_path}")
}

/// The message a read of ONE internet event the feed does not hold is refused with,
/// carried by the modelled `ResourceNotFoundException` (HTTP 404): fixed text naming the
/// member the request addressed the event by, plus the `EventId` the request carried
/// verbatim.
///
/// An internet event is a global observation of the public internet, not a resource an
/// account holds, so a well-formed `EventId` (`InternetEventId`, `@pattern`
/// `^[a-zA-Z0-9-]+$`) the feed holds no event for names nothing rather than being
/// malformed: the lookup MISSES, which is the not-found condition this service's 404
/// shape reports, and the id can become resolvable as the feed moves on.
pub fn internet_event_not_found_message(event_id: &str) -> String {
    format!("No item found for eventId={event_id}")
}

/// The message the tag plane words an ARN that resolves to no resource of this service
/// with, carried by the modelled `NotFoundException` (HTTP 404).
///
/// Fixed text, like [`INVALID_REQUEST_BODY_MESSAGE`]: the tag plane states the class of
/// the failure — the resource the ARN names is not there — and interpolates neither the
/// ARN, nor the monitor's name, nor anything else from the request or from state. One rule
/// for every tagging operation (`ListTagsForResource`, `TagResource`, `UntagResource`), so
/// none of them can word the same refusal differently.
pub const TAGGED_RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// The resource path a monitor is identified by inside an account: the resource half of
/// [`monitor_arn`], and what [`monitor_not_found_message`] and
/// [`invalid_resource_id_message`] both name it with.
pub fn monitor_resource_path(monitor_name: &str) -> String {
    format!("monitor/{monitor_name}")
}

/// The value of an enum-valued filter a request carried, refused with this service's
/// `ValidationException` when it names no member of `allowed`.
///
/// One rule for every listing that filters on an enum member — `ListMonitors`'
/// `MonitorStatus`, `ListHealthEvents`' `EventStatus`, `ListInternetEvents`'
/// `EventStatus` and `EventType` — because the model types several of them as a plain
/// `String`, which the boundary validator cannot constrain. The caller lifts the returned
/// exception into its own operation's error channel, the only part that differs between
/// them. The message is built from the request: the member it rejected and the members it
/// allows.
pub fn enum_filter<'a>(
    member: &str,
    value: Option<&'a str>,
    allowed: &[&str],
) -> Result<Option<&'a str>, ValidationException> {
    match value {
        Some(filter) if !allowed.contains(&filter) => Err(ValidationException {
            message: Some(format!(
                "{member} {filter} is not one of: {}.",
                allowed.join(", ")
            )),
        }),
        other => Ok(other),
    }
}

/// A listing's `NextToken`: the opaque form of "resume after this key" — the
/// `MonitorName` a `ListMonitors` page ended on, the `EventId` a `ListHealthEvents` or
/// `ListInternetEvents` page ended on. Each pages over a `BTreeMap`, so one key is one
/// resume point.
///
/// Hex (the `hex` crate) rather than a hand-rolled scheme, and opaque to the caller by
/// construction: the only contract is that [`decode_page_token`] round-trips it.
pub fn encode_page_token(after_key: &str) -> String {
    ::hex::encode(after_key.as_bytes())
}

/// The key a `NextToken` resumes after, or `None` when the token was not produced by
/// [`encode_page_token`].
pub fn decode_page_token(token: &str) -> Option<String> {
    String::from_utf8(::hex::decode(token).ok()?).ok()
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsInternetmonitorInternetmonitor20210603State>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsInternetmonitorInternetmonitor20210603State>)
}

#[cfg(test)]
mod health_event_percentages {
    use super::*;
    use crate::ops::types::{HealthEventsConfig, LocalHealthEventsConfig};

    /// Where in the configuration one row puts the percentage under test.
    #[derive(Clone, Copy, Debug)]
    enum Carrier {
        AvailabilityScoreThreshold,
        PerformanceScoreThreshold,
        AvailabilityLocalHealthScore,
        AvailabilityLocalMinTrafficImpact,
        PerformanceLocalHealthScore,
        PerformanceLocalMinTrafficImpact,
    }

    impl Carrier {
        /// The member path a refusal names for this carrier.
        fn path(self) -> &'static str {
            match self {
                Self::AvailabilityScoreThreshold => "AvailabilityScoreThreshold",
                Self::PerformanceScoreThreshold => "PerformanceScoreThreshold",
                Self::AvailabilityLocalHealthScore => {
                    "AvailabilityLocalHealthEventsConfig.HealthScoreThreshold"
                }
                Self::AvailabilityLocalMinTrafficImpact => {
                    "AvailabilityLocalHealthEventsConfig.MinTrafficImpact"
                }
                Self::PerformanceLocalHealthScore => {
                    "PerformanceLocalHealthEventsConfig.HealthScoreThreshold"
                }
                Self::PerformanceLocalMinTrafficImpact => {
                    "PerformanceLocalHealthEventsConfig.MinTrafficImpact"
                }
            }
        }

        /// How a refusal closes this member's interval: a health SCORE stops below the whole
        /// 100%, and the share of traffic a local event needs is stated as reaching it.
        fn closing(self) -> char {
            match self {
                Self::AvailabilityLocalMinTrafficImpact | Self::PerformanceLocalMinTrafficImpact => {
                    PERCENTAGE_MAX_INCLUDED
                }
                _ => PERCENTAGE_MAX_EXCLUDED,
            }
        }

        /// A configuration carrying `value` under this carrier and nothing else.
        fn config(self, value: f64) -> HealthEventsConfig {
            let local = |score: f64, impact: f64| LocalHealthEventsConfig {
                status: None,
                health_score_threshold: score,
                min_traffic_impact: impact,
            };
            let mut config = HealthEventsConfig::default();
            match self {
                Self::AvailabilityScoreThreshold => {
                    config.availability_score_threshold = Some(value);
                }
                Self::PerformanceScoreThreshold => {
                    config.performance_score_threshold = Some(value);
                }
                Self::AvailabilityLocalHealthScore => {
                    config.availability_local_health_events_config = Some(local(value, 0.0));
                }
                Self::AvailabilityLocalMinTrafficImpact => {
                    config.availability_local_health_events_config = Some(local(0.0, value));
                }
                Self::PerformanceLocalHealthScore => {
                    config.performance_local_health_events_config = Some(local(value, 0.0));
                }
                Self::PerformanceLocalMinTrafficImpact => {
                    config.performance_local_health_events_config = Some(local(0.0, value));
                }
            }
            config
        }
    }

    /// Every member of the configuration that carries a percentage, including the ones no
    /// recorded request names
    /// (`smithy_query(query="shape",shape="HealthEventsConfig,LocalHealthEventsConfig")`).
    const EVERY_CARRIER: [Carrier; 6] = [
        Carrier::AvailabilityScoreThreshold,
        Carrier::PerformanceScoreThreshold,
        Carrier::AvailabilityLocalHealthScore,
        Carrier::AvailabilityLocalMinTrafficImpact,
        Carrier::PerformanceLocalHealthScore,
        Carrier::PerformanceLocalMinTrafficImpact,
    ];

    /// RULE: one walk refuses a health-event percentage exactly when the range the model
    /// publishes admits it and this service will not store it, whichever member carries it,
    /// and the sentence names that member's path, the interval its values lie in and the
    /// rejected value.
    ///
    /// The rows span both bounds of the published range, values inside it, the first value
    /// this service will not store and values outside the published range (which the
    /// framework's own walk refuses ahead of the handler, so this walk states nothing about
    /// them).
    #[test]
    fn every_health_event_percentage_is_measured_against_the_same_bounds() {
        // (the value, whether this walk refuses it)
        let values = [
            (PERCENTAGE_MIN, false),
            (0.5_f64, false),
            (50.0, false),
            (99.999, false),
            (PERCENTAGE_MAX, true),
            (100.5, false),
            (1000.0, false),
            (-0.5, false),
            (-100.0, false),
        ];

        for carrier in EVERY_CARRIER {
            for (value, refused) in values {
                let case = format!("{}={value}", carrier.path());
                let actual = health_events_percentage_violation(&carrier.config(value));
                assert_eq!(
                    actual.is_some(),
                    refused,
                    "case {case:?}: expected refused={refused}, got {actual:?}"
                );
                if let Some(sentence) = actual {
                    let expected = percentage_out_of_range_message(
                        carrier.path(),
                        carrier.closing(),
                        value,
                    );
                    assert_eq!(
                        sentence, expected,
                        "case {case:?}: expected {expected:?}, got {sentence:?}"
                    );
                }
            }
        }
    }

    /// RULE: a configuration whose every percentage is one this service stores is not
    /// refused, and one carrying several it will not store is refused on the FIRST of them,
    /// in the order the model declares the members.
    #[test]
    fn a_stored_configuration_passes_and_the_first_refused_member_answers() {
        let nothing = health_events_percentage_violation(&HealthEventsConfig::default());
        assert!(
            nothing.is_none(),
            "case \"a configuration carrying no percentage at all\": expected no refusal, got \
             {nothing:?}"
        );

        let mut both = Carrier::AvailabilityScoreThreshold.config(PERCENTAGE_MAX);
        both.performance_score_threshold = Some(PERCENTAGE_MAX);
        both.performance_local_health_events_config = Some(LocalHealthEventsConfig {
            status: None,
            health_score_threshold: PERCENTAGE_MAX,
            min_traffic_impact: PERCENTAGE_MAX,
        });
        let first = health_events_percentage_violation(&both);
        assert_eq!(
            first.as_deref(),
            Some(
                percentage_out_of_range_message(
                    Carrier::AvailabilityScoreThreshold.path(),
                    PERCENTAGE_MAX_EXCLUDED,
                    PERCENTAGE_MAX,
                )
                .as_str()
            ),
            "case \"several refused members\": expected the first the model declares, got \
             {first:?}"
        );
    }
}
