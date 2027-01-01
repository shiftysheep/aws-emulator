// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events this service publishes as a FHIR data store and a FHIR
//! import/export job MOVE through their lifecycles.
//!
//! # The rule this module implements
//!
//! AWS HealthLake is an event SOURCE, not only a control plane a client polls: every
//! lifecycle status a data store enters, and every status a FHIR import or export job
//! enters, is published onto the account's default event bus ([`DEFAULT_EVENT_BUS`])
//! under the `source` this service owns ([`EVENT_SOURCE`]) and a `detail-type` naming
//! the resource and the status it entered ([`datastore_detail_type`],
//! [`JobKind::detail_type`]), carrying that resource's own identifiers — and, for a job,
//! the Amazon S3 location its own kind of job is defined by — in the event's `detail`. A rule on that bus whose `EventPattern` matches then delivers the event to
//! that rule's targets, which is how a client observes a data store becoming usable, or
//! a job finishing, without calling this service again. Accepting such a call and
//! publishing nothing is the one thing that must not happen: it leaves a client waiting
//! forever, and makes a negative assertion ("no failure event") indistinguishable from
//! "no events at all".
//!
//! The `detail-type` is DERIVED from the status rather than listed per operation: it is
//! the resource's noun followed by the modelled status value in title case, so a status
//! the model declares cannot be published under a name nobody wrote for it.
//!
//! # How a transition becomes an event
//!
//! Nothing here decides WHEN a record moves: the clock does, and the ONE place that
//! materialises each transition queues the event for it
//! ([`ComAmazonawsHealthlakeHealthlakeState::settle_lifecycle`],
//! [`ComAmazonawsHealthlakeHealthlakeState::settle_export_jobs`],
//! [`ComAmazonawsHealthlakeHealthlakeState::settle_import_jobs`]), so a transition is
//! queued exactly once however it was materialised. The operation that MINTS a record,
//! or that puts one into a transient status, queues the event for the status its own
//! answer reports. The queue is bounded ([`MAX_PENDING_EVENTS`], oldest dropped first).
//!
//! A queued event is published with NO store lock held ([`publish_pending_events`]):
//! EventBridge is reached the way every emulated service reaches another, through the
//! framework's in-process callback (`service_common::eventbridge_client`), so this crate
//! names no other service's crate. Publication is BEST EFFORT — an emulator with no
//! EventBridge mounted has nowhere to publish — so a failure is logged and the
//! operation's own answer stands.
//!
//! WHICH call publishes: the operation that changed the record publishes what that
//! change queued, and [`drive_event_clock`] — one in-process pump per store — waits for
//! the instants the clock already owes, materialises what is then due and publishes it,
//! so a client watching through EventBridge alone still sees every move without making
//! another call.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ::smithy_server_runtime::EmbeddedEmulator;

use super::{Datastore, DatastoreStatus, ExportJob, ImportJob, JobStatus};

/// The `source` of every event AWS HealthLake publishes.
///
/// EventBridge names the publishing service in an event's `source` as `aws.<service>`,
/// and this service's namespace is the one its ARNs carry (`healthlake`).
pub const EVENT_SOURCE: &str = "aws.healthlake";

/// The event bus this service publishes onto.
///
/// The events an AWS service generates go to the account's default event bus, which is
/// the bus a rule carrying no `EventBusName` is created on.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// The noun a data store's lifecycle events are published under.
const DATASTORE_EVENT_NOUN: &str = "Data Store";

/// How many events the queue holds at once.
///
/// This module's OWN ceiling, not an AWS quota: the queue lives in memory and every
/// transition of every record appends to it, so without a bound a caller creating
/// without end could grow it without end. The oldest event is dropped first, so the
/// transitions the live records just made are the ones that survive. It is far above
/// what a realistic burst produces — a data store contributes four events over its whole
/// life and a job two — at the ceilings this store already holds
/// ([`super::MAX_DATASTORES`], [`super::MAX_EXPORT_JOBS`], [`super::MAX_IMPORT_JOBS`]).
pub const MAX_PENDING_EVENTS: usize = 2_000;

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its `PutEventsRequestEntryList` is
/// `@length(min: 1, max: 10)`, so a drain holding more events than that is published in
/// several requests rather than one the service would refuse.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// How many events ONE drain publishes.
///
/// The queue itself is bounded ([`MAX_PENDING_EVENTS`]), but one call draining all of it
/// would fan out to a rule's targets that many times: this caps one drain, and
/// [`publish_pending_events`] repeats a drain until the queue is empty, so nothing waits
/// for a later call.
const MAX_PUBLISHED_PER_DRAIN: usize = 50;

/// The shortest one wake-up of the clock pump waits.
///
/// A due instant already in the past is materialised on the NEXT wake-up rather than at
/// this one's instant, so the pump always hands the runtime back and a wake-up that
/// materialises nothing cannot turn the loop into a spin.
const MIN_PUMP_WAIT: Duration = Duration::from_millis(5);

/// The longest one wake-up of the clock pump waits before it looks at the store again.
///
/// Every transition this service owes falls due well inside this span
/// ([`super::LIFECYCLE_TRANSITION`], [`super::EXPORT_JOB_RUN`],
/// [`super::IMPORT_JOB_RUN`]), so a wait never reaches it; it is a backstop, so a due
/// instant far in the future cannot park the pump indefinitely.
const MAX_PUMP_WAIT: Duration = Duration::from_secs(5);

/// How many wake-ups one pump makes before it stands down.
///
/// A backstop, not a budget: the transitions the store owes are already finite (each
/// record makes at most a handful, and the store is capped), and every wake-up either
/// materialises a transition or clears the due instant that woke it. The cap guarantees
/// termination, and the next mutating call starts a fresh pump.
const MAX_PUMP_WAKE_UPS: usize = 10_000;

/// Which of this service's two job resources an event is about.
///
/// The two are published under different nouns and nothing else, so the noun is the
/// whole difference and the `detail-type` is derived from it and the status together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Export,
    Import,
}

impl JobKind {
    /// The noun this job resource's events are published under.
    fn noun(self) -> &'static str {
        match self {
            Self::Export => "Export Job",
            Self::Import => "Import Job",
        }
    }

    /// The `detail-type` a job of this kind entering `status` is published under — the
    /// value a rule's `EventPattern` matches on.
    #[must_use]
    pub fn detail_type(self, status: JobStatus) -> String {
        format!("{} {}", self.noun(), title_case(status.as_wire()))
    }
}

/// The `detail-type` a data store entering `status` is published under.
#[must_use]
pub fn datastore_detail_type(status: DatastoreStatus) -> String {
    format!("{DATASTORE_EVENT_NOUN} {}", title_case(status.as_wire()))
}

/// A modelled enum value (`SCREAMING_SNAKE_CASE`) as the title-cased words an event's
/// `detail-type` spells it with: `ACTIVE` -> `Active`, `COMPLETED_WITH_ERRORS` ->
/// `Completed With Errors`.
fn title_case(wire: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for word in wire.split('_').filter(|word| !word.is_empty()) {
        let mut characters = word.chars();
        let mut titled = String::new();
        if let Some(first) = characters.next() {
            titled.extend(first.to_uppercase());
            titled.extend(characters.flat_map(char::to_lowercase));
        }
        words.push(titled);
    }
    words.join(" ")
}

/// One event waiting to be published: WHICH resource, WHICH transition, WHEN it
/// happened, and the Region it happened in.
///
/// Self-contained on purpose — everything the event carries is taken when the transition
/// is queued, so a drain does not depend on the record still being held.
#[derive(Debug, Clone)]
pub struct ServiceEvent {
    /// The `detail-type` this transition is published under.
    pub detail_type: String,
    /// The ARN of the resource the event is about, which the envelope carries in
    /// `resources`. A FHIR job carries no ARN of its own, so a job's event names the
    /// data store it belongs to.
    pub resource_arn: String,
    /// The event's `detail`: the identifiers of the resource that moved.
    pub detail: ::serde_json::Value,
    /// WHEN the transition happened — the instant the clock made it due, not the instant
    /// it was materialised or published.
    pub at: SystemTime,
    /// The Region the resource lives in, read off its own ARN: an event is published in
    /// the Region of the resource it is about.
    pub region: String,
}

impl Datastore {
    /// The event reporting that this data store has entered the status it now holds.
    ///
    /// The `detail` names the data store by the IDENTIFYING members
    /// `DatastoreProperties` reports — its id, its ARN, the name the create gave it, the
    /// status it entered, the FHIR release version it speaks and the endpoint it serves
    /// — each read off the stored record the read paths answer from, so the event and a
    /// `DescribeFHIRDatastore` of the same instant cannot disagree. `DatastoreName` is
    /// optional on the record, so an unnamed data store states no `datastoreName`
    /// rather than an empty one.
    #[must_use]
    pub fn lifecycle_event(&self, at: SystemTime) -> ServiceEvent {
        let mut detail = ::serde_json::Map::new();
        detail.insert("datastoreId".to_string(), self.id.clone().into());
        detail.insert("datastoreArn".to_string(), self.arn.clone().into());
        if let Some(name) = &self.name {
            detail.insert("datastoreName".to_string(), name.clone().into());
        }
        detail.insert(
            "datastoreStatus".to_string(),
            self.status.as_wire().into(),
        );
        detail.insert(
            "datastoreTypeVersion".to_string(),
            self.type_version.clone().into(),
        );
        detail.insert(
            "datastoreEndpoint".to_string(),
            self.endpoint.clone().into(),
        );
        ServiceEvent {
            detail_type: datastore_detail_type(self.status),
            resource_arn: self.arn.clone(),
            detail: ::serde_json::Value::Object(detail),
            at,
            region: arn_region(&self.arn),
        }
    }
}

impl ExportJob {
    /// The event reporting that this export job has entered the status it now holds,
    /// naming the job and the output location it writes to.
    ///
    /// `datastore_arn` is the ARN of the data store the job exports from: a FHIR job has
    /// no ARN of its own, so that is the resource the event names.
    #[must_use]
    pub fn state_change_event(&self, datastore_arn: &str, at: SystemTime) -> ServiceEvent {
        let mut detail = job_detail(
            &self.id,
            self.name.as_deref(),
            self.status,
            &self.datastore_id,
            self.message.as_deref(),
        );
        detail.insert(
            "outputDataConfig".to_string(),
            output_location_json(&self.output_data_config),
        );
        ServiceEvent {
            detail_type: JobKind::Export.detail_type(self.status),
            resource_arn: datastore_arn.to_string(),
            detail: ::serde_json::Value::Object(detail),
            at,
            region: arn_region(datastore_arn),
        }
    }
}

impl ImportJob {
    /// The event reporting that this import job has entered the status it now holds,
    /// naming the job and the location it reads from.
    #[must_use]
    pub fn state_change_event(&self, datastore_arn: &str, at: SystemTime) -> ServiceEvent {
        let mut detail = job_detail(
            &self.id,
            self.name.as_deref(),
            self.status,
            &self.datastore_id,
            self.message.as_deref(),
        );
        detail.insert(
            "inputDataConfig".to_string(),
            input_location_json(&self.input_data_config),
        );
        ServiceEvent {
            detail_type: JobKind::Import.detail_type(self.status),
            resource_arn: datastore_arn.to_string(),
            detail: ::serde_json::Value::Object(detail),
            at,
            region: arn_region(datastore_arn),
        }
    }
}

/// The members every FHIR job event's `detail` carries, whichever kind of job it is
/// about: the job's own identifier, the name the request gave it, the status it entered,
/// the data store it belongs to and whatever that status came with to say.
///
/// An absent optional member stays absent rather than being written as an empty value.
fn job_detail(
    job_id: &str,
    job_name: Option<&str>,
    status: JobStatus,
    datastore_id: &str,
    message: Option<&str>,
) -> ::serde_json::Map<String, ::serde_json::Value> {
    let mut detail = ::serde_json::Map::new();
    detail.insert("jobId".to_string(), job_id.into());
    if let Some(name) = job_name {
        detail.insert("jobName".to_string(), name.into());
    }
    detail.insert("jobStatus".to_string(), status.as_wire().into());
    detail.insert("datastoreId".to_string(), datastore_id.into());
    if let Some(message) = message {
        detail.insert("message".to_string(), message.into());
    }
    detail
}

/// The LOCATION an `OutputDataConfig` names, as the event's `detail` spells it: the
/// `s3Uri` itself rather than the modelled union's wrapper member.
///
/// What the event is for is the place the job wrote, so the location is stated
/// directly; the encryption key the configuration also carries is not a location and is
/// not restated here.
fn output_location_json(configuration: &super::OutputDataConfig) -> ::serde_json::Value {
    match configuration {
        super::OutputDataConfig::S3Configuration(s3) => {
            ::serde_json::json!({ "s3Uri": s3.s3_uri })
        }
    }
}

/// The LOCATION an `InputDataConfig` names, spelled the way the modelled union spells it
/// on the wire — one member, `s3Uri` — so the place a job read is named in the event the
/// way the job's own `Describe` names it.
fn input_location_json(configuration: &super::InputDataConfig) -> ::serde_json::Value {
    match configuration {
        super::InputDataConfig::S3Uri(uri) => ::serde_json::json!({ "s3Uri": uri }),
    }
}

/// The Region segment of `arn`, or this service's default Region when the value does not
/// parse as one.
fn arn_region(arn: &str) -> String {
    ::service_common::arn::parse(arn)
        .map(|parsed| parsed.region.to_string())
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| super::DEFAULT_REGION.to_string())
}

/// `at` as the epoch milliseconds an event's `time` carries.
fn epoch_millis(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or_default()
}

impl super::ComAmazonawsHealthlakeHealthlakeState {
    /// Queue `event` for publication, dropping the oldest when the queue is full.
    pub fn queue_service_event(&mut self, event: ServiceEvent) {
        self.pending_events.push_back(event);
        while self.pending_events.len() > MAX_PENDING_EVENTS {
            self.pending_events.pop_front();
        }
    }

    /// Queue the lifecycle event for the status the data store `datastore_id` holds
    /// NOW, stamped `at`.
    ///
    /// The one entry point the operations that PUT a data store into a status use, so
    /// none of them has to reach into the record to build an event.
    pub fn queue_datastore_event(&mut self, datastore_id: &str, at: SystemTime) {
        let Some(event) = self
            .datastores
            .get(datastore_id)
            .map(|datastore| datastore.lifecycle_event(at))
        else {
            return;
        };
        self.queue_service_event(event);
    }

    /// Queue the state-change event for the status the export job `job_id` holds NOW,
    /// stamped `at`.
    pub fn queue_export_job_event(&mut self, job_id: &str, at: SystemTime) {
        let Some(event) = self.export_jobs.get(job_id).and_then(|job| {
            self.datastores
                .get(&job.datastore_id)
                .map(|datastore| job.state_change_event(&datastore.arn, at))
        }) else {
            return;
        };
        self.queue_service_event(event);
    }

    /// Queue the state-change event for the status the import job `job_id` holds NOW,
    /// stamped `at`.
    pub fn queue_import_job_event(&mut self, job_id: &str, at: SystemTime) {
        let Some(event) = self.import_jobs.get(job_id).and_then(|job| {
            self.datastores
                .get(&job.datastore_id)
                .map(|datastore| job.state_change_event(&datastore.arn, at))
        }) else {
            return;
        };
        self.queue_service_event(event);
    }

    /// Take at most `limit` queued events out, oldest first.
    ///
    /// The events are MOVED out in one critical section, so two drains cannot publish
    /// the same event twice.
    pub fn take_service_events(&mut self, limit: usize) -> Vec<ServiceEvent> {
        let taken = limit.min(self.pending_events.len());
        self.pending_events.drain(..taken).collect()
    }

    /// The earliest instant at which this store owes ANY transition that publishes an
    /// event — a data store's lifecycle step, or a FHIR job's — or `None` when it owes
    /// none.
    ///
    /// The walks are bounded by the ceilings on the three record kinds
    /// ([`super::MAX_DATASTORES`], [`super::MAX_EXPORT_JOBS`],
    /// [`super::MAX_IMPORT_JOBS`]), so this costs the same whatever a caller does.
    pub fn next_event_due_at(&self) -> Option<Instant> {
        [
            self.datastores
                .values()
                .filter_map(|datastore| datastore.pending.map(|(due, _)| due))
                .min(),
            self.export_jobs
                .values()
                .filter_map(|job| job.pending.as_ref().map(|(due, _, _)| *due))
                .min(),
            self.import_jobs
                .values()
                .filter_map(|job| job.pending.as_ref().map(|(due, _, _)| *due))
                .min(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Materialise every transition the clock has ALREADY made due, on every record
    /// kind that publishes an event — the ONE pass the clock pump makes, so what the
    /// pump settles is exactly what a reading operation of the same instant settles.
    pub fn settle_event_bearing_records(&mut self) {
        self.settle_lifecycle();
        self.settle_export_jobs();
        self.settle_import_jobs();
    }

    /// Claim the single clock pump for this store, answering the generation the claim
    /// was taken under, or `None` when a pump is already driving it.
    ///
    /// A claim whose task has ENDED without releasing it — one aborted, or one whose
    /// work panicked — is taken over, so a store is never left with every owed
    /// transition waiting on a pump that is gone.
    pub fn start_event_pump(&mut self) -> Option<u64> {
        if let Some(generation) = self.event_pump_claim {
            let live = match &self.event_pump_task {
                Some((held, handle)) if *held == generation => !handle.is_finished(),
                // The claim is taken but its handle is not stored yet: the pump has
                // only just been spawned.
                _ => true,
            };
            if live {
                return None;
            }
        }
        self.event_pump_generation += 1;
        self.event_pump_claim = Some(self.event_pump_generation);
        Some(self.event_pump_generation)
    }

    /// Record the task holding the claim taken under `generation`; a handle for a claim
    /// that has since been replaced is aborted rather than stored.
    pub fn set_event_pump(&mut self, generation: u64, handle: ::tokio::task::JoinHandle<()>) {
        if self.event_pump_claim == Some(generation) {
            self.event_pump_task = Some((generation, handle));
        } else {
            handle.abort();
        }
    }

    /// Release the claim taken under `generation`, leaving a claim taken since alone.
    pub fn release_event_pump(&mut self, generation: u64) {
        if self.event_pump_claim == Some(generation) {
            self.event_pump_claim = None;
            self.event_pump_task = None;
        }
    }

    /// The next instant this store owes a transition at, or `None` — in which case the
    /// claim taken under `generation` is RELEASED in the same critical section, so no
    /// pump stands down while still holding it.
    pub fn next_event_due_or_release_pump(&mut self, generation: u64) -> Option<Instant> {
        match self.next_event_due_at() {
            Some(due) => Some(due),
            None => {
                self.release_event_pump(generation);
                None
            }
        }
    }
}

/// Publish every event this store has queued onto the account's default EventBridge
/// bus, and leave the queue empty.
///
/// Called with NO store lock held: each drain takes its events out in one critical
/// section, so nothing is published twice, and the in-process `PutEvents` runs outside
/// it. The queue is drained until it is EMPTY — one drain is capped
/// ([`MAX_PUBLISHED_PER_DRAIN`]) so no single call is unbounded, and the loop is what
/// guarantees the tail of a burst is published by the call that produced it. Nothing
/// about the answer the operation gives changes either way.
pub async fn publish_pending_events<Eng: Send + Sync + 'static>(
    callback: &EmbeddedEmulator,
    engine: &Eng,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    loop {
        let events = state.lock().take_service_events(MAX_PUBLISHED_PER_DRAIN);
        if events.is_empty() {
            return;
        }
        publish_batch(callback, &events).await;
    }
}

/// Publish one drain, in `PutEvents` requests of at most [`MAX_PUT_EVENTS_ENTRIES`]
/// entries, one request per Region the drained events belong to.
async fn publish_batch(callback: &EmbeddedEmulator, events: &[ServiceEvent]) {
    for window in events.chunks(MAX_PUT_EVENTS_ENTRIES) {
        for region in regions_of(window) {
            let client = ::service_common::eventbridge_client::eventbridge_client(callback, &region);
            let mut request = client.put_events();
            for event in window.iter().filter(|event| event.region == region) {
                let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                    .event_bus_name(DEFAULT_EVENT_BUS)
                    .source(EVENT_SOURCE)
                    .detail_type(&event.detail_type)
                    // The event's `time` is WHEN the record moved, not when the queue
                    // was drained: `PutEventsRequestEntry$Time` is "the time stamp of
                    // the event, per RFC3339. If no time stamp is provided, the time
                    // stamp of the PutEvents call is used."
                    .time(::aws_sdk_eventbridge::primitives::DateTime::from_millis(
                        epoch_millis(event.at),
                    ))
                    .resources(&event.resource_arn)
                    .detail(event.detail.to_string())
                    .build();
                request = request.entries(entry);
            }
            if let Err(error) = request.send().await {
                ::tracing::warn!(
                    region = %region,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "an AWS HealthLake state change could not be published to EventBridge"
                );
            }
        }
    }
}

/// The Regions the events of one window belong to, each once and in the order they first
/// appear: an event is published in the Region of the resource it is about, so a window
/// holding two Regions' records is published to both buses.
fn regions_of(window: &[ServiceEvent]) -> Vec<String> {
    let mut regions: Vec<String> = Vec::new();
    for event in window {
        if !regions.iter().any(|region| region == &event.region) {
            regions.push(event.region.clone());
        }
    }
    regions
}

/// Publish what this call's own change queued, and make sure the transitions the CLOCK
/// still owes are published as they fall due.
///
/// The one seam every mutating handler of an event-bearing resource calls, after it has
/// released the store lock.
pub async fn publish_service_events<Eng: Send + Sync + 'static>(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    engine: &Arc<Eng>,
) {
    publish_pending_events(ctx.callback(), &**engine).await;
    drive_event_clock(ctx, engine);
}

/// Publish the state changes the CLOCK owes, as they fall due, with no further call from
/// anybody.
///
/// A client that reacts to a data store becoming usable, or to a job finishing, through
/// EventBridge makes no further HealthLake call, so a transition published only by the
/// next reader would never be published at all. This starts ONE in-process task that
/// waits for the earliest due instant the store holds, materialises what is then due
/// ([`ComAmazonawsHealthlakeHealthlakeState::settle_event_bearing_records`], the same
/// pass every operation makes) and publishes what that produced, until nothing is owed.
///
/// It does not change WHEN a transition happens: the settle applies only what the stored
/// due instant has already made due, so a caller reading before that instant still sees
/// the transient status, and two reads at the same instant still answer identically. The
/// task waits for the clock so that no request ever has to.
///
/// At most one pump runs per store (the store carries the claim), it is bounded by
/// [`MAX_PUMP_WAKE_UPS`] wake-ups, and it exits as soon as the store owes nothing. With
/// no async runtime to spawn onto there is no pump, and the transitions are materialised
/// and published by the next operation instead.
pub fn drive_event_clock<Eng: Send + Sync + 'static>(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    engine: &Arc<Eng>,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(generation) = state.lock().start_event_pump() else {
        return;
    };
    let callback = ctx.callback().clone();
    let engine = Arc::clone(engine);
    let pumped = ::engine::ServiceState::clone(&state);
    let handle = runtime.spawn(async move {
        // `true` only if the wake-up cap below is what ended the loop; a pump that ran
        // out of work has already released its claim inside the one critical section
        // that observed it.
        let mut capped = true;
        for _ in 0..MAX_PUMP_WAKE_UPS {
            let Some(due) = state.lock().next_event_due_or_release_pump(generation) else {
                // Whatever the last settle queued is published before standing down, so
                // the tail of a lifecycle is never left in the queue.
                publish_pending_events(&callback, &*engine).await;
                capped = false;
                break;
            };
            // Every wake-up waits, even for an instant already past: that is what keeps
            // the backstop above from ever costing a CPU-bound spin, and it hands the
            // runtime back between wake-ups.
            let wait = due
                .saturating_duration_since(Instant::now())
                .clamp(MIN_PUMP_WAIT, MAX_PUMP_WAIT);
            ::tokio::time::sleep(wait).await;
            state.lock().settle_event_bearing_records();
            publish_pending_events(&callback, &*engine).await;
        }
        if capped {
            // Only THIS pump's claim, so a pump started since is left holding its own.
            state.lock().release_event_pump(generation);
        }
    });
    // The handle is kept for the claim it belongs to, so a pump it replaces is aborted
    // rather than merely forgotten.
    pumped.lock().set_event_pump(generation, handle);
}

#[cfg(test)]
mod tests;
