// SPDX-License-Identifier: CC0-1.0

//! The DATA-event leg of CloudTrail delivery: a call on the CONTENTS of a resource,
//! delivered as a log file into the bucket of every trail whose event selectors admit it.
//!
//! An account's audit trail has two classes of API-call event, and they are delivered
//! differently. A MANAGEMENT event is the control-plane call of a service: it is recorded in
//! event history, where `LookupEvents` reports it, published onto the default event bus, and
//! written into every logging trail's bucket ([`crate::management_events`],
//! [`crate::api_call_events`], [`crate::trail_log_files`]). A DATA event is a call on the
//! contents of one resource — an object read, a token exchanged against an identity pool —
//! and it is:
//!
//! * NOT event history: "data events are not logged by default when you create a trail", and
//!   `LookupEvents` serves management and Insights events, so no data event is recorded in
//!   the log at all;
//! * NOT on the `AWS API Call via CloudTrail` channel, which carries management events; and
//! * delivered to a trail's BUCKET only while one of that trail's event selectors admits it,
//!   which is stated per resource type rather than by a flag — the very thing an advanced
//!   event selector's `resources.type` field names.
//!
//! So this module is two things: the SELECTOR — the projection of one trail's advanced event
//! selector, and the one match of a rendered event record against it ([`DataEventSelector`])
//! — and the SEAM a serving service records a data event through
//! ([`hold_data_event`], [`hold_data_events`] for a call that is one data event per resource
//! it acted on, and [`DeliveringDataEvents`]).
//!
//! # Why the seam is a wrapper
//!
//! A record names the request its caller was answered under (`requestID`), and that id
//! exists only once the response has been rendered — after the handler has returned. So the
//! handler BUILDS the record and holds it ([`hold_data_event`]), and the wrapper the service
//! serves the operation behind takes it, asks the account's trails what they deliver for it
//! ([`DataEventDelivery`]) and writes the log files, outside every lock and after the
//! caller's own answer has been rendered. Delivery is BEST EFFORT, as every other delivery
//! in this tree: a caller is never failed because a log file could not be written.
//!
//! The hand-over between the two belongs to the REQUEST being served, so it is scoped to the
//! TASK serving it: the wrapper opens the slot around the call it serves and the handler of
//! that call writes into it, whichever thread either poll runs on and however many other calls
//! the account has in flight at the same time (see `PENDING_DATA_EVENTS`). The layers nested
//! INSIDE the wrapper may await after the handler returns — a service that meters its own
//! answers reads what the request named there — and a record belonging to the thread rather
//! than to the call is lost, or handed to another call, at exactly that await.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use crate::management_events::ServedApiCall;
use crate::query_error_envelope::named_request;
use crate::trail_log_files::DeliveredLogFile;

/// One field selector of an advanced event selector, as `AdvancedFieldSelector` carries it:
/// the event field it is about, and the operands of each operator it states.
///
/// The operators are the model's own (`AdvancedFieldSelector`: `Equals`, `StartsWith`,
/// `EndsWith`, `NotEquals`, `NotStartsWith`, `NotEndsWith`), each a list of values. An
/// operator the selector does not state carries no operand and requires nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataEventFieldSelector {
    /// The field of the event record this selector is about, as the model spells it
    /// (`eventCategory`, `resources.type`, `readOnly`, `eventName`, `eventSource`,
    /// `resources.ARN`).
    pub field: String,
    /// `Equals`: a value of the field must be one of these.
    pub equals: Vec<String>,
    /// `StartsWith`: a value of the field must begin with one of these.
    pub starts_with: Vec<String>,
    /// `EndsWith`: a value of the field must end with one of these.
    pub ends_with: Vec<String>,
    /// `NotEquals`: no value of the field may be one of these.
    pub not_equals: Vec<String>,
    /// `NotStartsWith`: no value of the field may begin with one of these.
    pub not_starts_with: Vec<String>,
    /// `NotEndsWith`: no value of the field may end with one of these.
    pub not_ends_with: Vec<String>,
}

/// The fields of an event record a selector can be matched on, as `AdvancedFieldSelector`
/// documents them for a data event: the category, the serving service, the operation, the
/// read/write kind, the type and the ARN of a resource the call acted on, and the error code
/// a failed call answered with.
///
/// A selector naming a field outside this set admits NOTHING, which is the fail-closed
/// direction: a trail delivers a record only where this emulator can establish that the
/// selector the client wrote really admits it.
const MATCHABLE_FIELDS: &[&str] = &[
    EVENT_CATEGORY_FIELD,
    "eventSource",
    "eventName",
    READ_ONLY_FIELD,
    RESOURCES_TYPE_FIELD,
    RESOURCES_ARN_FIELD,
    "errorCode",
];

/// The field naming an event's category, which every advanced event selector pins.
pub const EVENT_CATEGORY_FIELD: &str = "eventCategory";

/// The field naming the TYPE of a resource the call acted on, which is what a data-event
/// selector names the class of data events by.
pub const RESOURCES_TYPE_FIELD: &str = "resources.type";

/// The field naming the ARN of a resource the call acted on.
pub const RESOURCES_ARN_FIELD: &str = "resources.ARN";

/// The field naming whether the call only READ state.
pub const READ_ONLY_FIELD: &str = "readOnly";

/// One advanced event selector of a trail, as the delivery of a data event reads it.
///
/// "Contains all selector statements in an advanced event selector"
/// (`AdvancedEventSelector$FieldSelectors`): a selector admits an event when EVERY one of its
/// field selectors does, so a selector that pins the `Data` category and one resource type
/// admits the data events of that type and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataEventSelector {
    /// The selector's own statements.
    pub field_selectors: Vec<DataEventFieldSelector>,
}

impl DataEventSelector {
    /// Whether this selector admits the event `record` — a rendered CloudTrail event
    /// document.
    ///
    /// A selector with no statement at all admits nothing: the model requires at least one
    /// field selector, so an empty one is a selector this emulator could not read rather than
    /// a selector that matches everything.
    #[must_use]
    pub fn admits(&self, record: &serde_json::Value) -> bool {
        !self.field_selectors.is_empty()
            && self
                .field_selectors
                .iter()
                .all(|field| field.matches(record))
    }
}

impl DataEventFieldSelector {
    /// Whether the event `record` satisfies this one statement.
    ///
    /// Each operator the statement carries must hold, and an operator holds when one of the
    /// field's values satisfies one of its operands — or, for an excluding operator, when
    /// none of them does. A field the record holds no value for therefore fails every
    /// including operator and passes every excluding one.
    fn matches(&self, record: &serde_json::Value) -> bool {
        if !MATCHABLE_FIELDS.contains(&self.field.as_str()) {
            return false;
        }
        let values = field_values(record, &self.field);
        let included = |operands: &[String], hold: fn(&str, &str) -> bool| {
            operands.is_empty()
                || values
                    .iter()
                    .any(|value| operands.iter().any(|operand| hold(value, operand)))
        };
        let excluded = |operands: &[String], hold: fn(&str, &str) -> bool| {
            !values
                .iter()
                .any(|value| operands.iter().any(|operand| hold(value, operand)))
        };
        included(&self.equals, |value, operand| value == operand)
            && included(&self.starts_with, |value, operand| {
                value.starts_with(operand)
            })
            && included(&self.ends_with, |value, operand| value.ends_with(operand))
            && excluded(&self.not_equals, |value, operand| value == operand)
            && excluded(&self.not_starts_with, |value, operand| {
                value.starts_with(operand)
            })
            && excluded(&self.not_ends_with, |value, operand| value.ends_with(operand))
    }
}

/// The values the event `record` holds at the selector field `field`.
///
/// A scalar member holds one value; `resources.type` and `resources.ARN` hold one per
/// resource the call acted on, because a selector about them is satisfied by ANY of the
/// resources. `readOnly` is a boolean in the record and a string in a selector ("This is the
/// only valid operator that you can use with the `readOnly` … field" — `Equals` over
/// `"true"` / `"false"`), so it is compared in the text form the selector states it in.
fn field_values<'a>(record: &'a serde_json::Value, field: &str) -> Vec<&'a str> {
    match field {
        READ_ONLY_FIELD => record
            .get(READ_ONLY_FIELD)
            .and_then(serde_json::Value::as_bool)
            .map(|read_only| if read_only { "true" } else { "false" })
            .into_iter()
            .collect(),
        RESOURCES_TYPE_FIELD => resource_members(record, "type"),
        RESOURCES_ARN_FIELD => resource_members(record, "ARN"),
        scalar => record
            .get(scalar)
            .and_then(serde_json::Value::as_str)
            .into_iter()
            .collect(),
    }
}

/// The text each entry of the record's `resources` holds at `member`.
fn resource_members<'a>(record: &'a serde_json::Value, member: &str) -> Vec<&'a str> {
    record
        .get("resources")
        .and_then(serde_json::Value::as_array)
        .map(|resources| {
            resources
                .iter()
                .filter_map(|resource| resource.get(member).and_then(serde_json::Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

::tokio::task_local! {
    /// The data events the REQUEST this task is serving is holding: built as the last thing the
    /// handler that served the call does, and taken by [`DeliveringDataEvents`] once the
    /// response that answers it exists — which is the only moment the id the caller was answered
    /// under is known.
    ///
    /// A LIST, because one API call can be several data events: a call that acts on the
    /// contents of more than one resource is recorded once per resource, so a trail whose
    /// selectors admit one of them receives that record alone and learns nothing of the
    /// others. A call acting on one resource holds one record, which is the usual case.
    ///
    /// Scoped to the TASK and not to the thread, because the two sides of the hand-over belong
    /// to one REQUEST and a request is one task: the server runs its tasks on a work-stealing
    /// runtime, so the poll that takes the records is not guaranteed to be made on the thread
    /// that held them, and two requests served on one thread interleave at every await. A
    /// thread-local slot loses a record in both cases — silently, since delivery is best
    /// effort — and a task-local one cannot: the slot [`DeliveringDataEvents`] opens around the
    /// call it serves is the one that call's handler writes into, whichever thread either poll
    /// runs on.
    ///
    /// The records are TAKEN rather than read and the slot belongs to one served call, so a
    /// record can never be attributed to another: a record naming a request no caller was
    /// answered under is the very defect `requestID` exists to prevent, so it is dropped
    /// instead.
    static PENDING_DATA_EVENTS: RefCell<Vec<(ServedApiCall, SystemTime)>>;
}

/// The data events the call this task is serving holds, taken out of the slot so they are read
/// once.
///
/// Empty for a call served outside such a slot — an operation no data-event delivery wraps, a
/// handler driven by a unit test — which is a call that delivers nothing, exactly as a call
/// holding no record is.
fn taken_data_events() -> Vec<(ServedApiCall, SystemTime)> {
    PENDING_DATA_EVENTS
        .try_with(|slot| std::mem::take(&mut *slot.borrow_mut()))
        .unwrap_or_default()
}

/// Hold the data event `call`, served at `served_at`, until the response that answers it
/// exists.
///
/// Called by the handler that served the call, as the LAST thing it does. A call nothing
/// holds a record for delivers nothing, which is what an operation that is not a data event
/// does. `served_at` is the instant the call was served, which is the record's `eventTime`
/// and the minute its log file is named for — not the instant the write is made.
pub fn hold_data_event(call: ServedApiCall, served_at: SystemTime) {
    hold_data_events(vec![call], served_at);
}

/// Hold the data events `calls`, all served at `served_at`, until the response that answers
/// them exists.
///
/// The same seam [`hold_data_event`] is, for a call that is SEVERAL data events: one API call
/// that acts on the contents of more than one resource is recorded once per resource — the
/// records of a batch each naming the one resource its part of the batch acted on — so a
/// trail whose selectors name one of those resources is delivered that record and not the
/// others. Whatever this call held before is replaced, exactly as holding one record replaces
/// it.
pub fn hold_data_events(calls: Vec<ServedApiCall>, served_at: SystemTime) {
    let held: Vec<(ServedApiCall, SystemTime)> = calls
        .into_iter()
        .map(|call| (call, served_at))
        .collect();
    // A handler served outside a delivery slot holds nothing: there is no response for its
    // record to be named on, so the record is dropped rather than left where another call
    // could take it.
    let _ = PENDING_DATA_EVENTS.try_with(|slot| {
        *slot.borrow_mut() = held;
    });
}

/// What the serving SERVICE contributes to the delivery of one data event: the log files the
/// account's trails deliver it as.
///
/// Implemented once per service, on a value holding that service's engine handle — the
/// account's trail projection lives in the shared engine
/// ([`crate::management_events::ManagementEventLog::data_event_log_files`]) and a service
/// reaches engine state through its own accessor — so this module names no engine type.
pub trait DataEventDelivery: Send + Sync + 'static {
    /// The log files the account's trails deliver `call` as — served at `served_at` and
    /// answered under the request id `answered_as`.
    ///
    /// Empty is a data event nothing is delivered for: no trail of the account logs it, or
    /// this engine carries no log at all.
    fn delivered(
        &self,
        call: ServedApiCall,
        served_at: SystemTime,
        answered_as: &str,
    ) -> Vec<DeliveredLogFile>;

    /// The response as it is sent, and the ONE id it names its request by — the delivered
    /// record's `requestID`.
    ///
    /// The default is the shared rule ([`crate::query_error_envelope::named_request`]), and
    /// a service whose request ids have a FORM of its own answers this with that form's
    /// reader ([`crate::query_error_envelope::named_request_as`]) — the same reason the
    /// management recorder takes it per service
    /// ([`crate::audited_operation::AuditedService::names_the_request`]).
    fn names_the_request(&self, resp: RtResponse) -> (RtResponse, String) {
        named_request(resp)
    }
}

/// One operation served so that the data event its handler held is DELIVERED.
///
/// The OUTERMOST wrapper of such an operation: it is handed the rendered response, which is
/// the only place the id the caller was answered under can be read, and it writes the log
/// files after that response exists. Nothing about the response changes — the id is read, and
/// reported only where the renderer named none ([`named_request`]).
pub struct DeliveringDataEvents<W, S> {
    /// What serves the call.
    inner: W,
    /// The service that answers what is delivered for it.
    service: Arc<S>,
}

impl<W, S> DeliveringDataEvents<W, S> {
    /// Serve `inner` with the data events its handler holds delivered through `service`.
    pub fn new(inner: W, service: Arc<S>) -> Self {
        Self { inner, service }
    }
}

impl<W: ErasedOperation, S: DataEventDelivery> ErasedOperation for DeliveringDataEvents<W, S> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The body is [`delivering_run`], which names neither the wrapped operation's type nor
        // the service's: this `run` is compiled once per operation wrapped for delivery, in
        // every service crate, so a body held here would be one more state machine per
        // operation in the binary that links every service of this workspace.
        delivering_run(&self.inner, &*self.service, svc, req, ctx)
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The served operation's modelled schemes: delivering a record must not change which
        // credentials sign a call — an anonymous data-plane call stays anonymous.
        self.inner.auth_schemes()
    }
}

/// Serve `inner` and deliver whatever data events its handler held, through `service`.
///
/// The whole of [`DeliveringDataEvents::run`], as ONE copy for this workspace: the wrapped
/// operation arrives as the trait every layer of this framework already reaches it through and
/// the service as its own trait object, so nothing in this body names an operation type.
fn delivering_run<'r>(
    inner: &'r dyn ErasedOperation,
    service: &'r dyn DataEventDelivery,
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
) -> BoxFuture<'r, RtResponse> {
    Box::pin(async move {
        // The slot this call's own records are held in, opened around the call it serves and
        // read INSIDE it: the hand-over belongs to this request, so it travels with the task
        // serving it rather than with whichever thread happens to poll it (see
        // [`PENDING_DATA_EVENTS`]).
        let (resp, pending) = PENDING_DATA_EVENTS
            .scope(RefCell::new(Vec::new()), async move {
                let resp = inner.run(svc, req, ctx).await;
                (resp, taken_data_events())
            })
            .await;
        let (resp, answered_as) = service.names_the_request(resp);
        for (call, served_at) in pending {
            // Every write is made OUTSIDE the log's lock, after the response the caller
            // gets has been rendered, so it changes nothing about what this call answers.
            for log_file in service.delivered(call, served_at, &answered_as) {
                log_file.deliver(ctx.callback()).await;
            }
        }
        resp
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One data event a handler holds, naming the operation `event_name` served it.
    ///
    /// Only the fields an assertion below reads carry anything of their own: what this fixture
    /// is for is telling one held call from another.
    fn held_call(event_name: &str) -> ServedApiCall {
        ServedApiCall {
            event_name: event_name.to_string(),
            event_source: "events.amazonaws.com".to_string(),
            aws_region: "us-east-1".to_string(),
            read_only: false,
            access_key_id: None,
            user_name: None,
            principal_type: crate::management_events::PRINCIPAL_TYPE_IAM_USER.to_string(),
            principal_id: None,
            identity_provider: None,
            invoked_by: None,
            session: None,
            account_id: "000000000000".to_string(),
            user_agent: None,
            transport: None,
            resources: Vec::new(),
            request_parameters: serde_json::json!({}),
            response_elements: None,
            additional_event_data: None,
            error_code: None,
            error_message: None,
        }
    }

    /// One served call, as the delivery wrapper serves it: the slot for this call's own
    /// records is opened, the handler holds `held` of them, the layers between the handler and
    /// the wrapper AWAIT (which is where another call in flight is served), and the wrapper
    /// then takes what this call held.
    async fn served(event_name: &str, held: usize, yields: usize) -> Vec<String> {
        PENDING_DATA_EVENTS
            .scope(RefCell::new(Vec::new()), async move {
                let calls: Vec<ServedApiCall> = (0..held)
                    .map(|index| held_call(&format!("{event_name}-{index}")))
                    .collect();
                hold_data_events(calls, SystemTime::UNIX_EPOCH);
                for _ in 0..yields {
                    ::tokio::task::yield_now().await;
                }
                taken_data_events()
                    .into_iter()
                    .map(|(call, _)| call.event_name)
                    .collect()
            })
            .await
    }

    /// RULE: the records a call holds belong to THAT call — the hand-over is scoped to the
    /// request being served, not to the thread serving it — so calls served at the same time
    /// each have their own records delivered, whatever order the runtime polls them in.
    ///
    /// Driven on the CURRENT-THREAD runtime `#[tokio::test]` builds, where concurrent calls
    /// are all served on one thread and interleave at every await: a slot belonging to the
    /// thread would hand one call's records to another, or drop them.
    ///
    /// The rows span what the rule generalises over: how many calls are in flight at once, how
    /// many records each one holds, and how many times each call's serving yields between
    /// holding its records and the wrapper taking them.
    #[tokio::test]
    async fn the_records_a_call_holds_are_the_records_that_call_delivers() {
        for (case, calls, held, yields) in [
            ("one call holding one record", 1_usize, 1_usize, 1_usize),
            ("two calls in flight at once", 2, 1, 1),
            ("three calls, each holding several records", 3, 3, 2),
            ("four calls yielding once each", 4, 1, 1),
            ("two calls that never yield", 2, 2, 0),
        ] {
            let names: Vec<String> = (0..calls).map(|index| format!("call-{index}")).collect();
            // Each call is served as its own TASK, which is what a request is: on the
            // current-thread runtime they all run on one thread and interleave at every await.
            let serving: Vec<::tokio::task::JoinHandle<Vec<String>>> = names
                .iter()
                .map(|name| {
                    let name = name.clone();
                    ::tokio::spawn(async move { served(&name, held, yields).await })
                })
                .collect();
            let mut delivered: Vec<Vec<String>> = Vec::new();
            for handle in serving {
                delivered.push(handle.await.expect("the served call is not cancelled"));
            }
            for (name, delivered) in names.iter().zip(&delivered) {
                let expected: Vec<String> = (0..held)
                    .map(|index| format!("{name}-{index}"))
                    .collect();
                assert_eq!(
                    delivered, &expected,
                    "case {case:?}: expected {name} to deliver its own records {expected:?}, \
                     got {delivered:?}"
                );
            }
        }
    }

    /// RULE: a handler that holds a record OUTSIDE a delivery slot delivers nothing — a record
    /// no response of this emulator will be named on is dropped rather than left where another
    /// call could take it.
    #[tokio::test]
    async fn a_record_held_outside_a_served_call_is_delivered_for_nothing() {
        hold_data_event(held_call("unserved"), SystemTime::UNIX_EPOCH);
        let delivered = served("served", 1, 1).await;
        assert_eq!(
            delivered,
            vec!["served-0".to_string()],
            "case \"a record held outside a served call\": expected only the served call's own \
             record, got {delivered:?}"
        );
    }

    /// The record of one identity-pool data call, as the document writer renders it.
    fn record(resource_type: &str, event_name: &str, read_only: bool) -> serde_json::Value {
        serde_json::json!({
            "eventCategory": "Data",
            "eventSource": "cognito-identity.amazonaws.com",
            "eventName": event_name,
            "readOnly": read_only,
            "managementEvent": false,
            "resources": [{
                "accountId": "000000000000",
                "type": resource_type,
                "ARN": "arn:aws:cognito-identity:us-east-1:000000000000:identitypool/us-east-1:pool",
            }],
        })
    }

    /// One field selector stating `Equals` over `values`, which is the only operator the
    /// category, read/write and resource-type fields take.
    fn equals(field: &str, values: &[&str]) -> DataEventFieldSelector {
        DataEventFieldSelector {
            field: field.to_string(),
            equals: values.iter().map(ToString::to_string).collect(),
            ..DataEventFieldSelector::default()
        }
    }

    /// RULE: a selector admits an event when EVERY one of its field selectors does.
    #[test]
    fn a_selector_admits_an_event_only_when_every_field_selector_does() {
        let event = record("AWS::Cognito::IdentityPool", "GetId", false);
        // The rows differ along which fields the selector pins, along the values it pins them
        // to and along the operator it pins them with.
        let rows: Vec<(&str, DataEventSelector, bool)> = vec![
            (
                "the published identity-pool data selector",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals(RESOURCES_TYPE_FIELD, &["AWS::Cognito::IdentityPool"]),
                    ],
                },
                true,
            ),
            (
                "the category alone",
                DataEventSelector {
                    field_selectors: vec![equals(EVENT_CATEGORY_FIELD, &["Data"])],
                },
                true,
            ),
            (
                "the management category",
                DataEventSelector {
                    field_selectors: vec![equals(EVENT_CATEGORY_FIELD, &["Management"])],
                },
                false,
            ),
            (
                "a data selector over ANOTHER resource type",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals(RESOURCES_TYPE_FIELD, &["AWS::S3::Object"]),
                    ],
                },
                false,
            ),
            (
                "one of several types named by the same field",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals(
                            RESOURCES_TYPE_FIELD,
                            &["AWS::S3::Object", "AWS::Cognito::IdentityPool"],
                        ),
                    ],
                },
                true,
            ),
            (
                "a read-only narrowing the call does not fall in",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals(READ_ONLY_FIELD, &["true"]),
                    ],
                },
                false,
            ),
            (
                "a read-only narrowing the call falls in",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals(READ_ONLY_FIELD, &["false"]),
                    ],
                },
                true,
            ),
            (
                "an event name the call carries",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals("eventName", &["GetId"]),
                    ],
                },
                true,
            ),
            (
                "an event name excluded",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        DataEventFieldSelector {
                            field: "eventName".to_string(),
                            not_equals: vec!["GetId".to_string()],
                            ..DataEventFieldSelector::default()
                        },
                    ],
                },
                false,
            ),
            (
                "an ARN prefix the resource starts with",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        DataEventFieldSelector {
                            field: RESOURCES_ARN_FIELD.to_string(),
                            starts_with: vec!["arn:aws:cognito-identity:".to_string()],
                            ..DataEventFieldSelector::default()
                        },
                    ],
                },
                true,
            ),
            (
                "an ARN prefix the resource does not start with",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        DataEventFieldSelector {
                            field: RESOURCES_ARN_FIELD.to_string(),
                            starts_with: vec!["arn:aws:s3:::".to_string()],
                            ..DataEventFieldSelector::default()
                        },
                    ],
                },
                false,
            ),
            (
                "a field this emulator cannot match on",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals("vpcEndpointId", &["vpce-0123"]),
                    ],
                },
                false,
            ),
            (
                "no statement at all",
                DataEventSelector::default(),
                false,
            ),
        ];
        for (case, selector, expected) in rows {
            let actual = selector.admits(&event);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admits == {expected}, got {actual} for {selector:?}"
            );
        }
    }

    /// RULE: a field the record holds no value for fails every INCLUDING operator and passes
    /// every excluding one — so a selector about a resource type admits no event that acted
    /// on no resource.
    #[test]
    fn a_field_the_record_does_not_carry_admits_nothing_that_requires_it() {
        let without_resources = serde_json::json!({
            "eventCategory": "Data",
            "eventName": "GetId",
            "readOnly": false,
        });
        for (case, selector, expected) in [
            (
                "a required resource type",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        equals(RESOURCES_TYPE_FIELD, &["AWS::Cognito::IdentityPool"]),
                    ],
                },
                false,
            ),
            (
                "an excluded resource type",
                DataEventSelector {
                    field_selectors: vec![
                        equals(EVENT_CATEGORY_FIELD, &["Data"]),
                        DataEventFieldSelector {
                            field: RESOURCES_TYPE_FIELD.to_string(),
                            not_equals: vec!["AWS::S3::Object".to_string()],
                            ..DataEventFieldSelector::default()
                        },
                    ],
                },
                true,
            ),
        ] {
            let actual = selector.admits(&without_resources);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admits == {expected}, got {actual}"
            );
        }
    }
}
