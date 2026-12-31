// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is a management event of
//! `route53.amazonaws.com`, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it — and, while a trail of the account is logging, published onto
//! the account's default EventBridge bus as `AWS API Call via CloudTrail` (the shared
//! fan-out's rule: [`service_common::api_call_events`]).
//!
//! Every control-plane call of an account is a management event — read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: an operation that records its own call records the same facts
//! as its neighbour, and an operation nobody remembered to edit records nothing at all. The
//! shared wrapper ([`service_common::audited_operation`]) is handed the deserialized input
//! before the handler runs, the handler's own `Result` after, and the rendered response last;
//! this module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region its records are filed in ([`EVENT_REGION`]) and the account they belong to;
//! * the id the CALLER was answered under, which this endpoint decides before the walk begins
//!   ([`super::request_correlation`]) rather than on the way out; and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! Every request this service serves reaches that table, because it is the routing table this
//! service's definition answers with ([`AuditedDefinition`], nested inside this service's own
//! authentication-refusal and error-envelope definition) — so no request can be served by a
//! path that records nothing.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper
//! drops it, because event history is the record of the calls an account's APIs actually
//! served.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    ManagementEventLog, RecordedSession, ServedApiCall, SessionAuditDirectory,
};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries, which is the one the model itself
/// states for it (`smithy_query(query="service_info")` ->
/// `awsService.cloudTrailEventSource: route53.amazonaws.com`).
pub const EVENT_SOURCE: &str = "route53.amazonaws.com";

/// The Region this service's records are filed in.
///
/// Route 53 is a GLOBAL service — the hosted zones, health checks and traffic policies it
/// holds belong to the account rather than to a Region — so a record of one of its calls does
/// not report the Region a client happened to sign for: the account's Route 53 calls are all
/// recorded in the partition's leader Region, which is where a lookup over Route 53's event
/// history is made and where a rule matching its API-call events has to live
/// ([`service_common::management_events::PARTITION_LEADER_REGION`]).
pub const EVENT_REGION: &str = service_common::management_events::PARTITION_LEADER_REGION;

/// The XML namespace this service's documents carry, as the model states it
/// (`smithy_query(query="service_info")` -> `xmlNamespace.uri`): the namespace the framework
/// renders a PRE-DISPATCH failure of an audited operation in, which is the same envelope the
/// generated per-operation shim renders one in.
const XML_NAMESPACE: &str = "https://route53.amazonaws.com/doc/2013-04-01/";

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail reads — so it is generic over the engine type exactly as the service is.
pub struct Route53Audit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> Route53Audit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for Route53Audit<Eng> {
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
        // The guard is BOUND rather than used as a temporary: a local is released before the
        // handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session: the shared store the minting service wrote it to.
        session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // NOT the Region the request was signed for: this service is global, so every record
        // of it is filed in one Region (see [`EVENT_REGION`]).
        let _ = ctx;
        EVENT_REGION.to_string()
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and the resource a Route 53 call addresses
    // is named by an id this service minted — which a create's request carries nothing of — so
    // a record carries the call, its parameters and its outcome rather than a resource built
    // from a caller reference alone.

    fn sensitive_members(&self) -> &'static [&'static str] {
        // This model declares no `@sensitive` member at all, so no value a Route 53 request or
        // answer carries is withheld from its record.
        &[]
    }

    fn names_the_request(&self, resp: ::aws_smithy_runtime_api::http::Response) -> (
        ::aws_smithy_runtime_api::http::Response,
        String,
    ) {
        // The id this endpoint DECIDED the request would be answered under, rather than one
        // read back off the rendered response: every Route 53 answer names its request in the
        // header and in the `<ErrorResponse>` envelope, and both are written by the seam
        // OUTSIDE this recorder ([`super::envelope::finished`]) — so a reader here would find
        // a response that names no request yet and report an id no caller ever saw. The same
        // value is also what a submitted change batch is recorded under
        // (`ChangeBatchSummary$RequestId`), which is the join key between a change, its
        // history summary and this record.
        match super::request_correlation::served_request_id() {
            Some(answered_as) => (resp, answered_as),
            // Outside such a scope nothing has decided an id, so the shared rule mints and
            // states one exactly as it does for every other service.
            None => ::service_common::query_error_envelope::named_request(resp),
        }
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
/// service speaks `restXml` with the wrapped error document, carrying its own
/// `@xmlNamespace` ([`XML_NAMESPACE`]).
const RESTXML_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::RestXml {
    xml_namespace: Some(XML_NAMESPACE),
    no_error_wrapping: false,
};

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for an
/// operation that only REPORTS state, `mutates` for one that CHANGES the account's resources —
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

/// Serve one operation of this service audited exactly as [`audited`] does, with the audited
/// call itself served behind the decimal renderer
/// ([`super::decimal_floats::rendering_decimals`]) — the rows whose MODELLED OUTPUT can reach
/// a floating-point member, which AWS's XML wire writes with a fractional part.
///
/// The kind is named as the shared table's own [`CallKind`] here rather than as the method
/// per kind, because the wrapping goes through one entry point
/// ([`AuditedTable::serve_behind`]) that takes the kind as a value; what a kind MEANS is still
/// the shared table's and is not restated.
macro_rules! audited_rendering_decimals {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                CallKind::$kind,
                super::decimal_floats::rendering_decimals,
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here, the ones this emulator has not implemented included: a stub answers 501
/// and the wrapper records nothing for it, so an operation implemented later is auditable the
/// moment it serves a call rather than when someone remembers to add it.
///
/// The kind per row is the operation's own semantics: `reports` for the `Get*` / `List*`
/// readers and for `TestDNSAnswer`, which answers what one of a zone's name servers would
/// reply to a query and changes nothing the account then holds; `mutates` for every operation
/// that creates, changes, activates, associates, tags, enables or removes something the
/// account then holds.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(Route53Audit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTXML_ENVELOPE);
    audited!(
        table, engine,
        activate_key_signing_key::ActivateKeySigningKey => mutates,
        associate_vpc_with_hosted_zone::AssociateVPCWithHostedZone => mutates,
        change_cidr_collection::ChangeCidrCollection => mutates,
        change_resource_record_sets::ChangeResourceRecordSets => mutates,
        change_tags_for_resource::ChangeTagsForResource => mutates,
        create_cidr_collection::CreateCidrCollection => mutates,
        create_health_check_source::CreateHealthCheckSource => mutates,
        create_hosted_zone::CreateHostedZone => mutates,
        create_key_signing_key::CreateKeySigningKey => mutates,
        create_query_logging_config::CreateQueryLoggingConfig => mutates,
        create_resource_record_set_protections::CreateResourceRecordSetProtections => mutates,
        create_reusable_delegation_set::CreateReusableDelegationSet => mutates,
        create_traffic_policy::CreateTrafficPolicy => mutates,
        create_traffic_policy_instance::CreateTrafficPolicyInstance => mutates,
        create_traffic_policy_version::CreateTrafficPolicyVersion => mutates,
        create_vpc_association_authorization::CreateVPCAssociationAuthorization => mutates,
        deactivate_key_signing_key::DeactivateKeySigningKey => mutates,
        delete_cidr_collection::DeleteCidrCollection => mutates,
        delete_health_check::DeleteHealthCheck => mutates,
        delete_health_check_source::DeleteHealthCheckSource => mutates,
        delete_hosted_zone::DeleteHostedZone => mutates,
        delete_key_signing_key::DeleteKeySigningKey => mutates,
        delete_query_logging_config::DeleteQueryLoggingConfig => mutates,
        delete_resource_record_set_protections::DeleteResourceRecordSetProtections => mutates,
        delete_reusable_delegation_set::DeleteReusableDelegationSet => mutates,
        delete_traffic_policy::DeleteTrafficPolicy => mutates,
        delete_traffic_policy_instance::DeleteTrafficPolicyInstance => mutates,
        delete_vpc_association_authorization::DeleteVPCAssociationAuthorization => mutates,
        disable_hosted_zone_dnssec::DisableHostedZoneDNSSEC => mutates,
        disassociate_vpc_from_hosted_zone::DisassociateVPCFromHostedZone => mutates,
        enable_hosted_zone_dnssec::EnableHostedZoneDNSSEC => mutates,
        get_account_limit::GetAccountLimit => reports,
        get_change::GetChange => reports,
        get_checker_ip_ranges::GetCheckerIpRanges => reports,
        get_dnssec::GetDNSSEC => reports,
        get_geo_location::GetGeoLocation => reports,
        get_health_check_count::GetHealthCheckCount => reports,
        get_health_check_last_failure_reason::GetHealthCheckLastFailureReason => reports,
        get_health_check_source::GetHealthCheckSource => reports,
        get_health_check_status::GetHealthCheckStatus => reports,
        get_hosted_zone::GetHostedZone => reports,
        get_hosted_zone_change_batch::GetHostedZoneChangeBatch => reports,
        get_hosted_zone_count::GetHostedZoneCount => reports,
        get_hosted_zone_limit::GetHostedZoneLimit => reports,
        get_query_logging_config::GetQueryLoggingConfig => reports,
        get_reusable_delegation_set::GetReusableDelegationSet => reports,
        get_reusable_delegation_set_limit::GetReusableDelegationSetLimit => reports,
        get_traffic_policy::GetTrafficPolicy => reports,
        get_traffic_policy_instance::GetTrafficPolicyInstance => reports,
        get_traffic_policy_instance_count::GetTrafficPolicyInstanceCount => reports,
        list_cidr_blocks::ListCidrBlocks => reports,
        list_cidr_collections::ListCidrCollections => reports,
        list_cidr_locations::ListCidrLocations => reports,
        list_geo_locations::ListGeoLocations => reports,
        list_health_check_sources::ListHealthCheckSources => reports,
        list_hosted_zone_change_batches::ListHostedZoneChangeBatches => reports,
        list_hosted_zones::ListHostedZones => reports,
        list_hosted_zones_by_name::ListHostedZonesByName => reports,
        list_hosted_zones_by_vpc::ListHostedZonesByVPC => reports,
        list_query_logging_configs::ListQueryLoggingConfigs => reports,
        list_resource_record_set_changes::ListResourceRecordSetChanges => reports,
        list_resource_record_set_protections::ListResourceRecordSetProtections => reports,
        list_resource_record_sets::ListResourceRecordSets => reports,
        list_reusable_delegation_sets::ListReusableDelegationSets => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        list_tags_for_resources::ListTagsForResources => reports,
        list_traffic_policies::ListTrafficPolicies => reports,
        list_traffic_policy_instances::ListTrafficPolicyInstances => reports,
        list_traffic_policy_instances_by_hosted_zone::ListTrafficPolicyInstancesByHostedZone
            => reports,
        list_traffic_policy_instances_by_policy::ListTrafficPolicyInstancesByPolicy => reports,
        list_traffic_policy_versions::ListTrafficPolicyVersions => reports,
        list_vpc_association_authorizations::ListVPCAssociationAuthorizations => reports,
        test_dns_answer::TestDNSAnswer => reports,
        update_hosted_zone_comment::UpdateHostedZoneComment => mutates,
        update_hosted_zone_features::UpdateHostedZoneFeatures => mutates,
        update_hosted_zone_tier::UpdateHostedZoneTier => mutates,
        update_traffic_policy_comment::UpdateTrafficPolicyComment => mutates,
        update_traffic_policy_instance::UpdateTrafficPolicyInstance => mutates,
    );
    // The rows whose output carries a `HealthCheck`, and so can reach this model's one
    // floating-point member (`CloudWatchAlarmConfiguration$Threshold`): each is served
    // audited exactly as the rows above are, with that member written as the decimal AWS's
    // XML wire carries (see [`super::decimal_floats`]).
    audited_rendering_decimals!(
        table, engine,
        create_health_check::CreateHealthCheck => Mutating,
        get_health_check::GetHealthCheck => Reporting,
        list_health_checks::ListHealthChecks => Reporting,
        list_health_checks_by_source::ListHealthChecksBySource => Reporting,
        update_health_check::UpdateHealthCheck => Mutating,
    );
    table.finish()
}
