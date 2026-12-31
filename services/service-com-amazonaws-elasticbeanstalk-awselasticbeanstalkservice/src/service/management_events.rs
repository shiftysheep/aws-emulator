// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of `elasticbeanstalk.amazonaws.com`, recorded in the account's event
//! history where CloudTrail's `LookupEvents` reads it and published onto the account's
//! default event bus while a trail of the Region is logging calls of its kind.
//!
//! Every control-plane API call of an account is a management event, which makes the
//! recording a property of SERVING a call and not of any one operation — so it is not
//! written per handler here: an operation that records its own call records the same facts
//! as its neighbour, and an operation nobody remembered to edit records nothing at all. The
//! shared wrapper ([`service_common::audited_operation`]) is handed the deserialized input
//! before the handler runs, the handler's own `Result` after, and the rendered response
//! last, and this module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]);
//! * how a refusal is REPORTED to CloudTrail (`crate::scaffolded::recorded_fault`: a Query
//!   API's fault has two spellings — the shape's name, which a record carries, and the legacy
//!   `awsQueryError` code, which its envelope carries — and a fault of the shared request
//!   framework, being no shape of this API, carries no message of its own into a record); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! The table below is the one this service's definition ROUTES from
//! ([`service_common::audited_operation::AuditedDefinition`], nested inside this service's
//! own error-envelope definition), so every request that resolves a modelled operation of
//! this service is served by a path that records it — the envelope wrapper this service
//! hands back from `Service::override_operation` resolves the operation from that same
//! table.
//!
//! Each row stays behind the two layers this service already served its operations through:
//! the one that states a constraint refusal's clauses the way AWS states one
//! ([`crate::service::constraint_clauses`]) and, for the two operations whose request names
//! a KIND of environment information, the one that serves a request past the modelled
//! requirement this service does not apply
//! ([`crate::service::unapplied_environment_info_type`]). The audited call stays INSIDE
//! both, so a record reports the operation's OWN input and outcome.
//!
//! Two classes of call are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the
//!   wrapper, because event history is the record of the calls an account's APIs actually
//!   served; and
//! * a request refused before any handler ran — a body the modelled request walk could not
//!   read — which reached no operation to be dispatched with its parameters.
//!
//! An ENVIRONMENT's own traffic (the address an environment publishes, served by
//! [`crate::service::environment_plane`]) names no modelled operation of this API at all: it
//! is not served through this table and nothing is recorded in event history for one.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and
//! by the age window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedRefusal, AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here:
/// `smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: elasticbeanstalk.amazonaws.com`, which is also this
/// service's endpoint prefix in the `<prefix>.amazonaws.com` form CloudTrail stamps on every
/// event — and so the `aws.elasticbeanstalk` the default bus publishes it under.
pub const EVENT_SOURCE: &str = "elasticbeanstalk.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` member at all — no shape
/// or member of it carries the trait — so nothing a request carries is withheld from its
/// record.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct ElasticBeanstalkAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ElasticBeanstalkAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for ElasticBeanstalkAudit<Eng> {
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
        // this service reads it: an application, a version, a template and an environment
        // are one account's in one Region, so a record belongs to the Region its call was
        // signed for.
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

    // `recorded_refusal` reports the refusal the way this control plane reports one to
    // CloudTrail: the FAULT it raised, which for a fault of the shared request framework is
    // neither the legacy query code its envelope carried nor the sentence the caller read
    // (`crate::scaffolded::recorded_fault`, where both are stated beside the codes).
    fn recorded_refusal(&self, refusal: AuditedRefusal<'_>) -> (String, String) {
        let (fault, message) =
            crate::scaffolded::recorded_fault(refusal.error_code, refusal.error_message);
        (fault.to_string(), message.to_string())
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `awsQuery` (`smithy_query(query="service_info")` -> the one protocol
/// `awsQuery`, not the EC2 dialect), which is the same value the generated per-operation
/// shim passes.
const QUERY_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Query { ec2: false };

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
/// Each row is served behind the clause-stating layer this service already served every
/// modelled operation through ([`crate::service::constraint_clauses`]), with the audited
/// call INSIDE it ([`AuditedTable::serve_behind`]), so a record still reports the
/// operation's own input and outcome.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _envelope| {
                    super::constraint_clauses::stating_the_clauses::<
                        crate::ops::$module::$operation<Eng>,
                    >(::std::boxed::Box::new(audited))
                },
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists, one
/// file per operation in `src/ops/` — because the recording is the SERVICE's and not one
/// operation's; the table is what the service's definition routes from, so a key missing
/// from it would be a request this service could no longer serve at all.
///
/// This model declares no `@readonly` operation, so the kind per row is the operation's own
/// documented semantics: `reports` for the `Describe*` / `List*` readers, for the DNS
/// availability check ("Checks if the specified CNAME is available") and for the settings
/// validation ("determines whether those values are valid"), which answer what the account
/// holds and change none of it; `mutates` for every operation that creates, deletes,
/// updates, associates, tags, composes, rebuilds, restarts, swaps, terminates or otherwise
/// changes something the account then holds — the storage-location create ("Creates a bucket
/// in Amazon S3") and the environment-information REQUEST ("Initiates a request to compile
/// the specified type of information of the deployed environment", which is work the
/// environment then carries) included, while the RETRIEVE beside it only reports what that
/// request compiled.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(ElasticBeanstalkAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, QUERY_ENVELOPE);
    audited!(
        table, engine,
        abort_environment_update::AbortEnvironmentUpdate => mutates,
        apply_environment_managed_action::ApplyEnvironmentManagedAction => mutates,
        associate_environment_operations_role::AssociateEnvironmentOperationsRole => mutates,
        check_dns_availability::CheckDNSAvailability => reports,
        compose_environments::ComposeEnvironments => mutates,
        create_application::CreateApplication => mutates,
        create_application_version::CreateApplicationVersion => mutates,
        create_configuration_template::CreateConfigurationTemplate => mutates,
        create_environment::CreateEnvironment => mutates,
        create_platform_version::CreatePlatformVersion => mutates,
        create_storage_location::CreateStorageLocation => mutates,
        delete_application::DeleteApplication => mutates,
        delete_application_version::DeleteApplicationVersion => mutates,
        delete_configuration_template::DeleteConfigurationTemplate => mutates,
        delete_environment_configuration::DeleteEnvironmentConfiguration => mutates,
        delete_platform_version::DeletePlatformVersion => mutates,
        describe_account_attributes::DescribeAccountAttributes => reports,
        describe_application_versions::DescribeApplicationVersions => reports,
        describe_applications::DescribeApplications => reports,
        describe_configuration_options::DescribeConfigurationOptions => reports,
        describe_configuration_settings::DescribeConfigurationSettings => reports,
        describe_environment_health::DescribeEnvironmentHealth => reports,
        describe_environment_managed_action_history::DescribeEnvironmentManagedActionHistory
            => reports,
        describe_environment_managed_actions::DescribeEnvironmentManagedActions => reports,
        describe_environment_resources::DescribeEnvironmentResources => reports,
        describe_environments::DescribeEnvironments => reports,
        describe_events::DescribeEvents => reports,
        describe_instances_health::DescribeInstancesHealth => reports,
        describe_platform_version::DescribePlatformVersion => reports,
        disassociate_environment_operations_role::DisassociateEnvironmentOperationsRole
            => mutates,
        list_available_solution_stacks::ListAvailableSolutionStacks => reports,
        list_platform_branches::ListPlatformBranches => reports,
        list_platform_versions::ListPlatformVersions => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        rebuild_environment::RebuildEnvironment => mutates,
        restart_app_server::RestartAppServer => mutates,
        swap_environment_cnam_es::SwapEnvironmentCNAMEs => mutates,
        terminate_environment::TerminateEnvironment => mutates,
        update_application::UpdateApplication => mutates,
        update_application_resource_lifecycle::UpdateApplicationResourceLifecycle => mutates,
        update_application_version::UpdateApplicationVersion => mutates,
        update_configuration_template::UpdateConfigurationTemplate => mutates,
        update_environment::UpdateEnvironment => mutates,
        update_tags_for_resource::UpdateTagsForResource => mutates,
        validate_configuration_settings::ValidateConfigurationSettings => reports,
    );
    // The two operations whose request names a KIND of environment information are served
    // through the layer that stands in FRONT of the framework's constraint walk, for the
    // reason that module gives — with the audited call inside it, exactly as every row above
    // keeps the audited call inside the clause-stating layer.
    table.serve_behind(
        crate::ops::request_environment_info::RequestEnvironmentInfo::new(Arc::clone(engine)),
        mutates(),
        |audited, _envelope| super::unapplied_environment_info_type::serving(audited),
    );
    table.serve_behind(
        crate::ops::retrieve_environment_info::RetrieveEnvironmentInfo::new(Arc::clone(engine)),
        reports(),
        |audited, _envelope| super::unapplied_environment_info_type::serving(audited),
    );
    table.finish()
}
