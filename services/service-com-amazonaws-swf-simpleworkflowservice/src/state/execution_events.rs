// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events this service publishes when a WORKFLOW EXECUTION changes state.
//!
//! # The rule this module implements
//!
//! Amazon SWF is an event SOURCE, not only a control plane a client polls: every change of
//! a workflow execution's own status — the start that opens a run, and the close that ends
//! it — is published onto the account's default event bus ([`DEFAULT_EVENT_BUS`]) under the
//! `source` this service owns ([`EVENT_SOURCE`]) and the one `detail-type` a workflow
//! execution's state change carries ([`EXECUTION_STATE_CHANGE_DETAIL_TYPE`]), naming the
//! DOMAIN the run lives in in the envelope's `resources` and carrying in the event's
//! `detail` the history event that made the change (`eventId` and `eventType`) together
//! with the execution's own detail. A rule on that bus whose `EventPattern` matches then
//! delivers it to that rule's targets, which is how a start or a close drives a queue, a
//! function or a notification without the client polling for it.
//!
//! # How a state change becomes an event
//!
//! Nothing here decides WHAT happened: the store does. A run comes into existence in one
//! place ([`super::Domain::start_run`]) and closes in one place
//! ([`super::Domain::close_run`]), and each records the change here off the STORED run — so
//! the `detail` reports the same record a read of the same instant reports, whoever caused
//! the change: a client's own start or terminate, a decider's complete, fail, cancel or
//! continue-as-new, a parent's child start, a child policy applied down the chain, or the
//! service's own start-to-close reaping. A call that changed nothing records nothing.
//!
//! The recorded changes wait on their domain's own queue and are published by the call that
//! answers next ([`publish_execution_state_changes`]), with NO store lock held: EventBridge
//! is reached the way every emulated service reaches another, through the framework's
//! in-process callback (`service_common::eventbridge_client`), so this crate names no other
//! service's crate, and a target may call back into this one. It is best effort — an
//! emulator with no EventBridge mounted has nowhere to publish — so a failure is logged and
//! the operation's own answer stands.

use ::serde_json::{json, Map, Value};

use super::{
    ComAmazonawsSwfSimpleworkflowserviceState, Domain, Execution, HistoryEventRecord,
    ARN_NAMESPACE,
};
use crate::ops::types::{WorkflowExecutionInfo, WorkflowExecutionOpenCounts};

/// The `source` of every event Amazon SWF publishes.
///
/// EventBridge names the publishing service in an event's `source` as `aws.<service>`, and
/// this service's namespace is the one its ARNs carry ([`ARN_NAMESPACE`]).
pub const EVENT_SOURCE: &str = "aws.swf";

/// The `detail-type` of the event published when a workflow execution's status changes.
pub const EXECUTION_STATE_CHANGE_DETAIL_TYPE: &str = "Simple Workflow Execution State Change";

/// The event bus this service publishes onto.
///
/// The events an AWS service generates go to the account's default event bus, which is the
/// bus a rule carrying no `EventBusName` is created on.
pub const DEFAULT_EVENT_BUS: &str = "default";

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its `PutEventsRequestEntryList` is
/// `@length(min: 1, max: 10)`, so a drain holding more changes than that publishes them in
/// several requests rather than one the service would refuse.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// How many recorded changes ONE domain holds for the next drain.
///
/// THIS CEILING IS THE EMULATOR'S, NOT AWS'S: a change is recorded under the store's lock
/// and published by the call that answers next, so the queue is normally empty — the bound
/// is what keeps an emulator that mounts no EventBridge at all (nothing ever drains) from
/// growing memory with every start. The oldest recorded change is dropped first.
const MAX_PENDING_PER_DOMAIN: usize = 256;

/// How many recorded changes ONE drain publishes, across every domain.
///
/// Also the emulator's own: each published event fans out to the targets of every rule that
/// matches it, so the work one request can set off is bounded here. What is left stays
/// queued for the next drain.
const MAX_PUBLISHED_PER_DRAIN: usize = 100;

/// One workflow-execution state change the store recorded, waiting to be published.
///
/// Every field is read off the stored run and the history event that changed it, so the
/// event reports the execution a read of the same instant reports and never a second,
/// invented copy of it.
#[derive(Debug, Clone)]
pub struct ExecutionStateChange {
    /// The Region whose default bus this change is published onto: the one the domain's own
    /// ARN names, since a domain is a regional resource and the run lives in it.
    pub region: String,
    /// The ARN of the domain the run lives in — the resource the envelope names.
    pub domain_arn: String,
    /// The `eventType` of the history event that made the change, one of
    /// [`crate::ops::types::EVENT_TYPE_VALUES`].
    pub event_type: &'static str,
    /// The `eventId` of that history event within its run.
    pub event_id: i64,
    /// WHEN the change happened — the instant the history event is stamped at, not the
    /// instant the queue was drained.
    pub at: ::aws_smithy_types::DateTime,
    /// The event's `detail`, built when the change was recorded.
    detail: Value,
}

impl ExecutionStateChange {
    /// The change the history event `event` of `execution` records, as a domain whose ARN is
    /// `domain_arn` would publish it.
    ///
    /// `None` when that ARN names no Region to address a bus in, which no stored domain's
    /// own ARN ([`super::domain_arn`]) can fail to do.
    fn of(domain_arn: &str, execution: &Execution, event: &HistoryEventRecord) -> Option<Self> {
        let region = ::service_common::arn::region_of(domain_arn, ARN_NAMESPACE)?;
        Some(Self {
            region: region.to_string(),
            domain_arn: domain_arn.to_string(),
            event_type: event.attributes.event_type(),
            event_id: event.event_id,
            at: event.event_timestamp,
            detail: change_detail(execution, event),
        })
    }

    /// The event `detail` this change is reported in.
    ///
    /// Public because it IS the contract: the members a rule's `EventPattern` filters on,
    /// which is what a suite of this crate holds the published event to.
    #[must_use]
    pub fn detail(&self) -> &Value {
        &self.detail
    }
}

/// The `detail` of the event reporting `event`, the history event that changed `execution`.
///
/// The history event that made the change identifies it (`eventId`, `eventType`), and
/// `workflowExecutionDetail` is the execution's own detail — the SAME projection
/// `DescribeWorkflowExecution` answers from this record ([`Execution::info`],
/// [`super::ExecutionConfig::configuration`], [`Execution::open_counts`]), so a consumer of
/// the bus and a caller reading the run at that instant are told the same thing.
fn change_detail(execution: &Execution, event: &HistoryEventRecord) -> Value {
    let mut detail = Map::new();
    detail.insert("eventId".to_string(), json!(event.event_id));
    detail.insert(
        "eventType".to_string(),
        json!(event.attributes.event_type()),
    );
    let mut execution_detail = Map::new();
    execution_detail.insert("executionInfo".to_string(), execution_info(&execution.info()));
    execution_detail.insert(
        "executionConfiguration".to_string(),
        execution_configuration(execution),
    );
    execution_detail.insert(
        "openCounts".to_string(),
        open_counts(&execution.open_counts()),
    );
    if let Some(at) = execution.latest_activity_task_timestamp {
        execution_detail.insert("latestActivityTaskTimestamp".to_string(), instant(at));
    }
    if let Some(context) = &execution.latest_execution_context {
        execution_detail.insert("latestExecutionContext".to_string(), json!(context));
    }
    detail.insert(
        "workflowExecutionDetail".to_string(),
        Value::Object(execution_detail),
    );
    Value::Object(detail)
}

/// `info` as the event carries it: every member the reader answers, under the modelled
/// member names, with an absent optional member left out exactly as the API's own answer
/// leaves it out.
fn execution_info(info: &WorkflowExecutionInfo) -> Value {
    let mut rendered = Map::new();
    rendered.insert(
        "execution".to_string(),
        json!({
            "workflowId": info.execution.workflow_id,
            "runId": info.execution.run_id,
        }),
    );
    rendered.insert(
        "workflowType".to_string(),
        json!({
            "name": info.workflow_type.name,
            "version": info.workflow_type.version,
        }),
    );
    rendered.insert("startTimestamp".to_string(), instant(info.start_timestamp));
    if let Some(at) = info.close_timestamp {
        rendered.insert("closeTimestamp".to_string(), instant(at));
    }
    rendered.insert(
        "executionStatus".to_string(),
        json!(info.execution_status),
    );
    if let Some(close_status) = &info.close_status {
        rendered.insert("closeStatus".to_string(), json!(close_status));
    }
    if let Some(parent) = &info.parent {
        rendered.insert(
            "parent".to_string(),
            json!({ "workflowId": parent.workflow_id, "runId": parent.run_id }),
        );
    }
    if let Some(tags) = &info.tag_list {
        rendered.insert("tagList".to_string(), json!(tags));
    }
    rendered.insert("cancelRequested".to_string(), json!(info.cancel_requested));
    rendered.insert(
        "lastClosedEventId".to_string(),
        json!(info.last_closed_event_id),
    );
    if let Some(at) = info.last_closed_timestamp {
        rendered.insert("lastClosedTimestamp".to_string(), instant(at));
    }
    rendered.insert(
        "reopenGenerationId".to_string(),
        json!(info.reopen_generation_id),
    );
    rendered.insert("reopenable".to_string(), json!(info.reopenable));
    Value::Object(rendered)
}

/// The run's effective configuration as the event carries it — the one it actually runs
/// under, resolved once at start.
fn execution_configuration(execution: &Execution) -> Value {
    let configuration = execution.effective_config.configuration();
    let mut rendered = Map::new();
    rendered.insert(
        "taskStartToCloseTimeout".to_string(),
        json!(configuration.task_start_to_close_timeout),
    );
    rendered.insert(
        "executionStartToCloseTimeout".to_string(),
        json!(configuration.execution_start_to_close_timeout),
    );
    rendered.insert(
        "taskList".to_string(),
        json!({ "name": configuration.task_list.name }),
    );
    if let Some(priority) = &configuration.task_priority {
        rendered.insert("taskPriority".to_string(), json!(priority));
    }
    rendered.insert("childPolicy".to_string(), json!(configuration.child_policy));
    if let Some(role) = &configuration.lambda_role {
        rendered.insert("lambdaRole".to_string(), json!(role));
    }
    Value::Object(rendered)
}

/// The run's open counts as the event carries them.
fn open_counts(counts: &WorkflowExecutionOpenCounts) -> Value {
    json!({
        "openActivityTasks": counts.open_activity_tasks,
        "openDecisionTasks": counts.open_decision_tasks,
        "openTimers": counts.open_timers,
        "openChildWorkflowExecutions": counts.open_child_workflow_executions,
        "openLambdaFunctions": counts.open_lambda_functions,
    })
}

/// One instant as this service's own wire carries a timestamp: the seconds since the epoch,
/// the form the `awsJson1_0` protocol gives a `Timestamp` member this model declares no
/// other format for — so an instant in an event's `detail` reads exactly as the same
/// instant in this service's own answer.
fn instant(at: ::aws_smithy_types::DateTime) -> Value {
    ::serde_json::Number::from_f64(at.as_secs_f64()).map_or(Value::Null, Value::Number)
}

impl Domain {
    /// Record the state change the history event `event_id` of the run `key` names.
    ///
    /// Called with the store's lock held, by the ONE place that opened or closed the run,
    /// off the STORED record — so the published `detail` reports the run exactly as it
    /// stands at that instant. A run or an event this domain does not hold records nothing.
    pub(super) fn record_execution_state_change(&mut self, key: &(String, String), event_id: i64) {
        let recorded = {
            let Some(execution) = self.executions.get(key) else {
                return;
            };
            let Some(event) = execution
                .history
                .iter()
                .find(|event| event.event_id == event_id)
            else {
                return;
            };
            ExecutionStateChange::of(&self.arn, execution, event)
        };
        if let Some(change) = recorded {
            if self.pending_execution_state_changes.len() >= MAX_PENDING_PER_DOMAIN {
                self.pending_execution_state_changes.pop_front();
            }
            self.pending_execution_state_changes.push_back(change);
        }
    }
}

impl ComAmazonawsSwfSimpleworkflowserviceState {
    /// Take at most `limit` recorded changes off this store's queues, the domains in name
    /// order and each domain's changes oldest first: what one drain publishes. Taking them
    /// is what keeps a change from being announced twice.
    pub fn take_pending_execution_state_changes(&mut self, limit: usize) -> Vec<ExecutionStateChange> {
        let mut names: Vec<String> = self
            .domains
            .iter()
            .filter(|(_, domain)| !domain.pending_execution_state_changes.is_empty())
            .map(|(name, _)| name.clone())
            .collect();
        names.sort();
        let mut taken = Vec::new();
        for name in names {
            if taken.len() >= limit {
                break;
            }
            let Some(domain) = self.domains.get_mut(&name) else {
                continue;
            };
            let room = (limit - taken.len()).min(domain.pending_execution_state_changes.len());
            taken.extend(domain.pending_execution_state_changes.drain(..room));
        }
        taken
    }
}

/// The publication one call makes, as ONE compiled future however many operations await it.
///
/// A boxed future, because every operation that records or materialises a state change
/// awaits this: awaiting an `async fn` inlines its whole state machine — the EventBridge
/// client's own call among it — into the awaiting operation's future, so without the box the
/// same large machine is compiled into each of them and every linked binary carries all of
/// those copies. Behind the box there is exactly one, reached through a pointer.
pub type Publication = ::std::pin::Pin<Box<dyn ::std::future::Future<Output = ()> + Send>>;

/// Publish every recorded workflow-execution state change this store holds, on the caller's
/// own path.
///
/// The ENTRY POINT every operation that recorded or materialised a state change calls, once
/// it has written the change AND released the store's lock: a lock over state shared
/// between requests may not be held across an await, and the publication reaches
/// EventBridge's own handler, which matches the event against the account's rules and
/// delivers it to their targets — a target that calls back into this service would deadlock
/// on a lock held across it.
pub fn publish_execution_state_changes<Eng: Send + Sync + 'static>(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
) -> Publication {
    publish_execution_state_changes_through(ctx.callback(), engine)
}

/// The same publication made over `callback` alone, for a publisher that is not inside a
/// request: the Lambda-task dispatch outlives the call that started it and records its
/// own closes.
pub fn publish_execution_state_changes_through<Eng: Send + Sync + 'static>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    engine: &Eng,
) -> Publication {
    // Resolving the store is the only part that depends on the engine type, so it is done
    // here and the publication itself is the one non-generic future below.
    match super::service_state(engine) {
        Some(state) => Box::pin(publish_recorded(callback.clone(), state)),
        None => Box::pin(::std::future::ready(())),
    }
}

/// Publish what `state` holds onto the account's default event bus, and leave its queues
/// empty. The ONE compiled copy of this work: nothing here is generic.
async fn publish_recorded(
    callback: ::smithy_server_runtime::EmbeddedEmulator,
    state: ::engine::ServiceState<ComAmazonawsSwfSimpleworkflowserviceState>,
) {
    // The guard is taken and dropped inside this statement: the records move out here, so
    // nothing is announced twice and no lock is held across the awaits below.
    let changes = state
        .lock()
        .take_pending_execution_state_changes(MAX_PUBLISHED_PER_DRAIN);
    if changes.is_empty() {
        return;
    }
    let callback = &callback;
    // One client per Region the changes name: the bus an event goes to is the one in the
    // Region the domain the run lives in was registered in.
    let mut regions: ::std::collections::BTreeMap<String, Vec<ExecutionStateChange>> =
        ::std::collections::BTreeMap::new();
    for change in changes {
        regions.entry(change.region.clone()).or_default().push(change);
    }
    for (region, changes) in regions {
        let client = ::service_common::eventbridge_client::eventbridge_client(callback, &region);
        for window in changes.chunks(MAX_PUT_EVENTS_ENTRIES) {
            let mut request = client.put_events();
            for change in window {
                let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                    .event_bus_name(DEFAULT_EVENT_BUS)
                    .source(EVENT_SOURCE)
                    .detail_type(EXECUTION_STATE_CHANGE_DETAIL_TYPE)
                    // The event's `time` is WHEN the execution changed, not when the queue
                    // was drained: `PutEventsRequestEntry$Time` is "the time stamp of the
                    // event, per RFC3339. If no time stamp is provided, the time stamp of
                    // the PutEvents call is used."
                    .time(::aws_sdk_eventbridge::primitives::DateTime::from_millis(
                        change.at.to_millis().unwrap_or_default(),
                    ))
                    // The resource the event is ABOUT as a rule names it: the DOMAIN the run
                    // lives in, which is what a rule can be written against before any of
                    // that domain's executions exists.
                    .resources(&change.domain_arn)
                    .detail(change.detail().to_string())
                    .build();
                request = request.entries(entry);
            }
            match request.send().await {
                Ok(answer) if answer.failed_entry_count() == 0 => {}
                Ok(answer) => ::tracing::warn!(
                    failed_entry_count = answer.failed_entry_count(),
                    "the event bus refused a workflow execution state change"
                ),
                Err(error) => ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "a workflow execution state change could not be published to the event bus"
                ),
            }
        }
    }
}
