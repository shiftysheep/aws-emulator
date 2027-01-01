// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is recorded as a CloudTrail event of
//! `cassandra.amazonaws.com` — a management event in the account's event history, where
//! `LookupEvents` reads it, for the calls that discover and describe a table's streams, and a
//! data event delivered to the account's trails for the calls that read a stream's contents
//! ([`super::data_events`]).
//!
//! Every API call of an account is an event, which makes the recording a property of SERVING
//! a call and not of any one operation — so it is not written per handler. The shared wrapper
//! ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs and the handler's own `Result` after, and this module is only what THIS
//! service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]) — the Amazon Keyspaces endpoint prefix, because the
//!   streams of a table are part of that service's surface and its records are the ones a
//!   reader joins a stream read to;
//! * the Region the call was served in and the account it was served for;
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it;
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`];
//! * and which of its calls are DATA events rather than management events, stated in that
//!   same table ([`super::data_events`]).
//!
//! Every request this service serves reaches that table, because it is the routing table this
//! service's definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`], nested inside this service's
//! request-id wrapper) — the same table this service's own dispatch resolves each request
//! through (`super::EmulatedService::override_operation`), so no request can be served by a
//! path that records nothing.
//!
//! Two kinds of answer are NOT records, both for the shared wrapper's own reason — event
//! history is the record of the calls an account's APIs actually SERVED:
//!
//! * a call the scaffold refused as not implemented (answered 501), which reached no handler;
//! * a request refused before any handler ran — a body that does not deserialize, a member
//!   outside a modelled constraint, an authentication refusal — which is answered without the
//!   typed call a record is built from ever happening.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    AuditedResource, ManagementEventLog, RecordedSession, ServedApiCall, SessionAuditDirectory,
};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries.
///
/// Amazon Keyspaces's own endpoint prefix in CloudTrail's `<prefix>.amazonaws.com` form, and
/// not this service's (`cassandra-streams`): a stream is a property of a Keyspaces table, the
/// calls on it are signed for the `cassandra` signing name
/// (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-keyspacesstreams-keyspacesstreams/smithy-model/com-amazonaws-keyspacesstreams-keyspacesstreams.json")`),
/// and the audit record of a stream read is the one a reader correlates with that table's
/// own.
pub const EVENT_SOURCE: &str = "cassandra.amazonaws.com";

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail reads — so it is generic over the engine type exactly as the service is.
pub struct KeyspacesStreamsAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> KeyspacesStreamsAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for KeyspacesStreamsAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in the log by definition, so it
            // leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard
        // is BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: a stream belongs to the Region of the table it follows, so
        // only that Region's streams are visible to a call signed for it.
        crate::state::request_region(ctx.parts()).unwrap_or_default()
    }

    fn served_region(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        ctx: &OperationContext<'_>,
    ) -> String {
        // A request that carries no credential scope names no Region of its own, and this
        // emulator serves every Region on one endpoint — so for such a call the Region of the
        // stream the parameters address is the Region the call was served in, a regional
        // resource being reachable in its own Region alone.
        let signed = crate::state::request_region(ctx.parts());
        signed
            .or_else(|| {
                super::data_events::data_event_resources(
                    &*self.engine,
                    operation,
                    request_parameters,
                )
                .first()
                .and_then(|resource| {
                    ::service_common::arn::parse(&resource.resource_name)
                        .map(|arn| arn.region.to_string())
                })
            })
            .unwrap_or_default()
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn resources(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        region: &str,
    ) -> Vec<AuditedResource> {
        // A MANAGEMENT call of this service names no resource: the pairs CloudTrail reports
        // in an event's `Resources` are what a lookup by `ResourceName` filters on, and a
        // record naming a resource nothing resolved would be reported as fact — so such a
        // record carries the call, its parameters and its outcome. A DATA event is the one
        // record that MUST name one, because a trail's selector is what selects it by
        // resource type and ARN ([`super::data_events`]).
        let _ = region;
        super::data_events::data_event_resources(&*self.engine, operation, request_parameters)
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        // Nothing is withheld: this model declares no `@sensitive` member, so no value of a
        // call of this service is replaced by the redaction literal.
        &[]
    }
}

/// The account's management-event log in the shared engine.
///
/// A SHARED type ([`service_common::management_events::ManagementEventLog`]) and not a field
/// of this service's own state: CloudTrail reports the management calls of every service, and
/// the service that served a call is the only one that knows it happened, so recorder and
/// reporter reach one log rather than two copies of it.
pub fn management_event_log<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ManagementEventLog>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ManagementEventLog>)
}

/// The account's SESSION directory in that same shared engine: the sessions the token service
/// minted, each keyed by the access key id it was minted under, which is what lets a record of
/// a call made with one name the session it was made by.
///
/// A SHARED type for the same reason the log is: the service that MINTS a session and the
/// services that record the calls made WITH it are not the same service.
pub fn session_audit_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<SessionAuditDirectory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<SessionAuditDirectory>)
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `awsJson1_0` (`smithy_query(query="digest")` reports that one protocol),
/// whose errors carry the fault shape in the body's `__type` rather than in a header — the
/// same value the generated per-operation shim passes, so a refusal raised ahead of a handler
/// reads exactly as it did before.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.0",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="digest")` lists — so no request can
/// be served by a path that records nothing.
///
/// The CLASS per row is CloudTrail's own: discovering and describing a table's streams is
/// control-plane work and so a MANAGEMENT event, while reading a stream's contents is a DATA
/// event — recorded in no event history and delivered only into the bucket of a trail whose
/// selectors admit it ([`super::data_events`], which states that set once and is what this
/// table reads it from).
///
/// The kind per row is the operation's own documented semantics: every operation of this
/// service REPORTS — it "returns a list of", "returns detailed information about", "returns a
/// shard iterator" or "retrieves data records" — and none of them changes a stream, which is
/// the event's `readOnly` and what a lookup can filter on.
///
/// Every row is served BEHIND the layer that states a constraint clause's value half as the
/// request carried it ([`crate::service::validation::restoring_the_submitted_value`]), because
/// that is a rule about the CLAUSE and not about one operation: a layer wrapped around some
/// rows and not others would word one operation's refusal differently from the rest. The
/// audited call stays inside it, so a record still reports the operation's own input and
/// outcome.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    use crate::service::validation::restoring_the_submitted_value;

    let recorder = Arc::new(KeyspacesStreamsAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    table.serve_behind(
        crate::ops::get_stream::GetStream::new(Arc::clone(engine)),
        CallKind::Reporting,
        |audited, _| restoring_the_submitted_value::<crate::ops::get_stream::GetStream<Eng>>(audited),
    );
    table.serve_behind(
        crate::ops::list_streams::ListStreams::new(Arc::clone(engine)),
        CallKind::Reporting,
        |audited, _| {
            restoring_the_submitted_value::<crate::ops::list_streams::ListStreams<Eng>>(audited)
        },
    );
    // This service's DATA plane: the calls that read a stream's contents, which CloudTrail
    // records as data events of the table that stream follows rather than as management
    // events of the account. The read/write kind is the call's own, exactly as above — what
    // differs is where the record goes (see [`super::data_events`]).
    let data_events = Arc::new(super::data_events::StreamDataEvents::new(Arc::clone(
        engine,
    )));
    table.serves_data_event_behind(
        crate::ops::get_records::GetRecords::new(Arc::clone(engine)),
        CallKind::Reporting,
        &data_events,
        |delivering, _| {
            restoring_the_submitted_value::<crate::ops::get_records::GetRecords<Eng>>(delivering)
        },
    );
    table.serves_data_event_behind(
        crate::ops::get_shard_iterator::GetShardIterator::new(Arc::clone(engine)),
        CallKind::Reporting,
        &data_events,
        |delivering, _| {
            restoring_the_submitted_value::<
                crate::ops::get_shard_iterator::GetShardIterator<Eng>,
            >(delivering)
        },
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::{json, Value};
    use service_common::management_events::ManagementEvent;
    use smithy_server_runtime::MultiServiceRouter;
    use std::collections::BTreeSet;

    /// The header this protocol reports the id of the request a response answers in, which an
    /// SDK surfaces as `ResponseMetadata.RequestId`.
    const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

    /// The Region the credential scope below names, which every stream here is enabled in.
    const REGION: &str = "us-east-1";

    /// A SigV4 credential scope naming this service's signing name, so the calls below are
    /// served exactly as a signed client's are. The router under test runs with
    /// authentication off, as the emulator does unless started with it on, so nothing here is
    /// verified — only the scope is read.
    const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
         Credential=emulator-test-key/20260101/us-east-1/cassandra/aws4_request, \
         SignedHeaders=host, Signature=not-verified";

    /// The `eventCategory` CloudTrail stamps on a control-plane call's record.
    const MANAGEMENT: &str = "Management";

    /// What one dispatched request answered.
    struct Answer {
        status: u16,
        request_id: Option<String>,
        body: Value,
    }

    /// The emulator under test: one shared engine, this service mounted on the production
    /// router.
    fn emulator() -> (Arc<::engine::InMemoryEngine>, MultiServiceRouter) {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        (engine, router)
    }

    /// One awsJson1_0 call, as a client addresses this service.
    async fn call(router: &MultiServiceRouter, target: &str, body: &Value) -> Answer {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("https://cassandra-streams.us-east-1.amazonaws.com/")
            .header("host", "cassandra-streams.us-east-1.amazonaws.com")
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("KeyspacesStreams.{target}"))
            .body(::bytes::Bytes::from(body.to_string()))
            .expect("the test request must build");
        let (parts, body) = router.dispatch(request).await.into_parts();
        Answer {
            status: parts.status.as_u16(),
            request_id: parts
                .headers
                .get(REQUEST_ID_HEADER)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string),
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        }
    }

    /// A stream of `table`, as the Keyspaces control plane enables one.
    fn seed_stream(engine: &::engine::InMemoryEngine, table: &str) -> String {
        let store = crate::state::service_state(engine).expect("the engine holds this state");
        let mut state = store.lock();
        state
            .enable_stream(REGION, "shop", table, "NEW_IMAGE")
            .unwrap_or_else(|| panic!("seeding shop.{table}: the stream must be enabled"))
    }

    /// The first shard `GetStream` reports for a stream.
    async fn first_shard(router: &MultiServiceRouter, stream_arn: &str) -> String {
        let answered = call(router, "GetStream", &json!({ "streamArn": stream_arn })).await;
        answered.body["shards"]
            .as_array()
            .and_then(|shards| shards.first())
            .and_then(|shard| shard["shardId"].as_str())
            .unwrap_or_else(|| panic!("GetStream must report shards, got {}", answered.body))
            .to_string()
    }

    /// The ARN of a stream of this account and Region that no table of it has: well-formed,
    /// so a request carrying it is refused for naming a stream nothing holds rather than for
    /// carrying a value no stream could have.
    fn unheld_stream() -> String {
        format!(
            "{}/stream/2026-01-01T00:00:00.000",
            crate::state::table_arn(REGION, "shop", "gone")
        )
    }

    /// Whether `id` is spelled as the lowercase 8-4-4-4-12 UUID AWS reports a request id in.
    fn is_request_id(id: &str) -> bool {
        let groups: Vec<&str> = id.split('-').collect();
        groups.len() == 5
            && groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
            && id
                .chars()
                .filter(|held| *held != '-')
                .all(|held| held.is_ascii_digit() || ('a'..='f').contains(&held))
    }

    /// Every record in the account's shared event history, as the CloudTrail event document a
    /// lookup reports.
    fn event_history(engine: &::engine::InMemoryEngine) -> Vec<Value> {
        let log = engine.state::<ManagementEventLog>();
        let held = log.lock();
        held.iter()
            .map(ManagementEvent::to_cloudtrail_event_json)
            .collect()
    }

    /// A string member of a record.
    fn at(event: &Value, pointer: &str) -> Option<String> {
        event
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// The fault shape's name an error body names itself by, without the namespace a wire
    /// `__type` may carry.
    fn shape_name(body: &Value) -> Option<String> {
        body.get("__type")
            .and_then(Value::as_str)
            .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
    }

    /// RULE: every response of this service names the request it answered in the header this
    /// protocol reports that id in, as a lowercase 8-4-4-4-12 UUID — a success, a modelled
    /// refusal, a request no modelled member could be read from and a request naming no
    /// operation alike — and no two calls are answered under one id.
    ///
    /// The rows span every operation of the service, both outcomes of each, and the two
    /// answers no operation produces at all.
    #[tokio::test]
    async fn every_response_names_the_request_it_answered() {
        let (engine, router) = emulator();
        let stream_arn = seed_stream(&engine, "orders");
        let shard_id = first_shard(&router, &stream_arn).await;
        let iterator = call(
            &router,
            "GetShardIterator",
            &json!({
                "streamArn": stream_arn,
                "shardId": shard_id,
                "shardIteratorType": "TRIM_HORIZON",
            }),
        )
        .await
        .body["shardIterator"]
            .as_str()
            .expect("GetShardIterator mints an iterator")
            .to_string();
        let unheld = unheld_stream();

        // (case, target, body, whether the call is served)
        let rows: Vec<(&str, &str, Value, bool)> = vec![
            ("an enumeration", "ListStreams", json!({}), true),
            (
                "an enumeration this service refuses",
                "ListStreams",
                json!({ "tableName": "orders" }),
                false,
            ),
            (
                "a stream read",
                "GetStream",
                json!({ "streamArn": stream_arn }),
                true,
            ),
            (
                "a stream this service does not hold",
                "GetStream",
                json!({ "streamArn": unheld }),
                false,
            ),
            (
                "an iterator minted on a shard",
                "GetShardIterator",
                json!({
                    "streamArn": stream_arn,
                    "shardId": shard_id,
                    "shardIteratorType": "TRIM_HORIZON",
                }),
                true,
            ),
            (
                "an iterator asked for on a shard the stream does not hold",
                "GetShardIterator",
                json!({
                    "streamArn": stream_arn,
                    "shardId": "shardId-00000000000000000000",
                    "shardIteratorType": "TRIM_HORIZON",
                }),
                false,
            ),
            (
                "a read of a shard",
                "GetRecords",
                json!({ "shardIterator": iterator, "maxResults": 5 }),
                true,
            ),
            (
                "a read with an iterator this service never issued",
                "GetRecords",
                json!({ "shardIterator": "ksstreams-iterator-never" }),
                false,
            ),
            (
                "a value no modelled member can be read from",
                "GetRecords",
                json!({ "shardIterator": 7 }),
                false,
            ),
            (
                "a target naming no operation of this service",
                "NoSuchOperation",
                json!({}),
                false,
            ),
        ];

        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (case, target, body, served) in rows {
            let answered = call(&router, target, &body).await;
            assert_eq!(
                answered.status == 200,
                served,
                "case {case:?}: expected the call to be {}, got HTTP {} {}",
                if served { "served" } else { "refused" },
                answered.status,
                answered.body
            );
            let Some(request_id) = answered.request_id.clone() else {
                panic!("case {case:?}: every response names the request it answered, got none");
            };
            assert!(
                is_request_id(&request_id),
                "case {case:?}: expected a lowercase 8-4-4-4-12 UUID, got {request_id:?}"
            );
            assert!(
                seen.insert(request_id.clone()),
                "case {case:?}: every call is answered under an id of its own, got {request_id:?} \
                 a second time"
            );
        }
    }

    /// RULE: a call that discovers or describes a table's streams is recorded in the account's
    /// event history as a management event of this service's `eventSource`, under the SAME id
    /// the caller was answered with, carrying the operation's name, the Region and account it
    /// was served for, its read-only kind and — when it was refused — the fault shape's name
    /// as `errorCode`; a call that reads a stream's CONTENTS is a data event and reaches event
    /// history not at all.
    ///
    /// The rows span both management operations, both outcomes of each, and both data-plane
    /// operations as the control.
    #[tokio::test]
    async fn event_history_holds_the_management_calls_under_the_answered_id() {
        let (engine, router) = emulator();
        let stream_arn = seed_stream(&engine, "orders");
        let shard_id = first_shard(&router, &stream_arn).await;
        let unheld = unheld_stream();

        // (case, target, body, whether the call is recorded in event history)
        let rows: Vec<(&str, &str, Value, bool)> = vec![
            ("an enumeration", "ListStreams", json!({}), true),
            (
                "an enumeration this service refuses",
                "ListStreams",
                json!({ "tableName": "orders" }),
                true,
            ),
            (
                "a stream read",
                "GetStream",
                json!({ "streamArn": stream_arn }),
                true,
            ),
            (
                "a stream this service does not hold",
                "GetStream",
                json!({ "streamArn": unheld }),
                true,
            ),
            (
                "an iterator minted on a shard",
                "GetShardIterator",
                json!({
                    "streamArn": stream_arn,
                    "shardId": shard_id,
                    "shardIteratorType": "TRIM_HORIZON",
                }),
                false,
            ),
            (
                "a read of a shard",
                "GetRecords",
                json!({ "shardIterator": "ksstreams-iterator-never" }),
                false,
            ),
        ];

        for (case, target, body, recorded) in rows {
            let before = event_history(&engine).len();
            let answered = call(&router, target, &body).await;
            let request_id = answered
                .request_id
                .clone()
                .unwrap_or_else(|| panic!("case {case:?}: the response names its request"));
            let history = event_history(&engine);
            let added: Vec<&Value> = history.iter().skip(before).collect();
            if !recorded {
                assert!(
                    added.is_empty(),
                    "case {case:?}: a data event never reaches event history, got {added:?}"
                );
                continue;
            }
            assert_eq!(
                added.len(),
                1,
                "case {case:?}: expected exactly one record for the call, got {added:?}"
            );
            let event = added[0];
            assert_eq!(
                at(event, "/requestID").as_deref(),
                Some(request_id.as_str()),
                "case {case:?}: the record names the request the caller was answered under, got \
                 {event}"
            );
            assert_eq!(
                at(event, "/eventName").as_deref(),
                Some(target),
                "case {case:?}: expected the operation's own name, got {event}"
            );
            assert_eq!(
                at(event, "/eventSource").as_deref(),
                Some(EVENT_SOURCE),
                "case {case:?}: expected this service's eventSource, got {event}"
            );
            assert_eq!(
                at(event, "/eventCategory").as_deref(),
                Some(MANAGEMENT),
                "case {case:?}: a control-plane call is a management event, got {event}"
            );
            assert_eq!(
                at(event, "/awsRegion").as_deref(),
                Some(REGION),
                "case {case:?}: expected the Region the call was served in, got {event}"
            );
            assert_eq!(
                at(event, "/recipientAccountId").as_deref(),
                Some(::engine::emulator_account_id()),
                "case {case:?}: expected the account the call was served for, got {event}"
            );
            assert_eq!(
                event.pointer("/readOnly"),
                Some(&json!(true)),
                "case {case:?}: every operation of this service only reports, got {event}"
            );
            assert_eq!(
                at(event, "/errorCode"),
                shape_name(&answered.body),
                "case {case:?}: expected the fault shape the caller was answered with, got \
                 {event}"
            );
        }
    }
}
