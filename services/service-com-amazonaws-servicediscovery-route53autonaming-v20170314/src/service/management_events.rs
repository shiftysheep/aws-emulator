// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every control-plane call it serves — served and REFUSED
//! alike — is a management event of `servicediscovery.amazonaws.com`, recorded in the
//! account's event history where CloudTrail's `LookupEvents` reads it and published onto the
//! account's default event bus while a trail of the Region is logging calls of its kind.
//!
//! Every control-plane API call of an account is a management event, which makes the
//! recording a property of SERVING a call and not of any one operation — so it is not
//! written per handler: an operation that records its own call records the same facts as its
//! neighbour, and an operation nobody remembered to edit records nothing at all. The shared
//! wrapper ([`service_common::audited_operation`]) is handed the deserialized input before
//! the handler runs, the handler's own `Result` after, and the rendered response last, and
//! this module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! The table below is the one this service's definition ROUTES from
//! ([`service_common::audited_operation::AuditedDefinition`]) and the one
//! `Service::override_operation` hands an operation back from, so every request that
//! resolves a modelled operation of this service is served by a path that records it.
//!
//! Each row stays behind the layers this service already served its operations through: the
//! one that quotes the COLLECTION a constraint clause is about, the one that applies the
//! modelled `@pattern`s the boundary validator declares and cannot, and the one that words
//! the refusals of the two operations the model hosts on an endpoint of their own
//! ([`super::submitted_collections`], which owns which operation is served through which).
//! The audited call stays INSIDE all of them, so a record reports the operation's OWN input
//! and outcome.
//!
//! # What is NOT event history here
//!
//! * A call this emulator has not implemented, which answers 501 and is dropped by the
//!   wrapper, because event history is the record of the calls an account's APIs actually
//!   served.
//! * A request refused before any handler ran — a body the modelled request walk could not
//!   read — which reached no operation to be dispatched with its parameters.
//! * The two discovery reads the model hosts on this service's own DATA endpoint
//!   ([`super::data_endpoint`]): resolving the instances registered in a namespace reads the
//!   CONTENTS of a resource the control plane already holds rather than the account's
//!   resources, which is CloudTrail's DATA class — never event history and never the
//!   management-event channel ([`service_common::data_events`]). They are filed beside the
//!   audited rows unrecorded ([`DATA_PLANE_OPERATIONS`]), so the request is still served by
//!   this one table.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and
//! by the age window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{
    ErasedOperation, Operation, OperationContext, OperationRoutingTable, PreDispatchProtocol,
};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here: `smithy_query(query="service_info")`
/// reports `awsService.cloudTrailEventSource: servicediscovery.amazonaws.com`, which is also
/// this service's endpoint prefix in the `<prefix>.amazonaws.com` form CloudTrail stamps on
/// every event — and so the `aws.servicediscovery` the default bus publishes it under.
pub const EVENT_SOURCE: &str = "servicediscovery.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` member at all — no shape
/// or member of it carries the trait — so nothing a request carries is withheld from its
/// record.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// The operations of this service that are NOT management events of the account: the two
/// discovery reads the model hosts on its own data endpoint.
///
/// A management event is a control-plane call — one that creates, configures, inspects or
/// removes a RESOURCE of the account. Resolving the instances registered in a namespace that
/// already exists reads the CONTENTS of that namespace, which is CloudTrail's data class:
/// not event history, and not the management-event channel. Named here as documentation of
/// the set [`audited_table`] files unrecorded, and read by the suite that pins it.
pub const DATA_PLANE_OPERATIONS: &[&str] = &["DiscoverInstances", "DiscoverInstancesRevision"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct CloudMapAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> CloudMapAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so
    /// a call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for CloudMapAudit<Eng> {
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
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's. The
        // guard is BOUND rather than used as a temporary: a local is released before the
        // handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: a namespace, a service and an instance are one account's in
        // one Region, so a record belongs to the Region its call was signed for.
        crate::state::request_region(ctx)
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a
    // call to this service carries the call, its parameters and its outcome, and no resource
    // list.

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in, for a
/// request served as `awsJson1_1` — the first of the two protocols
/// `smithy_query(query="service_info")` reports for this model. The awsJson families convey
/// the error type in the body's `__type` rather than in a header.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    errortype_header: false,
};

/// The same envelope for a request served as `rpcv2Cbor`, this model's other protocol.
///
/// The table is built once per protocol this service serves, from the same operations and
/// the same recorder: a call is recorded identically whichever protocol it arrived in, and
/// only the envelope its pre-dispatch failures render in differs — which is what the
/// generated per-operation shim resolves per request, and what this service must keep
/// resolving per request now that its operations are served through a wrapper.
pub const CBOR_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::RpcV2Cbor;

/// A call that only REPORTS state, as the table's rows name that kind.
const fn reports() -> CallKind {
    CallKind::Reporting
}

/// A call that CHANGES what the account holds.
const fn mutates() -> CallKind {
    CallKind::Mutating
}

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for
/// an operation that only REPORTS state, `mutates` for one that CHANGES what the account
/// holds — which is the event's `readOnly`, and what a lookup can filter on.
///
/// `$served` names which of this service's own serving layers the audited call is wrapped in
/// ([`super::submitted_collections`]), so the layer an operation was served through before
/// it was audited is the layer it is served through now.
macro_rules! audited {
    (
        $table:expr, $engine:expr, $served:ident,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _envelope| super::submitted_collections::$served(audited),
            );
        )*
    }};
}

/// File one operation of this service UNRECORDED, served through the layer it was served
/// through before: a call CloudTrail does not class as a management event of the account
/// ([`DATA_PLANE_OPERATIONS`]).
macro_rules! unrecorded {
    (
        $table:expr, $engine:expr, $served:ident,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                Box::new(super::submitted_collections::$served(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )) as Box<dyn ErasedOperation>,
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine: the
/// control-plane ones served behind the audit recorder, the two discovery reads of its data
/// endpoint filed unrecorded beside them ([`DATA_PLANE_OPERATIONS`]).
///
/// `envelope` is the protocol envelope a pre-dispatch failure renders in, which is the one
/// fact about a row that differs between the two protocols this service declares.
///
/// EVERY operation is here — the ones `smithy_query(query="list_operations")` lists — because
/// the recording is the SERVICE's and not one operation's, and because this is the table the
/// service routes from: a key missing from it would be a request this service could no longer
/// serve at all.
///
/// This model declares no `@readonly` operation, so the kind per row is the operation's own
/// documented semantics: `reports` for the `Get*` / `List*` readers, which answer what the
/// account holds and change none of it; `mutates` for every operation that creates, deletes,
/// registers, deregisters, tags or updates something the account then holds — the two
/// asynchronous creates whose work the account keeps included.
pub fn audited_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    envelope: PreDispatchProtocol<'static>,
) -> OperationRoutingTable {
    let recorder = Arc::new(CloudMapAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, envelope);
    // The operations whose model declares a BOUNDED COLLECTION member, served through the
    // layer that quotes the collection the request submitted.
    audited!(
        table, engine, quoting,
        create_http_namespace::CreateHttpNamespace => mutates,
        create_private_dns_namespace::CreatePrivateDnsNamespace => mutates,
        create_public_dns_namespace::CreatePublicDnsNamespace => mutates,
        create_service::CreateService => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_service_attributes::UpdateServiceAttributes => mutates,
    );
    // Every other operation of the control plane, served with its responses answered as this
    // service answers them and no collection pass at all.
    audited!(
        table, engine, answering,
        delete_namespace::DeleteNamespace => mutates,
        delete_service::DeleteService => mutates,
        delete_service_attributes::DeleteServiceAttributes => mutates,
        deregister_instance::DeregisterInstance => mutates,
        get_instance::GetInstance => reports,
        get_instances_health_status::GetInstancesHealthStatus => reports,
        get_namespace::GetNamespace => reports,
        get_operation::GetOperation => reports,
        get_service::GetService => reports,
        get_service_attributes::GetServiceAttributes => reports,
        list_instances::ListInstances => reports,
        list_namespaces::ListNamespaces => reports,
        list_operations::ListOperations => reports,
        list_services::ListServices => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        register_instance::RegisterInstance => mutates,
        update_http_namespace::UpdateHttpNamespace => mutates,
        update_instance_custom_health_status::UpdateInstanceCustomHealthStatus => mutates,
        update_private_dns_namespace::UpdatePrivateDnsNamespace => mutates,
        update_public_dns_namespace::UpdatePublicDnsNamespace => mutates,
        update_service::UpdateService => mutates,
    );
    let mut table = table.finish();
    // The data endpoint's own reads, served through the layer that words their constraint
    // refusals the way the validation in front of that endpoint words one, and recorded
    // nowhere for the reason the module header gives.
    unrecorded!(
        table, engine, at_the_data_endpoint,
        discover_instances::DiscoverInstances,
        discover_instances_revision::DiscoverInstancesRevision,
    );
    table
}
