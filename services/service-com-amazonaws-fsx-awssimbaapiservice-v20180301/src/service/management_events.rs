// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: the id every answer of this service names its request by, and
//! the management event each served call is recorded as — the record CloudTrail's
//! `LookupEvents` reads, carrying that very id as its `requestID`.
//!
//! # The id an answer names its request by
//!
//! Every answer AWS sends names the request it answered, in the `x-amzn-requestid` response
//! header — a success exactly as a refusal, and an empty-bodied 200 (`TagResource`,
//! `UntagResource`, whose output shapes declare no member at all) exactly as a document. That
//! header is where an SDK reads the `RequestId` of its response metadata from, so a client
//! that cannot read it has no correlation handle on the call: nothing to log, nothing for
//! generic retry or tracing middleware to carry, and no way to find the call's own record in
//! event history. No shape of this model carries the id — `smithy_query(query="operation",
//! operation="TagResource")` reports an output with no members — so it is a property of the
//! RESPONSE and is reported on every one of them.
//!
//! The framework's `awsJson1_1` renderers write the document and no such header (`vendor/` is
//! read-only), so the id is reported by the layer each row of [`audited_table`] is served
//! behind ([`service_common::audited_operation::RecordedCall`]), through the tree's one
//! statement of that rule ([`service_common::query_error_envelope`]): the header alone for a
//! protocol with no envelope element for the id, one id per response, and a response that
//! already names its request keeps the id it has. Nothing of that is restated here.
//!
//! # The record of the same call
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: the shared wrapper
//! ([`service_common::audited_operation`]) is handed the deserialized input before the handler
//! runs, the handler's own `Result` after, and the rendered response last, and this module is
//! only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]), which the model itself states
//!   (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource`);
//! * the Region the call was served in and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]);
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it; and
//! * which operations REPORT state and which CHANGE it — the event's `readOnly`, the one fact
//!   a record cannot read off a request, stated per operation in [`audited_table`].
//!
//! The record carries as its `requestID` the id the CALLER was answered under, read off the
//! rendered response by that same layer — so a client holding a response can find the record
//! of that very call rather than guessing which record of an operation is its own.
//!
//! Every request this service claims for a modelled operation reaches that table, because it
//! is the routing table this service's definition answers with ([`AuditedDefinition`]) — so no
//! request can be served by a path that names no request id and records nothing. Each row is
//! the audited operation served behind this service's IAM gate
//! ([`super::authorization::IamAuthorized`]) and, within it, [`super::InModelledEnvelope`], so
//! a call still reaches those two layers in the order it did before and a record still reports
//! the operation's own input and outcome.
//!
//! # What is NOT recorded
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: event history is
//! the record of the calls an account's APIs actually served. Neither is a request refused
//! BEFORE it was dispatched — one the IAM gate turned away, a member outside a modelled
//! constraint, a body that does not deserialize — which is answered without the typed call a
//! record is built from ever happening. Such an answer still names its request in the header,
//! because the layer that reports the id is outside every one of those refusals.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! age, the window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{
    ErasedOperation, OperationContext, OperationRoutingTable, PreDispatchProtocol,
};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here:
/// `smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: fsx.amazonaws.com` — the same
/// `<endpointPrefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "fsx.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: every member whose target this model marks `@sensitive`.
///
/// Two string shapes carry that trait — `smithy_query(query="shape",
/// shape="DirectoryPassword,AdminPassword")` reports `sensitive: true` for both — and three
/// member names target them: the service-account password of a self-managed Active Directory
/// (`Password`, on the create configuration and on its updates), the `fsxadmin` password of an
/// FSx for NetApp ONTAP file system (`FsxAdminPassword`) and the administrative password of a
/// storage virtual machine (`SvmAdminPassword`).
///
/// The set holds MODELLED member names, so it answers for every operation and every nested
/// shape carrying a member of that name: the value on a create and the same value on the
/// matching update alike.
pub const SENSITIVE_MEMBERS: &[&str] = &["FsxAdminPassword", "Password", "SvmAdminPassword"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
#[derive(Debug)]
pub struct FsxAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> FsxAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for FsxAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition,
            // so it leaves one here instead.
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
        // this service reads it: a file system, a volume, a snapshot and a backup each live in
        // the Region their create was signed for, so a record belongs to that same Region.
        crate::state::request_region(&ctx.parts().headers)
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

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

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a call
    // to this service carries the call, its parameters and its outcome, and no resource list.

    // `names_the_request` is the shared rule as well: the id is spelled in the form almost
    // every AWS service spells it in and reported in the header alone, which is the whole of
    // the report for a protocol whose envelope has no element for it.
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `awsJson1_1` (`smithy_query(query="service_info")` reports that one
/// protocol), which is the same value the generated per-operation shim passes.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// The kind of call one row of [`audited_table`] states: `reports` for an operation that only
/// REPORTS state, `mutates` for one that CHANGES what the account holds — which is the event's
/// `readOnly`, and what a lookup can filter on.
///
/// The row's token names the shared table's own value for it ([`CallKind::Reporting`] /
/// [`CallKind::Mutating`]), so nothing about what a kind means is restated here.
macro_rules! call_kind {
    (reports) => {
        CallKind::Reporting
    };
    (mutates) => {
        CallKind::Mutating
    };
}

/// Serve one operation of this service audited, as a call of the stated kind, behind this
/// service's IAM decision ([`super::authorization::IamAuthorized`]) and, within it,
/// [`super::InModelledEnvelope`] — the two layers every request of this service reached before
/// its handler, in the same order.
///
/// The audited call stays INSIDE both, so a record reports the operation's own input and
/// outcome, and the id the caller is answered under is reported OUTSIDE both, so a refusal
/// either of them words names its request exactly as a served call's answer does.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind!($kind),
                |audited, _envelope| {
                    super::authorization::IamAuthorized::new(
                        stringify!($operation),
                        ::std::sync::Arc::clone($engine),
                        ::std::boxed::Box::new(super::InModelledEnvelope::new(audited))
                            as ::std::boxed::Box<dyn ErasedOperation>,
                    )
                },
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — all 68 the model binds (`smithy_query(query="list_operations")`) — the
/// ones this emulator has not implemented included: a stub answers 501 and the wrapper records
/// nothing for it, so an operation implemented later is auditable the moment it serves a call
/// rather than when someone remembers to add it. The
/// `no_operation_answers_a_foreign_validation_exception` test in
/// `tests/all/constraint_refusals.rs` names every operation the model declares and is what
/// catches an omission, since an operation missing from this table would be served by the
/// generated row instead — without this service's IAM gate, without its `BadRequest` envelope
/// and without a record.
///
/// The kind per row is the operation's own documented semantics, because this model marks no
/// operation `@readonly` at all (`smithy_query(query="operation",
/// operation="DescribeBackups")` reports no such trait): `reports` for the `Describe*` readers
/// and for `ListTagsForResource`, which answer what the account holds and change none of it;
/// `mutates` for every operation that creates, copies, deletes, tags, reconfigures, restores,
/// starts or cancels something the account then holds — `CancelDataRepositoryTask`,
/// `ReleaseFileSystemNfsV3Locks` and `StartMisconfiguredStateRecovery` included, since each
/// changes the resource the account holds.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(FsxAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        associate_file_system_aliases::AssociateFileSystemAliases => mutates,
        cancel_data_repository_task::CancelDataRepositoryTask => mutates,
        copy_backup::CopyBackup => mutates,
        copy_snapshot_and_update_volume::CopySnapshotAndUpdateVolume => mutates,
        create_and_attach_s3_access_point::CreateAndAttachS3AccessPoint => mutates,
        create_backup::CreateBackup => mutates,
        create_cluster_peer::CreateClusterPeer => mutates,
        create_data_repository_association::CreateDataRepositoryAssociation => mutates,
        create_data_repository_task::CreateDataRepositoryTask => mutates,
        create_file_cache::CreateFileCache => mutates,
        create_file_system::CreateFileSystem => mutates,
        create_file_system_from_backup::CreateFileSystemFromBackup => mutates,
        create_snapmirror_policy::CreateSnapmirrorPolicy => mutates,
        create_snapmirror_relationship::CreateSnapmirrorRelationship => mutates,
        create_snapshot::CreateSnapshot => mutates,
        create_snapshot_policy::CreateSnapshotPolicy => mutates,
        create_storage_virtual_machine::CreateStorageVirtualMachine => mutates,
        create_storage_virtual_machine_peer::CreateStorageVirtualMachinePeer => mutates,
        create_volume::CreateVolume => mutates,
        create_volume_from_backup::CreateVolumeFromBackup => mutates,
        delete_backup::DeleteBackup => mutates,
        delete_cluster_peer::DeleteClusterPeer => mutates,
        delete_data_repository_association::DeleteDataRepositoryAssociation => mutates,
        delete_file_cache::DeleteFileCache => mutates,
        delete_file_system::DeleteFileSystem => mutates,
        delete_snapmirror_policy::DeleteSnapmirrorPolicy => mutates,
        delete_snapmirror_relationship::DeleteSnapmirrorRelationship => mutates,
        delete_snapshot::DeleteSnapshot => mutates,
        delete_snapshot_policy::DeleteSnapshotPolicy => mutates,
        delete_storage_virtual_machine::DeleteStorageVirtualMachine => mutates,
        delete_storage_virtual_machine_peer::DeleteStorageVirtualMachinePeer => mutates,
        delete_volume::DeleteVolume => mutates,
        describe_backups::DescribeBackups => reports,
        describe_cluster_peers::DescribeClusterPeers => reports,
        describe_data_repository_associations::DescribeDataRepositoryAssociations => reports,
        describe_data_repository_tasks::DescribeDataRepositoryTasks => reports,
        describe_file_caches::DescribeFileCaches => reports,
        describe_file_system_aliases::DescribeFileSystemAliases => reports,
        describe_file_systems::DescribeFileSystems => reports,
        describe_s3_access_point_attachments::DescribeS3AccessPointAttachments => reports,
        describe_shared_vpc_configuration::DescribeSharedVpcConfiguration => reports,
        describe_snapmirror_policies::DescribeSnapmirrorPolicies => reports,
        describe_snapmirror_relationships::DescribeSnapmirrorRelationships => reports,
        describe_snapshot_policies::DescribeSnapshotPolicies => reports,
        describe_snapshots::DescribeSnapshots => reports,
        describe_storage_virtual_machine_peers::DescribeStorageVirtualMachinePeers => reports,
        describe_storage_virtual_machines::DescribeStorageVirtualMachines => reports,
        describe_volumes::DescribeVolumes => reports,
        detach_and_delete_s3_access_point::DetachAndDeleteS3AccessPoint => mutates,
        disassociate_file_system_aliases::DisassociateFileSystemAliases => mutates,
        list_tags_for_resource::ListTagsForResource => reports,
        release_file_system_nfs_v3_locks::ReleaseFileSystemNfsV3Locks => mutates,
        restore_volume_from_snapshot::RestoreVolumeFromSnapshot => mutates,
        start_misconfigured_state_recovery::StartMisconfiguredStateRecovery => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_cluster_peer::UpdateClusterPeer => mutates,
        update_data_repository_association::UpdateDataRepositoryAssociation => mutates,
        update_file_cache::UpdateFileCache => mutates,
        update_file_system::UpdateFileSystem => mutates,
        update_shared_vpc_configuration::UpdateSharedVpcConfiguration => mutates,
        update_snapmirror_policy::UpdateSnapmirrorPolicy => mutates,
        update_snapmirror_relationship::UpdateSnapmirrorRelationship => mutates,
        update_snapshot::UpdateSnapshot => mutates,
        update_snapshot_policy::UpdateSnapshotPolicy => mutates,
        update_storage_virtual_machine::UpdateStorageVirtualMachine => mutates,
        update_storage_virtual_machine_peer::UpdateStorageVirtualMachinePeer => mutates,
        update_volume::UpdateVolume => mutates,
    );
    table.finish()
}
