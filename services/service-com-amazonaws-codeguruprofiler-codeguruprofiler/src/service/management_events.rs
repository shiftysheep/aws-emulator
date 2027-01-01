// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every control-plane call it serves is a management event of
//! `codeguru-profiler.amazonaws.com`, recorded in the account's event history where
//! CloudTrail's `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event — event history holds
//! the management calls of every service whether or not a trail exists — which makes the
//! recording a property of SERVING a call and not of any one operation. So it is not written
//! per handler: the shared wrapper ([`service_common::audited_operation`]) is handed the
//! deserialized input before the handler runs, the handler's own `Result` after, and the
//! rendered response last, and this module is only what THIS service contributes to each
//! record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was served in and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]);
//! * how its control plane CLASSIFIES a refusal for CloudTrail
//!   ([`CodeGuruProfilerAudit::recorded_refusal`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, which this model states itself ([`records_read_only`]).
//!
//! Every request this service claims for a modelled operation reaches [`audited_table`],
//! because that is the routing table its definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`]) — so no such request can be
//! served by a path that records nothing. Each row is served behind this service's own
//! refusal wording ([`super::StatedPerOperation`]), which stays OUTSIDE the audited call so
//! a record reports the operation's own input and outcome.
//!
//! The AGENT data plane this service also serves is deliberately recorded NOWHERE
//! ([`NOT_A_MANAGEMENT_EVENT`]): a profiler agent's own calls — the configuration poll and
//! the profile submission — are not control-plane activity of the account, and AWS keeps
//! them out of event history by default, so an audit reader sees the account's management
//! calls rather than one call per agent heartbeat.
//!
//! Two further kinds of answer are not records either. A call this emulator has not
//! implemented answers 501 and the wrapper drops it, because event history is the record of
//! the calls an account's APIs actually served. And a request this service refuses BEFORE it
//! was dispatched — a member outside a modelled constraint, which its own wording layer
//! ([`super::StatedPerOperation`]) answers ahead of the handler — leaves no record yet: there
//! is no typed call for the wrapper to build one from, and the hook that holds such a refusal
//! for the record ([`service_common::audited_operation::hold_refused_before_dispatch`]) is
//! not wired here. That is this service's own gap, not the tree's rule — a service whose
//! pre-dispatch gate feeds that hook does record those refusals — and it is stated here so
//! the next change to this module knows where such a record would come from.

use std::sync::Arc;

use service_common::audited_operation::{AuditedRefusal, AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{
    ErasedOperation, Operation, OperationContext, OperationRoutingTable, PreDispatchProtocol,
};

/// The `eventSource` every record of this service carries, as the model itself states it
/// (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource`:
/// `codeguru-profiler.amazonaws.com`, which is this service's endpoint prefix in
/// CloudTrail's `<prefix>.amazonaws.com` form).
pub const EVENT_SOURCE: &str = "codeguru-profiler.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` shape or member at all,
/// so nothing a request carries is withheld from its record — the test below holds that to
/// the model.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// The operations whose calls are NO management event of the account, so nothing at all is
/// recorded for one: the two calls a profiler AGENT makes against the group it reports into
/// — the configuration poll and the profile submission.
///
/// They are served exactly as before and reported nowhere: event history holds an account's
/// control-plane activity, and an agent's traffic against one group's profiling data is the
/// group's data plane rather than a change to the account's resources.
pub const NOT_A_MANAGEMENT_EVENT: [&str; 2] = ["ConfigureAgent", "PostAgentProfile"];

/// The `errorCode` this control plane hands CloudTrail for a call it refused because the
/// profiling group (or the resource inside it) the call addressed is not there — which is
/// NOT the modelled exception the caller was answered with.
///
/// AWS's own records of this API's refusals carry this classification, so a client keying a
/// lookup on `errorCode` reads the bucket the real API produces rather than the API-facing
/// shape name.
const NOT_FOUND_CLASSIFICATION: &str = "NotFoundException";

/// The modelled fault whose refusals carry [`NOT_FOUND_CLASSIFICATION`] in a record: the
/// shape every operation of this service answers for a resource that is not there
/// (`smithy_query(query="operation")` lists `ResourceNotFoundException` on all but the two
/// account-wide readers).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// Whether the record of a call to `operation` reports it as having only REPORTED state —
/// the event's `readOnly`, which is what a lookup can filter on.
///
/// MODEL-DERIVED: an operation's `@readonly` trait is the one statement of this, and it is
/// not the same as the operation's name reading like a read — this model marks
/// `SubmitFeedback` `@readonly` though it takes a document, and marks the POST-bound
/// `BatchGetFrameMetricData` `@readonly` too. The test below holds this list to the model,
/// so the two cannot drift.
pub(crate) fn records_read_only(operation: &str) -> bool {
    matches!(
        operation,
        "BatchGetFrameMetricData"
            | "DescribeProfilingGroup"
            | "GetFindingsReportAccountSummary"
            | "GetNotificationConfiguration"
            | "GetPolicy"
            | "GetProfile"
            | "GetRecommendations"
            | "ListFindingsReports"
            | "ListProfileTimes"
            | "ListProfilingGroups"
            | "ListTagsForResource"
            | "SubmitFeedback"
    )
}

/// The kind of call the shared table serves one operation as, from the model's own trait.
fn call_kind(operation: &str) -> CallKind {
    if records_read_only(operation) {
        CallKind::Reporting
    } else {
        CallKind::Mutating
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="digest")` reports that one protocol),
/// whose errors resolve their shape from the `x-amzn-errortype` header — the same value the
/// generated per-operation shim passes.
pub const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    errortype_header: true,
};

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
#[derive(Debug)]
pub struct CodeGuruProfilerAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> CodeGuruProfilerAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for CodeGuruProfilerAudit<Eng> {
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
        // What this API's own records hold of the call: everything the shared wrapper built,
        // with a refusal reported by its CLASSIFICATION alone ([`classified_refusal`]).
        let call = classified_refusal(call);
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
        // this service reads it: a profiling group is one account's in one Region, so a
        // record belongs to the Region its call was signed for.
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

    // `recorded_blob_form` is the shared recorder's default, the payload reading: every blob
    // this API declares carries the CONTENTS of a profile (the submission's `agentProfile`,
    // the served `profile`) rather than a parameter of the call, so a record reports its
    // size and never its bytes.

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_refusal(&self, refusal: AuditedRefusal<'_>) -> (String, String) {
        // This control plane hands CloudTrail its OWN classification of a refusal rather
        // than the exception the caller read, which is why this seam exists: a call refused
        // because what it addressed is not there is recorded as
        // [`NOT_FOUND_CLASSIFICATION`], whichever operation answered it. Every other
        // modelled fault is recorded under the name the caller saw, the shared default.
        let code = match refusal.error_code {
            RESOURCE_NOT_FOUND => NOT_FOUND_CLASSIFICATION,
            answered => answered,
        };
        (code.to_string(), refusal.error_message.to_string())
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// `call` with a refusal reported the way this API's records report one: the classification
/// its control plane handed CloudTrail ([`AuditedService::recorded_refusal`]) and no
/// sentence.
///
/// AWS's records of this API's refusals carry the `errorCode` alone — a reader of event
/// history learns that the call was turned away and which class it fell in, and the words the
/// caller read are the caller's. A call that was SERVED carries neither member and is left
/// exactly as it is.
fn classified_refusal(mut call: ServedApiCall) -> ServedApiCall {
    if call.error_code.is_some() {
        call.error_message = None;
    }
    call
}

/// Serve one `crate::ops::<module>::<Operation>` per line AUDITED, as the call kind the
/// model's own `@readonly` trait makes it ([`call_kind`]), behind this service's refusal
/// wording.
///
/// The audited call stays INSIDE that wording layer, and the record of the call is written by
/// the layer the table files every row behind: so the record reports the operation's own
/// input and outcome whatever the layers outside it do to the response.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind(<crate::ops::$module::$operation<Eng> as Operation>::NAME),
                |audited, _pre_dispatch| super::StatedPerOperation::new(audited),
            );
        )*
    }};
}

/// Serve one operation behind this service's refusal wording and RECORD NOTHING for it: the
/// agent data-plane calls, which are no management events ([`NOT_A_MANAGEMENT_EVENT`]).
macro_rules! unrecorded {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident ),* $(,)?
    ) => {{
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(super::StatedPerOperation::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine: the
/// control-plane calls served AUDITED, and the two agent data-plane calls served unrecorded
/// ([`NOT_A_MANAGEMENT_EVENT`]).
///
/// EVERY one is here — the 23 operations `smithy_query(query="list_operations")` lists — so
/// an operation is auditable because this service serves it and not because someone
/// remembered to add it; one this emulator has not implemented answers 501 and the wrapper
/// records nothing for it, so such an operation becomes auditable the moment it serves a
/// call. The table is what this service's definition routes from, so a key missing from it
/// would be a request this service could no longer serve at all — the test below holds the
/// membership to the model.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(CodeGuruProfilerAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        add_notification_channels::AddNotificationChannels,
        batch_get_frame_metric_data::BatchGetFrameMetricData,
        create_profiling_group::CreateProfilingGroup,
        delete_profiling_group::DeleteProfilingGroup,
        describe_profiling_group::DescribeProfilingGroup,
        get_findings_report_account_summary::GetFindingsReportAccountSummary,
        get_notification_configuration::GetNotificationConfiguration,
        get_policy::GetPolicy,
        get_profile::GetProfile,
        get_recommendations::GetRecommendations,
        list_findings_reports::ListFindingsReports,
        list_profile_times::ListProfileTimes,
        list_profiling_groups::ListProfilingGroups,
        list_tags_for_resource::ListTagsForResource,
        put_permission::PutPermission,
        remove_notification_channel::RemoveNotificationChannel,
        remove_permission::RemovePermission,
        submit_feedback::SubmitFeedback,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_profiling_group::UpdateProfilingGroup,
    );
    let mut table = table.finish();
    // The calls a profiler AGENT makes against one group's profiling data: served exactly as
    // before, recorded nowhere.
    unrecorded!(
        table, engine,
        configure_agent::ConfigureAgent,
        post_agent_profile::PostAgentProfile,
    );
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-codeguruprofiler-codeguruprofiler.json"
    );

    /// The trait the model marks an operation that only REPORTS state with.
    const READONLY_TRAIT: &str = "smithy.api#readonly";

    /// The trait the model marks a shape whose values are secret with.
    const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

    /// The member of the service shape that names the source CloudTrail stamps on this
    /// API's records.
    const EVENT_SOURCE_TRAIT: &str = "aws.api#service";

    /// This service's model as a document.
    fn model() -> ::serde_json::Value {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        ::serde_json::from_str(&model).expect("the model that generated this crate is JSON")
    }

    /// Every operation the model binds, as `(name, shape)`.
    fn operations(model: &::serde_json::Value) -> Vec<(String, ::serde_json::Value)> {
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<(String, ::serde_json::Value)> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, shape)| Some((id.rsplit('#').next()?.to_string(), shape.clone())))
            .collect();
        assert!(
            !operations.is_empty(),
            "the model binds operations; found none in {MODEL_PATH}"
        );
        operations
    }

    /// RULE held to the model over the WHOLE surface: a call is recorded as having only
    /// reported state exactly when the model marks its operation `@readonly`.
    ///
    /// The names come from the model rather than from a second hand-written list, so an
    /// operation whose trait says one thing and this recorder another fails here — which is
    /// the one way the two could drift, since neither the request nor the response says
    /// whether a call changed anything.
    #[test]
    fn the_recorded_read_only_flag_is_the_models_own_trait() {
        for (operation, shape) in operations(&model()) {
            let modelled = shape["traits"].get(READONLY_TRAIT).is_some();
            assert_eq!(
                records_read_only(&operation),
                modelled,
                "case {operation}: expected readOnly {modelled} from the model's own \
                 {READONLY_TRAIT} trait, got {}",
                records_read_only(&operation)
            );
        }
    }

    /// RULE held to the model: a record withholds exactly the members the model marks
    /// `@sensitive`. This model marks none, so its records withhold nothing — and an
    /// operation added later that DOES carry a secret fails here instead of recording it in
    /// event history.
    #[test]
    fn the_withheld_members_are_the_models_own_sensitive_shapes() {
        let model = model();
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let sensitive: Vec<&String> = shapes
            .iter()
            .filter(|(_, shape)| shape["traits"].get(SENSITIVE_TRAIT).is_some())
            .map(|(id, _)| id)
            .collect();
        assert!(
            sensitive.is_empty(),
            "the model declares sensitive shapes {sensitive:?}; the members targeting them \
             must be withheld from this service's records, and SENSITIVE_MEMBERS holds {:?}",
            SENSITIVE_MEMBERS
        );
    }

    /// RULE held to the model: the `eventSource` every record carries is the one the service
    /// shape itself states.
    #[test]
    fn the_recorded_event_source_is_the_models_own() {
        let model = model();
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let stated: Vec<String> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "service")
            .filter_map(|(_, shape)| {
                shape["traits"][EVENT_SOURCE_TRAIT]["cloudTrailEventSource"]
                    .as_str()
                    .map(ToString::to_string)
            })
            .collect();
        assert_eq!(
            stated,
            vec![EVENT_SOURCE.to_string()],
            "case eventSource: expected the model's own cloudTrailEventSource, got {stated:?}"
        );
    }

    /// RULE: every operation the model binds is SERVED from the audited table — the one
    /// table this service's definition routes from — so no request can reach a path that
    /// records nothing, and no modelled operation stops being servable.
    #[test]
    fn every_modelled_operation_is_served_from_the_audited_table() {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let table = audited_table(&engine);
        for (operation, _) in operations(&model()) {
            assert!(
                table.get(&operation).is_some(),
                "case {operation}: every modelled operation is served from the audited \
                 table; this one resolved to nothing, so a request naming it would not be \
                 served at all"
            );
        }
    }

    /// A signed-looking request header, so the router resolves this service by its SigV4
    /// credential scope the way an SDK request does — and so the Region every record below
    /// carries is the one this scope signs for. Signature verification is off in this
    /// harness, so the signature value is never checked.
    const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
         Credential=AKIDTEST/20260101/us-east-1/codeguru-profiler/aws4_request, \
         SignedHeaders=host, Signature=0000";

    /// The Region that scope signs for, which every record of these calls reports.
    const REGION: &str = "us-east-1";

    /// The access key id that scope presents, which every record reports as the caller's.
    const ACCESS_KEY_ID: &str = "AKIDTEST";

    /// The `eventType` CloudTrail stamps on a recorded API call.
    const AWS_API_CALL: &str = "AwsApiCall";

    /// The `eventCategory` CloudTrail stamps on a control-plane call's record, which is the
    /// category `LookupEvents` serves.
    const MANAGEMENT: &str = "Management";

    /// The group every call of the table below addresses.
    const GROUP: &str = "auditedGroup";

    /// What one call of the table expects of the record it leaves behind: `None` for a call
    /// that is no management event at all.
    struct Recorded {
        /// The event's `readOnly` — the model's own trait for the operation.
        read_only: bool,
        /// Members the record's `requestParameters` must carry, as the caller sent them —
        /// the WHOLE document, since a member the request left absent is left out of a
        /// record rather than recorded as null.
        parameters: ::serde_json::Value,
        /// Whether the record reports what the call ANSWERED.
        answers: bool,
        /// The classification this control plane hands CloudTrail for a refusal.
        error_code: Option<&'static str>,
    }

    /// One call of the table: what it sends, what the caller must see, and what event
    /// history must hold for it afterwards.
    struct Call {
        case: &'static str,
        /// The operation's modelled name, which is the record's `eventName`.
        operation: &'static str,
        method: &'static str,
        uri: String,
        content_type: &'static str,
        body: Vec<u8>,
        /// The HTTP status the caller must see, so no row asserts on a record of a call
        /// that was not served as expected.
        status: u16,
        recorded: Option<Recorded>,
    }

    /// The emulator, assembled the way the router assembles it: one shared engine behind the
    /// mounted service, which is also the engine the account's management-event log lives in.
    fn mounted() -> (
        Arc<::engine::InMemoryEngine>,
        ::smithy_server_runtime::MultiServiceRouter,
    ) {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = ::smithy_server_runtime::MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        (engine, router)
    }

    /// Every record the account's event history holds, oldest first, as the CloudTrail event
    /// document a lookup reports — read out of the SHARED log in the engine the service was
    /// built from, which is the one store CloudTrail's `LookupEvents` reads.
    fn records(engine: &Arc<::engine::InMemoryEngine>) -> Vec<::serde_json::Value> {
        let log = engine.state::<ManagementEventLog>();
        let held = log.lock();
        held.iter()
            .map(::service_common::management_events::ManagementEvent::to_cloudtrail_event_json)
            .collect()
    }

    /// The calls this suite drives, in order: a create, an update, a read, both agent
    /// data-plane calls, a refused read, an account-wide read and a delete — so the table
    /// spans what the rule generalises over (both read/write classes, a served call and a
    /// refused one, a call that answers a document and one that answers nothing, a call
    /// against one group and one against the account, and the data plane as the control).
    fn calls() -> Vec<Call> {
        vec![
            Call {
                case: "a create is recorded as a write carrying the members it was sent",
                operation: "CreateProfilingGroup",
                method: "POST",
                uri: "/profilingGroups?clientToken=auditedToken".to_string(),
                content_type: "application/json",
                body: ::serde_json::to_vec(&::serde_json::json!({
                    "profilingGroupName": GROUP,
                    "computePlatform": "Default",
                }))
                .expect("a serializable body"),
                status: 201,
                recorded: Some(Recorded {
                    read_only: false,
                    parameters: ::serde_json::json!({
                        "profilingGroupName": GROUP,
                        "computePlatform": "Default",
                        "clientToken": "auditedToken",
                    }),
                    answers: true,
                    error_code: None,
                }),
            },
            Call {
                case: "an update is recorded as a write carrying the configuration it sent",
                operation: "UpdateProfilingGroup",
                method: "PUT",
                uri: format!("/profilingGroups/{GROUP}"),
                content_type: "application/json",
                body: ::serde_json::to_vec(&::serde_json::json!({
                    "agentOrchestrationConfig": {"profilingEnabled": false},
                }))
                .expect("a serializable body"),
                status: 200,
                recorded: Some(Recorded {
                    read_only: false,
                    parameters: ::serde_json::json!({
                        "profilingGroupName": GROUP,
                        "agentOrchestrationConfig": {"profilingEnabled": false},
                    }),
                    answers: true,
                    error_code: None,
                }),
            },
            Call {
                case: "a describe is recorded as a read that answers nothing in the record",
                operation: "DescribeProfilingGroup",
                method: "GET",
                uri: format!("/profilingGroups/{GROUP}"),
                content_type: "application/json",
                body: Vec::new(),
                status: 200,
                recorded: Some(Recorded {
                    read_only: true,
                    parameters: ::serde_json::json!({"profilingGroupName": GROUP}),
                    answers: false,
                    error_code: None,
                }),
            },
            Call {
                case: "an agent configuration poll is recorded nowhere",
                operation: "ConfigureAgent",
                method: "POST",
                uri: format!("/profilingGroups/{GROUP}/configureAgent"),
                content_type: "application/json",
                body: b"{}".to_vec(),
                status: 200,
                recorded: None,
            },
            Call {
                case: "an agent profile submission is recorded nowhere",
                operation: "PostAgentProfile",
                method: "POST",
                uri: format!("/profilingGroups/{GROUP}/agentProfile"),
                content_type: "application/json",
                body: b"{\"start\":1600000000000}".to_vec(),
                status: 204,
                recorded: None,
            },
            Call {
                case: "a refused read is recorded with this control plane's classification",
                operation: "GetProfile",
                method: "GET",
                uri: format!("/profilingGroups/{GROUP}/profile?period=PT5M"),
                content_type: "application/json",
                body: Vec::new(),
                status: 404,
                recorded: Some(Recorded {
                    read_only: true,
                    parameters: ::serde_json::json!({
                        "profilingGroupName": GROUP,
                        "period": "PT5M",
                    }),
                    answers: false,
                    error_code: Some(NOT_FOUND_CLASSIFICATION),
                }),
            },
            Call {
                case: "an account-wide listing is recorded as a read",
                operation: "ListProfilingGroups",
                method: "GET",
                uri: "/profilingGroups".to_string(),
                content_type: "application/json",
                body: Vec::new(),
                status: 200,
                recorded: Some(Recorded {
                    read_only: true,
                    parameters: ::serde_json::json!({}),
                    answers: false,
                    error_code: None,
                }),
            },
            Call {
                case: "a delete is recorded as a write that answers nothing",
                operation: "DeleteProfilingGroup",
                method: "DELETE",
                uri: format!("/profilingGroups/{GROUP}"),
                content_type: "application/json",
                body: Vec::new(),
                status: 204,
                recorded: Some(Recorded {
                    read_only: false,
                    parameters: ::serde_json::json!({"profilingGroupName": GROUP}),
                    answers: false,
                    error_code: None,
                }),
            },
        ]
    }

    /// RULE, end to end over the router this service mounts in production: every
    /// control-plane call this front door serves lands in the account's event history as one
    /// management event of this service's `eventSource` — the operation's own name, the
    /// `AwsApiCall` type, the `Management` category, `readOnly` from the model's own trait,
    /// the Region and account the call was served for, the members the caller sent as
    /// `requestParameters`, what a mutating call answered as `responseElements`, and this
    /// control plane's own classification as `errorCode` for a refusal — while an agent
    /// data-plane call is recorded nowhere.
    #[tokio::test]
    async fn every_control_plane_call_lands_in_event_history_and_no_agent_call_does() {
        let (engine, router) = mounted();
        let mut seen = 0usize;
        let mut ids: Vec<String> = Vec::new();
        for call in calls() {
            let request = ::http::Request::builder()
                .method(call.method)
                .uri(&call.uri)
                .header("host", "codeguru-profiler.us-east-1.amazonaws.com")
                .header("authorization", AUTHORIZATION)
                .header("content-type", call.content_type)
                .body(::bytes::Bytes::from(call.body.clone()))
                .expect("a well-formed request");
            let response = router.dispatch(request).await;
            let status = response.status().as_u16();
            let body = response.into_body().to_vec();
            assert_eq!(
                status,
                call.status,
                "case {}: expected HTTP {} from {} {}, got {status} with body {:?}",
                call.case,
                call.status,
                call.method,
                call.uri,
                String::from_utf8_lossy(&body)
            );

            let held = records(&engine);
            assert_eq!(
                call.recorded.is_none(),
                NOT_A_MANAGEMENT_EVENT.contains(&call.operation),
                "case {}: a call is expected to leave no record exactly when it is one of \
                 the agent data-plane calls {NOT_A_MANAGEMENT_EVENT:?}",
                call.case
            );
            let Some(expected) = call.recorded else {
                assert_eq!(
                    held.len(),
                    seen,
                    "case {}: an agent data-plane call is no management event, so event \
                     history must hold nothing more for it; it now holds {:?}",
                    call.case,
                    held.iter()
                        .skip(seen)
                        .map(|event| event["eventName"].clone())
                        .collect::<Vec<_>>()
                );
                continue;
            };
            assert_eq!(
                held.len(),
                seen + 1,
                "case {}: a served control-plane call leaves exactly one record; event \
                 history holds {} record(s) where {} were expected",
                call.case,
                held.len(),
                seen + 1
            );
            let event = &held[seen];
            seen = held.len();
            let member = |name: &str| event.get(name).cloned().unwrap_or(::serde_json::Value::Null);
            assert_eq!(
                member("eventName"),
                ::serde_json::json!(call.operation),
                "case {}: expected eventName {}, got {:?}",
                call.case,
                call.operation,
                member("eventName")
            );
            for (name, want) in [
                ("eventSource", ::serde_json::json!(EVENT_SOURCE)),
                ("eventType", ::serde_json::json!(AWS_API_CALL)),
                ("eventCategory", ::serde_json::json!(MANAGEMENT)),
                ("awsRegion", ::serde_json::json!(REGION)),
                (
                    "recipientAccountId",
                    ::serde_json::json!(::engine::emulator_account_id()),
                ),
                ("readOnly", ::serde_json::json!(expected.read_only)),
            ] {
                assert_eq!(
                    member(name),
                    want,
                    "case {}: expected {name} {want}, got {:?}",
                    call.case,
                    member(name)
                );
            }
            assert_eq!(
                event.pointer("/userIdentity/accessKeyId").cloned(),
                Some(::serde_json::json!(ACCESS_KEY_ID)),
                "case {}: a record names the credential the call was signed with, got {:?}",
                call.case,
                event.get("userIdentity")
            );
            let parameters = member("requestParameters");
            assert_eq!(
                parameters,
                expected.parameters,
                "case {}: expected requestParameters {}, got {parameters}",
                call.case,
                expected.parameters
            );
            assert_eq!(
                member("responseElements") != ::serde_json::Value::Null,
                expected.answers,
                "case {}: expected responseElements present={}, got {:?}",
                call.case,
                expected.answers,
                member("responseElements")
            );
            match expected.error_code {
                Some(code) => {
                    assert_eq!(
                        member("errorCode"),
                        ::serde_json::json!(code),
                        "case {}: expected errorCode {code}, got {:?}",
                        call.case,
                        member("errorCode")
                    );
                    assert_eq!(
                        event.get("errorMessage"),
                        None,
                        "case {}: a record of this API's refusals carries the \
                         classification alone, got errorMessage {:?}",
                        call.case,
                        event.get("errorMessage")
                    );
                }
                None => assert_eq!(
                    event.get("errorCode"),
                    None,
                    "case {}: a served call carries no errorCode, got {:?}",
                    call.case,
                    event.get("errorCode")
                ),
            }
            let id = member("eventID")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !id.is_empty() && !ids.contains(&id),
                "case {}: every record carries an eventID of its own; got {id:?} beside {ids:?}",
                call.case
            );
            ids.push(id);
        }
        assert_eq!(
            seen,
            6,
            "case the whole table: the six control-plane calls are recorded and the two \
             agent calls are not; event history holds {:?}",
            records(&engine)
                .iter()
                .map(|event| event["eventName"].clone())
                .collect::<Vec<_>>()
        );
    }
}
