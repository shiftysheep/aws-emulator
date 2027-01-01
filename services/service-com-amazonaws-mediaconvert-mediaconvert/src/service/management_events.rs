// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — answered and REFUSED alike — is a
//! management event of `mediaconvert.amazonaws.com`, recorded in the account's event history
//! where CloudTrail's `LookupEvents` reads it.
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
//! * the members whose values its records WITHHOLD ([`WITHHELD_MEMBERS`], masked with
//!   [`RECORDED_MASK`]);
//! * what a REFUSED call answered, which for a MUTATING call of this service is a document its
//!   clients read the failure out of ([`super::error_envelope`]), reported as
//!   `responseElements` — and the error CODE alone for a call that only reports state, which
//!   CloudTrail records with a null `responseElements`;
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it; and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read off
//!   a request, so it is stated once in [`REPORTING_OPERATIONS`].
//!
//! Every request this service claims for a modelled operation reaches that table, because it is
//! the routing table this service's definition answers with ([`AuditedDefinition`]) and the
//! table the envelope wrapper `Service::override_operation` hands back resolves from — so no
//! request can be served by a path that records nothing.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper drops
//! it, because event history is the record of the calls an account's APIs actually served.
//! Neither is a request refused before any handler ran — a body that does not deserialize, a
//! member outside a modelled constraint — which is answered without the typed call a record is
//! built from ever happening.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! age, the window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind, RecordedAnswer};
use service_common::management_events::{
    ManagementEventLog, RecordedSession, ServedApiCall, WithheldFromRecord,
};
use smithy_server_runtime::{
    Operation, OperationContext, OperationRoutingTable, PreDispatchProtocol,
};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here:
/// `smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: mediaconvert.amazonaws.com` — the same
/// `<endpointPrefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "mediaconvert.amazonaws.com";

/// The literal this service's records carry in place of a value they withhold.
///
/// Not CloudTrail's own `HIDDEN_DUE_TO_SECURITY_REASONS`: a record of a MediaConvert call masks
/// the withheld value with three asterisks, which is what a reader of event history for this
/// service sees, so the mask is stated here beside the member set it applies to.
pub const RECORDED_MASK: &str = "***";

/// The members this service's records carry [`RECORDED_MASK`] for instead of the value the call
/// carried.
///
/// This model marks NO member `@sensitive` (nothing in `smithy-model/` carries the trait), so
/// the set is the SERVING API's own withholding rather than the model's:
///
/// * the input media LOCATION — the member a job's settings name each source file at
///   (`smithy_query(query="shape",shape="Input")` reports `FileInput`, "Specify the source file
///   for your transcoding job") — because a job's inputs are the customer content the call
///   acted on and event history is not where the path to it is read;
/// * the DATA KEY a job decrypts its inputs with
///   (`smithy_query(query="shape",shape="InputDecryptionSettings")` reports
///   `EncryptedDecryptionKey`, whose own documentation opens "Warning! Don't provide your
///   encryption key in plaintext. Your job settings could be intercepted, making your
///   encrypted content vulnerable."), because key material a caller submits belongs in no
///   record; and
/// * the DRM key an output is encrypted with
///   (`smithy_query(query="shape",shape="StaticKeyProvider")` reports `StaticKeyValue`,
///   "Relates to DRM implementation. Use a 32-character hexidecimal string to specify Key
///   Value"), for the same reason.
///
/// The set is the KEY MATERIAL a request can carry plus the content location: the other
/// credential-shaped members of this model name a credential rather than carrying one — the
/// Kantar watermark's `CredentialsSecretName` is the NAME of a Secrets Manager secret
/// (`smithy_query(query="shape",shape="KantarWatermarkSettings")`) and a key provider's `Url`
/// is a license-server address — so a record carries those as the call sent them.
///
/// The set holds MODELLED member names, so it answers for every operation and every nested
/// shape carrying a member of that name: the location inside the `settings` a job was submitted
/// with, the same location inside the `job` the call answered, and the one a job TEMPLATE
/// reports, are all masked.
pub const WITHHELD_MEMBERS: &[&str] = &["FileInput", "EncryptedDecryptionKey", "StaticKeyValue"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct MediaConvertAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> MediaConvertAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for MediaConvertAudit<Eng> {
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
        // What MediaConvert's control plane hands CloudTrail for a refusal is the error CODE
        // and the document the call answered — never a sentence of its own: the text a client
        // reads is the `message` of that document ([`super::error_envelope`]), which the record
        // reports as `responseElements`. So no record of this service carries an `errorMessage`
        // member, and a refused READ — whose record carries no `responseElements` at all,
        // because CloudTrail reports none for a call that only reports state — is recorded
        // with its code alone.
        let call = ServedApiCall {
            error_message: None,
            ..call
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard is
        // BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it — the same Region every ARN this service reports carries.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `recorded_document_form` is the shared recorder's default, CloudTrail's own
    // lower-first-letter spelling of the model: every member of this model that travels in a
    // JSON body carries that very spelling as its `@jsonName` (no `@jsonName` in
    // `smithy-model/` begins with an upper-case letter), and a member the model binds to the
    // URI or the query string carries none at all — so the one rule names every member of a
    // record as this API's own documents name it.

    fn sensitive_members(&self) -> &'static [&'static str] {
        WITHHELD_MEMBERS
    }

    fn withheld_from(&self, operation: &str) -> WithheldFromRecord<'static> {
        // The same set for every operation — a member of that name means the same thing
        // wherever this model carries it — and this service's own mask.
        let _ = operation;
        WithheldFromRecord {
            redacted: WITHHELD_MEMBERS,
            omitted: &[],
            redacted_as: Some(RECORDED_MASK),
        }
    }

    fn recorded_answer(&self, answer: RecordedAnswer<'_>) -> Option<serde_json::Value> {
        // CloudTrail records a call that only REPORTS state with a null `responseElements`,
        // whatever that call answered — so a read is recorded with its parameters and, when it
        // was refused, its error code, and nothing else. Resolved from
        // [`REPORTING_OPERATIONS`] ahead of the outcome, so the answered and the refused path
        // cannot read one operation's kind two ways.
        if call_kind(answer.operation) == CallKind::Reporting {
            return None;
        }
        if let Some(refused) = answer.refused_with {
            // A failure of this service is answered in a DOCUMENT its clients read the refusal
            // out of (`super::error_envelope`), and what the call answered is what
            // `responseElements` reports — so a refused mutating call records the envelope the
            // caller was answered in.
            return super::error_envelope::recorded_refusal(
                answer.operation,
                refused.error_code,
                refused.error_message,
            );
        }
        answer.answered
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
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="service_info")` reports that one protocol),
/// whose errors resolve their shape from the `x-amzn-errortype` header, with the media type
/// that protocol's serializer produces.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    errortype_header: true,
};

/// The operations of this service that only REPORT state: each answers what the account (or a
/// media file) holds and changes none of it, which is the event's `readOnly` and what a lookup
/// can filter on.
///
/// Stated once, by the operation's MODELLED name, because two things read it: which `readOnly`
/// each row of [`audited_table`] is served as, and whether a refused call's record carries what
/// the call answered ([`MediaConvertAudit::recorded_answer`]) — so the two cannot disagree
/// about one operation.
///
/// This model declares no `@readonly` trait (nothing in `smithy-model/` carries it), so the set
/// is each operation's own documented semantics: the `Get*` / `List*` / `Search*` / `Describe*`
/// readers, and `Probe`, which reports what a media file contains. Every other operation of
/// `smithy_query(query="list_operations")` creates, deletes, tags, reconfigures, cancels or
/// shares something the account then holds — `StartJobsQuery` included, since it hands out the
/// query `GetJobsQueryResults` then reads.
pub const REPORTING_OPERATIONS: &[&str] = &[
    "DescribeEndpoints",
    "GetJob",
    "GetJobTemplate",
    "GetJobsQueryResults",
    "GetPolicy",
    "GetPreset",
    "GetQueue",
    "ListJobTemplates",
    "ListJobs",
    "ListPresets",
    "ListQueues",
    "ListTagsForResource",
    "ListVersions",
    "Probe",
    "SearchJobs",
];

/// What the shared table serves the operation `operation` as, from [`REPORTING_OPERATIONS`].
fn call_kind(operation: &str) -> CallKind {
    if REPORTING_OPERATIONS.contains(&operation) {
        CallKind::Reporting
    } else {
        CallKind::Mutating
    }
}

/// [`call_kind`] for an operation held as its TYPE, so a row of [`audited_table`] names the kind
/// by the operation's own modelled name rather than by a second spelling of it.
fn call_kind_of<O: Operation>() -> CallKind {
    call_kind(O::NAME)
}

/// Serve one operation of this service audited, as the kind its modelled name states
/// ([`REPORTING_OPERATIONS`]).
///
/// The row is the audited operation itself: this service's response envelope is a wrapper the
/// SERVICE serves every routable request through (`super::error_envelope`), which resolves the
/// operation from this very table, so the audited call is already inside it.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.serve(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind_of::<crate::ops::$module::$operation<Eng>>(),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and served
/// behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists — the ones
/// this emulator has not implemented included: a stub answers 501 and the wrapper records
/// nothing for it, so an operation implemented later is auditable the moment it serves a call
/// rather than when someone remembers to add it.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(MediaConvertAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        associate_certificate::AssociateCertificate,
        cancel_job::CancelJob,
        create_job::CreateJob,
        create_job_template::CreateJobTemplate,
        create_preset::CreatePreset,
        create_queue::CreateQueue,
        create_resource_share::CreateResourceShare,
        delete_job_template::DeleteJobTemplate,
        delete_policy::DeletePolicy,
        delete_preset::DeletePreset,
        delete_queue::DeleteQueue,
        describe_endpoints::DescribeEndpoints,
        disassociate_certificate::DisassociateCertificate,
        get_job::GetJob,
        get_job_template::GetJobTemplate,
        get_jobs_query_results::GetJobsQueryResults,
        get_policy::GetPolicy,
        get_preset::GetPreset,
        get_queue::GetQueue,
        list_job_templates::ListJobTemplates,
        list_jobs::ListJobs,
        list_presets::ListPresets,
        list_queues::ListQueues,
        list_tags_for_resource::ListTagsForResource,
        list_versions::ListVersions,
        probe::Probe,
        put_policy::PutPolicy,
        search_jobs::SearchJobs,
        start_jobs_query::StartJobsQuery,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_job_template::UpdateJobTemplate,
        update_preset::UpdatePreset,
        update_queue::UpdateQueue,
    );
    table.finish()
}
