// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events this service publishes as an EXPERIMENT moves between states.
//!
//! # The rule this module implements
//!
//! FIS is an event SOURCE and not only a control plane a client polls: every state an
//! experiment MOVES INTO is published onto the account's default event bus
//! ([`DEFAULT_EVENT_BUS`]) under the `source` this service owns ([`EVENT_SOURCE`]) and the
//! `detail-type` of an experiment's state change
//! ([`EXPERIMENT_STATE_CHANGE_DETAIL_TYPE`]), naming the experiment's ARN in the envelope's
//! `resources` and carrying in the event's `detail` the transition itself — the experiment
//! that moved, the template it was started from, and the state it came FROM beside the state
//! it moved INTO, each with the `reason` this service reports for it. A rule on that bus
//! whose `EventPattern` matches then delivers the envelope to that rule's targets, which is
//! how a client reacts to an experiment reaching a state — alarming on a failed run, rolling
//! back on one that stopped, keeping a record of a chaos run — without calling FIS again, and
//! a rule patterned on another source or detail-type receives nothing.
//!
//! # How a transition becomes an event
//!
//! Nothing here decides WHEN an experiment moves: the instants its own record holds do, and
//! [`crate::state::ExperimentRecord::settle`] is what materialises a move those instants have
//! already made due. The move itself PRODUCES the event, in the one place a status change is
//! recorded ([`crate::state::ExperimentRecord`]'s `record_state_change`), so a transition the
//! clock materialised on a read is published exactly like one a `StopExperiment` wrote, and
//! no writer has to remember to announce itself. The event is parked on the experiment
//! ([`crate::state::ExperimentRecord::pending_state_change_events`]) and leaves the store
//! once ([`crate::state::ComAmazonawsFisFaultinjectionsimulatorState::take_pending_state_change_events`]),
//! so two callers at one instant cannot publish one transition twice and a status nothing
//! moved publishes nothing.
//!
//! The event's `time` is the instant the experiment reached that state, not the instant the
//! publication happened to be made, so an event and a read of the same experiment report one
//! timeline.
//!
//! WHO publishes:
//!
//! * the operation that reported the experiment, once it has released this service's store
//!   ([`announce_experiment_state_changes`]) — the same door that writes the run's log
//!   records;
//! * the service that serves the CONSUMER's read of the queue a rule delivers to, through the
//!   register of owed queue deliveries ([`::service_common::due_queue_deliveries`]): a client
//!   that keys off these events makes no further FIS call, so a transition published only by
//!   the next FIS caller would never be published at all. The hand-over materialises what
//!   this store's clock had ALREADY made due at the instant of that read and publishes what
//!   those moves owe; it decides nothing about when an experiment moves.
//!
//! Publication is made with NO store guard held: EventBridge is reached the way every
//! emulated service reaches another, through the framework's in-process callback
//! ([`::service_common::eventbridge_client`]), so this crate names no other service's crate.
//! It is best effort — an emulator with no EventBridge mounted has nowhere to publish — so a
//! failure is traced and the FIS call's own answer stands; what it is not is silent loss: the
//! events of a request that failed are PARKED AGAIN
//! ([`crate::state::ComAmazonawsFisFaultinjectionsimulatorState::give_back_state_change_events`]),
//! so the next call or hand-over publishes them rather than dropping them.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

/// The `source` of every event FIS publishes.
///
/// EventBridge names the publishing service in an event's `source` as `aws.<service>`, and
/// this service's own namespace is the one its ARNs and its IAM actions carry.
pub const EVENT_SOURCE: &str = "aws.fis";

/// The `detail-type` of the event published when an EXPERIMENT changes state.
pub const EXPERIMENT_STATE_CHANGE_DETAIL_TYPE: &str = "FIS Experiment State Change";

/// The event bus this service publishes onto.
///
/// The events an AWS service generates go to the account's default event bus, which is the
/// bus a rule carrying no `EventBusName` is created on.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its `PutEventsRequestEntryList` is
/// `@length(min: 1, max: 10)`, so a drain holding more transitions than that publishes them
/// in several requests rather than one the service would refuse.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// How many unpublished state changes ONE experiment's outbox holds.
///
/// A run owes at most three moves — `initiating` -> `running`, the `stopping` a stop inserts,
/// and the move into a terminal status — so this is well above what any run produces and only
/// bounds an experiment nobody reads and no consumer polls for. Past it a transition is
/// dropped rather than queued, and the drop is traced.
pub const MAX_PENDING_STATE_CHANGE_EVENTS: usize = 8;

/// The owner this service's hand-over is recorded under in the shared register of owed queue
/// deliveries.
///
/// The service principal this service acts as, which is the one name it is known by across a
/// hand-off, so however many calls record it the register holds ONE record for this service.
const OWED_DELIVERIES_OWNER: &str = "fis.amazonaws.com";

/// One experiment transition this service observed, waiting to be published.
///
/// Every field is read off the experiment record this service's own reads are projected from,
/// so the event reports the experiment a `GetExperiment` of the same instant reports and never
/// a second, invented copy of it.
#[derive(Debug, Clone)]
pub struct ExperimentStateChange {
    /// The experiment that moved.
    pub experiment_id: String,
    /// That experiment's ARN, which the envelope names in its `resources`.
    pub experiment_arn: String,
    /// The template the experiment was started from.
    pub experiment_template_id: String,
    /// The `ExperimentStatus` it moved OUT OF, as the wire spells it.
    pub previous_status: &'static str,
    /// The `ExperimentState$reason` it carried in that status.
    pub previous_reason: String,
    /// The `ExperimentStatus` it moved INTO, as the wire spells it.
    pub status: &'static str,
    /// The `ExperimentState$reason` it carries in the status it reached.
    pub reason: String,
    /// WHEN the experiment reached that status — the instant its own record puts the
    /// transition at, not the instant this event happened to be published.
    pub at: SystemTime,
}

impl ExperimentStateChange {
    /// The event `detail` this transition is reported in.
    ///
    /// Public because it IS the contract: the members a rule's `EventPattern` filters on and a
    /// target reads, which is what a suite of this crate holds the published event to. FIS
    /// reports a transition as the experiment, its template and the two states it is between,
    /// each state carrying the status and the reason for it — the same two members
    /// `ExperimentState` carries.
    #[must_use]
    pub fn detail(&self) -> ::serde_json::Value {
        ::serde_json::json!({
            "experiment-id": self.experiment_id,
            "experiment-template-id": self.experiment_template_id,
            "old-state": {
                "status": self.previous_status,
                "reason": self.previous_reason,
            },
            "new-state": {
                "status": self.status,
                "reason": self.reason,
            },
        })
    }
}

/// Publish every experiment transition this call observed, and record how this store hands
/// over the ones still to fall due.
///
/// The ONE call an operation makes: `engine` is the handler's own `self.engine`, and the
/// Region the publication is addressed to is the Region the call was signed for, which is the
/// Region the event belongs to.
///
/// Called by the operations that report an experiment's state, AFTER they have released this
/// service's store: a publication reaches EventBridge's own handler, which matches the event
/// against the account's rules and delivers it to their targets, so holding this store across
/// it would serialise every other FIS call behind that fan-out.
pub async fn announce_experiment_state_changes<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) {
    let region = super::request_region(ctx.parts());
    record_owed_experiment_events(engine, &region);
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    publish_due(&state, ctx.callback(), &region).await;
}

/// Drain what this store owes and publish it, with no guard held across the publication.
///
/// The transitions of a publication that did not go through are parked again, so the next
/// call or hand-over publishes them.
async fn publish_due(
    state: &::engine::ServiceState<super::ComAmazonawsFisFaultinjectionsimulatorState>,
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) {
    // The guard is taken and dropped inside this statement.
    let changes = state.lock().take_pending_state_change_events();
    if changes.is_empty() {
        return;
    }
    let unpublished = publish(callback, region, &changes).await;
    if !unpublished.is_empty() {
        state.lock().give_back_state_change_events(unpublished);
    }
}

/// Publish `changes` onto the account's default EventBridge bus, and answer the transitions
/// that could NOT be published.
///
/// Best effort: an emulator with no EventBridge mounted has nowhere to publish, so a failure
/// is traced and the operation's own answer stands. What it is not is silent loss, which is
/// why the changes of a request that failed are answered for the caller to park again.
async fn publish(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    changes: &[ExperimentStateChange],
) -> Vec<ExperimentStateChange> {
    let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
    let mut unpublished: Vec<ExperimentStateChange> = Vec::new();
    for window in changes.chunks(MAX_PUT_EVENTS_ENTRIES) {
        let mut request = client.put_events();
        for change in window {
            let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                .event_bus_name(DEFAULT_EVENT_BUS)
                .source(EVENT_SOURCE)
                .detail_type(EXPERIMENT_STATE_CHANGE_DETAIL_TYPE)
                // The event's `time` is WHEN the experiment reached the status:
                // `PutEventsRequestEntry$Time` is "the time stamp of the event, per RFC3339.
                // If no time stamp is provided, the time stamp of the PutEvents call is
                // used."
                .time(::aws_sdk_eventbridge::primitives::DateTime::from_millis(
                    epoch_millis(change.at),
                ))
                .resources(&change.experiment_arn)
                .detail(change.detail().to_string())
                .build();
            request = request.entries(entry);
        }
        if let Err(error) = request.send().await {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an FIS experiment state change could not be published to EventBridge"
            );
            unpublished.extend(window.iter().cloned());
        }
    }
    unpublished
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

impl super::ExperimentRecord {
    /// The status and the reason this experiment is reporting right now — what a transition
    /// about to be applied moves OUT OF, taken before the status is written.
    pub(super) fn reported_state(&self) -> (super::ExperimentStatus, String) {
        (self.status, self.reason.clone())
    }

    /// Record everything one status change makes true, stamped at the instant the change fell
    /// due: the log record of it ([`super::experiment_logs`]) and the state-change event that
    /// reports it on the account's event bus (this module).
    ///
    /// The ONE place a move of this experiment's status is announced, so a transition the
    /// clock materialised on a read is recorded exactly like one a `StopExperiment` wrote and
    /// no writer has to remember to announce itself. `previous` is the status and reason the
    /// experiment carried BEFORE the move ([`Self::reported_state`]).
    pub(super) fn record_state_change(
        &mut self,
        previous: (super::ExperimentStatus, String),
        at: SystemTime,
    ) {
        self.queue_state_change_event(previous, at);
        self.log_state_change(at);
    }

    /// Park the state-change event one move produced on this experiment's outbox.
    ///
    /// Unlike a log record, an event is produced for EVERY experiment: the account's event
    /// bus is not something a template configures. A move that changed no status produces
    /// none, so a caller that applies the same status twice publishes one event; past the
    /// outbox bound a transition is dropped rather than queued, and the drop is TRACED, so a
    /// run whose events were truncated can be told from one that produced them all.
    fn queue_state_change_event(
        &mut self,
        (previous_status, previous_reason): (super::ExperimentStatus, String),
        at: SystemTime,
    ) {
        if previous_status == self.status {
            return;
        }
        if self.pending_state_change_events.len() >= MAX_PENDING_STATE_CHANGE_EVENTS {
            ::tracing::warn!(
                experiment_id = %self.id,
                status = %self.status.as_wire(),
                limit = MAX_PENDING_STATE_CHANGE_EVENTS,
                "the experiment's unpublished state changes are at their bound, so this one \
                 is dropped rather than queued"
            );
            return;
        }
        self.pending_state_change_events.push(ExperimentStateChange {
            experiment_id: self.id.clone(),
            experiment_arn: self.arn.clone(),
            experiment_template_id: self.experiment_template_id.clone(),
            previous_status: previous_status.as_wire(),
            previous_reason,
            status: self.status.as_wire(),
            reason: self.reason.clone(),
            at,
        });
    }
}

impl super::ComAmazonawsFisFaultinjectionsimulatorState {
    /// Take every experiment state-change event the store holds and has not published,
    /// oldest transition first.
    ///
    /// Call it right after settling, with the events the settle produced still parked, and
    /// then PUBLISH what it hands back with the state guard released
    /// ([`announce_experiment_state_changes`]) — on the paths where that operation goes on to
    /// REFUSE the caller as much as on the one where it answers, since the settle produced
    /// those events either way. The events leave the store here, so two callers cannot
    /// publish one transition twice; an experiment that has moved nowhere contributes none.
    ///
    /// The events are ordered by WHEN the transitions they report fell due, so a target
    /// receives the states of one experiment, and of two experiments, in the order they were
    /// reached.
    ///
    /// The walk is over the whole experiment map, which is bounded by
    /// [`super::MAX_EXPERIMENTS`] and costs one `is_empty` per experiment, exactly as
    /// `take_pending_log_deliveries`' does.
    pub fn take_pending_state_change_events(&mut self) -> Vec<ExperimentStateChange> {
        let mut changes: Vec<ExperimentStateChange> = Vec::new();
        for record in self.experiments.values_mut() {
            if record.pending_state_change_events.is_empty() {
                continue;
            }
            changes.append(&mut record.pending_state_change_events);
        }
        changes.sort_by_key(|change| change.at);
        changes
    }

    /// Park `changes` again: they were taken out of the store to be published and the
    /// publication did not go through, so the next call or hand-over publishes them rather
    /// than losing them.
    ///
    /// Each one goes back on the experiment it reports, ahead of anything parked since, so
    /// the transitions of one experiment stay in the order it reached them. An experiment
    /// that has left the store in the meantime has nothing to publish about.
    pub fn give_back_state_change_events(&mut self, changes: Vec<ExperimentStateChange>) {
        for change in changes.into_iter().rev() {
            let Some(record) = self.experiments.get_mut(&change.experiment_id) else {
                continue;
            };
            if record.pending_state_change_events.len() >= MAX_PENDING_STATE_CHANGE_EVENTS {
                ::tracing::warn!(
                    experiment_id = %change.experiment_id,
                    status = %change.status,
                    limit = MAX_PENDING_STATE_CHANGE_EVENTS,
                    "the experiment's unpublished state changes are at their bound, so the one \
                     that could not be published is dropped rather than parked again"
                );
                continue;
            }
            record.pending_state_change_events.insert(0, change);
        }
    }
}

/// This store's hand-over, as the register of owed queue deliveries holds it.
pub struct OwedExperimentEvents<Eng> {
    /// The shared engine this store lives in, held WEAKLY: the register is in that same
    /// engine, so a strong handle would keep it alive for as long as the register, which is
    /// for ever.
    engine: Weak<Eng>,
    /// The Region the recording call was served in, which is the Region whose default event
    /// bus the events are published onto — the same Region that call's own publication would
    /// have used.
    region: String,
}

/// Written by hand rather than derived: a derive would demand `Debug` of the engine type, and
/// what is diagnosable about this record is which Region it publishes in and whether the
/// engine it is about is still here.
impl<Eng> ::std::fmt::Debug for OwedExperimentEvents<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("OwedExperimentEvents")
            .field("engine", &self.engine.upgrade().is_some())
            .field("region", &self.region)
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> ::service_common::due_queue_deliveries::OwedDeliveries
    for OwedExperimentEvents<Eng>
{
    /// Materialise what this store's clock has already made due and publish what those moves
    /// owe: the same two steps every reporting door of this service applies, in the same
    /// order, with no store guard held across the publication.
    fn hand_over<'a>(
        &'a self,
        callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let Some(engine) = self.engine.upgrade() else {
                return;
            };
            let Some(state) = super::service_state(&*engine) else {
                return;
            };
            // The one settle every reporting door performs, which materialises the moves the
            // clock has already made due and carries out what the actions those moves reached
            // owe. It takes this store's guard itself and holds it across no call.
            super::materialise_action_effects(&*engine, SystemTime::now());
            publish_due(&state, callback, &self.region).await;
        })
    }
}

/// Record, in the shared register, how this store hands over what its due moves owe.
///
/// Called from the one place every door that reports an experiment already goes through
/// ([`announce_experiment_state_changes`]), and recorded under the one owner name, so the
/// register holds one record for this service however many calls are served. An engine that
/// vends no register records nothing, which is the position every read was in before the
/// register existed.
fn record_owed_experiment_events<Eng: Send + Sync + 'static>(engine: &Arc<Eng>, region: &str) {
    if let Some(register) =
        ::service_common::due_queue_deliveries::DueQueueDeliveries::of(&**engine)
    {
        register.owing(
            OWED_DELIVERIES_OWNER,
            Arc::new(OwedExperimentEvents {
                engine: Arc::downgrade(engine),
                region: region.to_string(),
            }),
        );
    }
}
