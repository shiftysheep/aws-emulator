// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of Amazon MQ, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it, and published from that same record onto the account's default
//! event bus while a trail of the Region is logging management calls.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: an operation that records its own call records the same facts
//! as its neighbour, and an operation nobody remembered to edit records nothing at all. The
//! shared wrapper ([`service_common::audited_operation`]) is handed the deserialized input
//! before the handler runs, the handler's own `Result` after, and the rendered response last,
//! and this module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! The table below is the one this service's definition ROUTES from
//! ([`AuditedDefinition`]), so every request that resolves a modelled operation of this
//! service is served by a path that records it.
//!
//! Two classes of call are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the
//!   wrapper, because event history is the record of the calls an account's APIs actually
//!   served; and
//! * a request refused before any handler ran — a body the modelled request walk could not
//!   read — which reached no operation to be dispatched with its parameters.
//!
//! A call on the CONTENTS of a broker (the ActiveMQ and RabbitMQ wire endpoints and the web
//! console this service also serves) names no modelled operation of this API at all: it is
//! not served through this table and nothing is recorded in event history for one.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! the age window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries, and the value the published
/// event's `source` is derived from (`aws.amazonmq`,
/// [`service_common::api_call_events::event_source_of`]).
///
/// Amazon MQ names itself `amazonmq` to CloudTrail and to EventBridge, and `mq` everywhere a
/// request is addressed and signed: the endpoint prefix, the signing name and the ARN
/// namespace this model declares (`smithy_query(query="service_info")` -> `endpointPrefix:
/// mq`) are the REQUEST's spelling, while the recorded and published spelling is the
/// service's own event source — the one an EventBridge rule written over this service's
/// control plane matches (`aws.amazonmq`, which this emulator's own catalogue of
/// AWS-published event sources also carries) and the one the model's
/// `awsService.cloudTrailEventSource` is stale against. The published name is what a
/// consumer keys on, so it is the one a record carries.
pub const EVENT_SOURCE: &str = "amazonmq.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: the CREDENTIAL MATERIAL a request hands this API.
///
/// The set is by member NAME, so it holds for every operation and every nested shape that
/// carries a member of that name — the password of a user created with a broker
/// (`User$Password`, reached through `CreateBroker$Users`), the password of one created or
/// changed afterwards (`CreateUser$Password`, `UpdateUser$Password`) and the password of the
/// LDAP service account a broker authenticates through
/// (`LdapServerMetadataInput$ServiceAccountPassword`). A value held at one of them is
/// replaced before anything is stored, so no plaintext a caller sent is retrievable from
/// event history.
///
/// This model declares no `@sensitive` member at all (no shape or member of it carries the
/// trait), so the set is the members whose VALUE is a secret the caller sent rather than one
/// read off that trait.
pub const SENSITIVE_MEMBERS: &[&str] = &["Password", "ServiceAccountPassword"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct AmazonMqAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> AmazonMqAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for AmazonMqAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by
            // definition, so it leaves one here instead.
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
        // this service reads it: a broker, a configuration and a user are one account's in
        // one Region, so a record belongs to the Region its call was signed for.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a call
    // to this service carries the call, its parameters and its outcome, and no resource list.

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="service_info")` -> the one protocol
/// `restJson1`), which is the same value the generated per-operation shim passes.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    // restJson1 is the one protocol family that resolves an error shape from
    // `x-amzn-errortype`.
    errortype_header: true,
};

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for an
/// operation that only REPORTS state, `mutates` for one that CHANGES what the account holds —
/// which is the event's `readOnly`, and what a lookup can filter on.
///
/// The kind per row names the shared table's own method for it ([`AuditedTable::reports`] /
/// [`AuditedTable::mutates`]), so nothing about what a kind means is restated here.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.$kind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists, one file
/// per operation in `src/ops/` — because the recording is the SERVICE's and not one
/// operation's; the table is what the service's definition routes from, so a key missing from
/// it would be a request this service could no longer serve at all.
///
/// This model declares no `@readonly` operation, so the kind per row is the operation's own
/// documented semantics: `reports` for the `Describe*` and `List*` readers, which answer what
/// the account holds and change none of it; `mutates` for every operation that creates,
/// deletes, tags, reboots, promotes or otherwise reconfigures something the account then
/// holds.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(AmazonMqAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        create_broker::CreateBroker => mutates,
        create_configuration::CreateConfiguration => mutates,
        create_tags::CreateTags => mutates,
        create_user::CreateUser => mutates,
        delete_broker::DeleteBroker => mutates,
        delete_configuration::DeleteConfiguration => mutates,
        delete_tags::DeleteTags => mutates,
        delete_user::DeleteUser => mutates,
        describe_broker::DescribeBroker => reports,
        describe_broker_engine_types::DescribeBrokerEngineTypes => reports,
        describe_broker_instance_options::DescribeBrokerInstanceOptions => reports,
        describe_configuration::DescribeConfiguration => reports,
        describe_configuration_revision::DescribeConfigurationRevision => reports,
        describe_shared_resources::DescribeSharedResources => reports,
        describe_user::DescribeUser => reports,
        list_brokers::ListBrokers => reports,
        list_configuration_revisions::ListConfigurationRevisions => reports,
        list_configurations::ListConfigurations => reports,
        list_tags::ListTags => reports,
        list_users::ListUsers => reports,
        promote::Promote => mutates,
        reboot_broker::RebootBroker => mutates,
        update_broker::UpdateBroker => mutates,
        update_configuration::UpdateConfiguration => mutates,
        update_user::UpdateUser => mutates,
    );
    table.finish()
}
