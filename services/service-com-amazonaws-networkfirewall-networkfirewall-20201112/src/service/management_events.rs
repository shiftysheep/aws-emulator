// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves is a management event of this service's
//! own event source, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it — and the id the record names its request by is the id the CALLER
//! was answered under.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists — which makes the recording
//! a property of SERVING a call and not of any one operation. So it is not written per
//! handler: the shared wrapper ([`service_common::audited_operation`]) is handed the
//! deserialized input before the handler runs, the handler's own `Result` after, and the
//! rendered response last, and this module is only what THIS service contributes to each
//! record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was served in and the account it was served for;
//! * the session a call's temporary credential belongs to, so a call made with a role session
//!   is attributed to that session and to the role that issued it;
//! * which values its records withhold ([`SENSITIVE_MEMBERS`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, stated per row where the table is built ([`audited_table`]).
//!
//! Every request this service claims for a modelled operation reaches that table, because it
//! is the routing table this service's definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`], nested inside this service's
//! request-id wrapper) — so no such request can be served by a path that records nothing, and
//! the layer this service serves every operation behind (`super::served_operation`) resolves
//! the operation out of that same table.
//!
//! The id each record carries as its `requestID` is the id the CALLER was answered under: the
//! shared wrapper names the request on the rendered response and writes that same value, so a
//! client holding a response finds the record of that very call.
//!
//! Two kinds of answer are NOT records, both for the shared wrapper's own reason — event
//! history is the record of the calls an account's APIs actually SERVED:
//!
//! * a call the scaffold refused as not implemented (answered 501), which reached no handler;
//! * a request refused before any handler ran — a body that does not deserialize, a member
//!   outside a modelled constraint — which is answered without the typed call a record is
//!   built from ever happening. Such a response still names its request: this service reports
//!   the id on every response, whichever layer rendered it (see `crate::service`).

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries: this service's endpoint prefix
/// (`smithy_query(query="service_info")` -> `endpointPrefix`/`sigv4Name`/`arnNamespace`:
/// `network-firewall`) in the `<prefix>.amazonaws.com` form CloudTrail stamps on an event.
///
/// Not the model's own `cloudTrailEventSource` member, which this model ships spelled without
/// the hyphen (`smithy_query(query="service_info")` reports `networkfirewall.amazonaws.com`):
/// the events this API's calls actually produce name the endpoint prefix, which is the
/// spelling every other identifier of this service — its signing name, its ARN namespace and
/// its endpoint — agrees on.
pub const EVENT_SOURCE: &str = "network-firewall.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: NONE. This model declares no `@sensitive` member at all — no shape
/// or member of it carries the trait — so nothing a request carries is withheld from its
/// record.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service's own RPC envelope, `awsJson1_0` (`smithy_query(query="service_info")` reports it
/// first of this model's protocols), whose errors carry the fault shape in the body's
/// `__type` rather than in a header — the same values the generated per-operation shim
/// passes, so a refusal raised ahead of a handler reads exactly as it did before.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.0",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
#[derive(Debug)]
pub struct NetworkFirewallAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> NetworkFirewallAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for NetworkFirewallAudit<Eng> {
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
        // this service reads it: a firewall, a policy and a rule group are each one account's
        // in one Region, so a record belongs to the Region its call was signed for.
        crate::state::request_region(ctx)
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
    // resolved would be reported to a lookup by `ResourceName` as fact — a request carries the
    // identifier a caller WROTE, which the record already states in its parameters. So a
    // record of a call to this service carries the call, its parameters and its outcome.
}

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for
/// an operation that only REPORTS state, `mutates` for one that CHANGES the account's
/// resources — which is the event's `readOnly`, and what a lookup can filter on.
///
/// The kind per row names the shared table's own method for it
/// ([`AuditedTable::reports`] / [`AuditedTable::mutates`]), so nothing about what a kind
/// means is restated here.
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
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists — the
/// ones this emulator has not implemented included: this table REPLACES the generated one, so
/// an operation left out of it would stop resolving, and a stub listed here answers 501 with
/// the wrapper recording nothing for it, so an operation implemented later is auditable the
/// moment it serves a call rather than when someone remembers to add it. The suite below
/// holds the table to the model, so the two cannot drift.
///
/// The KIND of each row is the operation's own documented semantics, because this model
/// declares no `@readonly` trait on any operation (`smithy_query(query="operation")` reports
/// none): the calls that only describe or list state report it, and everything that accepts,
/// associates, creates, deletes, disassociates, puts, rejects, starts, tags, untags or
/// updates a resource changes it.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(NetworkFirewallAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        accept_network_firewall_transit_gateway_attachment::AcceptNetworkFirewallTransitGatewayAttachment => mutates,
        associate_availability_zones::AssociateAvailabilityZones => mutates,
        associate_firewall_policy::AssociateFirewallPolicy => mutates,
        associate_subnets::AssociateSubnets => mutates,
        create_container_association::CreateContainerAssociation => mutates,
        create_firewall::CreateFirewall => mutates,
        create_firewall_policy::CreateFirewallPolicy => mutates,
        create_firewall_policy_v2::CreateFirewallPolicyV2 => mutates,
        create_rule_group::CreateRuleGroup => mutates,
        create_tls_inspection_configuration::CreateTLSInspectionConfiguration => mutates,
        create_vpc_endpoint_association::CreateVpcEndpointAssociation => mutates,
        delete_container_association::DeleteContainerAssociation => mutates,
        delete_firewall::DeleteFirewall => mutates,
        delete_firewall_policy::DeleteFirewallPolicy => mutates,
        delete_firewall_policy_v2::DeleteFirewallPolicyV2 => mutates,
        delete_network_firewall_transit_gateway_attachment::DeleteNetworkFirewallTransitGatewayAttachment => mutates,
        delete_proxy::DeleteProxy => mutates,
        delete_resource_policy::DeleteResourcePolicy => mutates,
        delete_rule_group::DeleteRuleGroup => mutates,
        delete_tls_inspection_configuration::DeleteTLSInspectionConfiguration => mutates,
        delete_vpc_endpoint_association::DeleteVpcEndpointAssociation => mutates,
        describe_container_association::DescribeContainerAssociation => reports,
        describe_firewall::DescribeFirewall => reports,
        describe_firewall_metadata::DescribeFirewallMetadata => reports,
        describe_firewall_policy::DescribeFirewallPolicy => reports,
        describe_firewall_policy_v2::DescribeFirewallPolicyV2 => reports,
        describe_flow_operation::DescribeFlowOperation => reports,
        describe_logging_configuration::DescribeLoggingConfiguration => reports,
        describe_proxy::DescribeProxy => reports,
        describe_resource_policy::DescribeResourcePolicy => reports,
        describe_rule_group::DescribeRuleGroup => reports,
        describe_rule_group_metadata::DescribeRuleGroupMetadata => reports,
        describe_rule_group_summary::DescribeRuleGroupSummary => reports,
        describe_tls_inspection_configuration::DescribeTLSInspectionConfiguration => reports,
        describe_vpc_endpoint_association::DescribeVpcEndpointAssociation => reports,
        disassociate_availability_zones::DisassociateAvailabilityZones => mutates,
        disassociate_subnets::DisassociateSubnets => mutates,
        get_analysis_report_results::GetAnalysisReportResults => reports,
        list_analysis_reports::ListAnalysisReports => reports,
        list_container_associations::ListContainerAssociations => reports,
        list_context_stores::ListContextStores => reports,
        list_firewall_policies::ListFirewallPolicies => reports,
        list_firewall_policies_v2::ListFirewallPoliciesV2 => reports,
        list_firewalls::ListFirewalls => reports,
        list_flow_operation_results::ListFlowOperationResults => reports,
        list_flow_operations::ListFlowOperations => reports,
        list_resources_in_context_store::ListResourcesInContextStore => reports,
        list_rule_groups::ListRuleGroups => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        list_tls_inspection_configurations::ListTLSInspectionConfigurations => reports,
        list_vpc_endpoint_associations::ListVpcEndpointAssociations => reports,
        put_resource_policy::PutResourcePolicy => mutates,
        reject_network_firewall_transit_gateway_attachment::RejectNetworkFirewallTransitGatewayAttachment => mutates,
        start_analysis_report::StartAnalysisReport => mutates,
        start_flow_capture::StartFlowCapture => mutates,
        start_flow_flush::StartFlowFlush => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_availability_zone_change_protection::UpdateAvailabilityZoneChangeProtection => mutates,
        update_container_association::UpdateContainerAssociation => mutates,
        update_firewall_analysis_settings::UpdateFirewallAnalysisSettings => mutates,
        update_firewall_delete_protection::UpdateFirewallDeleteProtection => mutates,
        update_firewall_description::UpdateFirewallDescription => mutates,
        update_firewall_encryption_configuration::UpdateFirewallEncryptionConfiguration => mutates,
        update_firewall_policy::UpdateFirewallPolicy => mutates,
        update_firewall_policy_change_protection::UpdateFirewallPolicyChangeProtection => mutates,
        update_firewall_policy_v2::UpdateFirewallPolicyV2 => mutates,
        update_logging_configuration::UpdateLoggingConfiguration => mutates,
        update_proxy_settings::UpdateProxySettings => mutates,
        update_rule_group::UpdateRuleGroup => mutates,
        update_subnet_change_protection::UpdateSubnetChangeProtection => mutates,
        update_tls_inspection_configuration::UpdateTLSInspectionConfiguration => mutates,
    );
    table.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: no non-test build needs it.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-networkfirewall-networkfirewall-20201112.json"
    );

    /// Every operation name the model binds.
    fn modelled_operations() -> Vec<String> {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .clone();
        let operations: Vec<String> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next().map(str::to_string))
            .collect();
        assert!(
            !operations.is_empty(),
            "the model binds operations; found none in {MODEL_PATH}"
        );
        operations
    }

    /// RULE held to the model over the WHOLE surface: every operation this service serves is
    /// served through the audited table, so no call of this API can be answered by a path that
    /// records nothing.
    ///
    /// The table REPLACES the generated routing table, so an operation missing from it would
    /// also stop resolving altogether — which is why the names come from the model rather than
    /// from a second hand-written list.
    #[test]
    fn every_modelled_operation_is_served_audited() {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let table = audited_table(&engine);
        for operation in modelled_operations() {
            assert!(
                table.get(&operation).is_some(),
                "case {operation}: expected the audited table to serve it, got no row"
            );
        }
    }
}
