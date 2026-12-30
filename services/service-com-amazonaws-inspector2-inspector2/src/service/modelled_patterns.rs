// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern`s of this model held to the WHOLE value, applied before any
//! handler of this service runs.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value the expression does not
//! account for END TO END is refused `ValidationException` (HTTP 400) naming that member and
//! quoting the expression, before any state this service holds is looked at — so a malformed
//! value never reaches the store and is never answered as a lookup failure instead, which is a
//! different error class and a different status.
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate and SEARCHES
//! the value with it, which is what a Smithy `@pattern` states; the validator in front of this
//! service MATCHES the whole value instead, so a value only a part of which matches an
//! expression the model wrote without anchors was admitted here and refused there. It also
//! treats an expression that crate cannot compile as satisfied, so a member whose expression
//! carries a look-around reached no request at all. Both are the same gap — an expression the
//! boundary declares and does not apply the way this service applies it — and both are closed
//! by the tree's one statement of this rule
//! (`::service_common::unapplied_patterns::unapplied_violations_over_whole_values`), which this
//! module calls.
//!
//! Neither a member nor an expression is named here: which positions of an operation's input
//! carry an expression is read off that operation's own input schema, and the CHECK is the
//! model's own expression text. So the requirement reaches a request for whatever member of
//! whatever operation declares one, and a model refresh needs no edit here.
//!
//! What is this service's OWN, and all that lives here: the words such a refusal is stated in,
//! which are [`super::validation`]'s — the one envelope every constraint refusal of this
//! service is carried in — so a clause about one member reads the same whichever walk found
//! it. The clauses about ONE member keep the order the framework's own leaf walk collected
//! them in, which is the order this service already states two clauses about one value in.
//!
//! # Why a wrapper
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so an expression cannot be applied there: it has to be applied
//! to the REQUEST, against the input schema of the operation the request named. A
//! per-operation wrapper has both, which is why this is one.
//!
//! Every operation of this service is served behind it, because which of them declare such an
//! expression is read off their input schemas rather than listed anywhere. A request the
//! wrapper does not refuse is served by exactly the operation the generated table names, so
//! every status, shape and message this service answers with is unchanged.
//!
//! # The other thing a wrapper has, and the walk does not: the operation
//!
//! Two more readings of a request need the operation that was called, and are taken here for
//! the same reason the expressions are:
//!
//! * a member the model declares `@uniqueItems` is a SET, so the request this wrapper serves
//!   is the one its body states with each element of such a member once
//!   ([`super::unique_item_sets`]) — read off that operation's own input schema;
//! * the constraint set a clause nests for a collection member is the set THAT member's
//!   element shape declares, looked up on the input schema of the operation that was called
//!   rather than across every operation of the service, where two operations binding one
//!   member name to different element shapes leave the set unknown. That is why EVERY
//!   constraint refusal of this service is worded here — the ones the boundary applies as
//!   well as the ones it declares and applies differently — and not only the second class:
//!   the words are the same ([`super::validation`] states them once), and the member set they
//!   are stated over is the one the request's own operation declares.

use std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::Violation;
use ::service_common::front_door::worded_rejection;
use ::service_common::unapplied_patterns::{
    stated_together_keeping_clause_order, unapplied_violations_over_whole_values,
};
use ::service_common::validation::refusing_violations;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    ServerHttpProtocol, Service,
};

/// How one operation's request is read for a violation set: a collecting walk of
/// `::service_common`, already instantiated for that operation's input shape.
type CollectingViolations = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// One modelled operation of this service, served so that every constraint its request breaks
/// is stated — the ones the boundary validator applies and the ones it declares and applies
/// differently.
///
/// It makes no routing decision and holds no state of its own: `served` is the operation the
/// generated routing table names for this key, built from the SAME shared engine, and a
/// request this wrapper has nothing to say about is handed to it untouched.
///
/// What the check needs of the operation it stands in front of is its input schema and the two
/// walks over its request — nothing that varies at the TYPE level once those are in hand — so
/// they are held as values rather than as a type parameter: the decision below is then ONE
/// compiled body serving every operation of this service, instead of one per operation in a
/// binary that links every service of this workspace.
struct ApplyingEveryModelledPattern {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// Its input schema: what the request is read against, and what the clause order and the
    /// nested member set of the refusal are read off.
    input_schema: &'static Schema,
    /// The expressions the boundary declares and applies differently from this service, for
    /// this operation.
    unapplied: CollectingViolations,
    /// The constraints the boundary DOES apply, from the same shared collecting walk the
    /// framework's own refusal travels through.
    walked: CollectingViolations,
}

impl ApplyingEveryModelledPattern {
    /// Serve `served` — the operation `Op` — behind this check.
    fn new<Op: Operation>(served: Box<dyn ErasedOperation>) -> Self {
        Self {
            served,
            input_schema: Op::INPUT_SCHEMA,
            unapplied: unapplied_over_whole_values::<Op>,
            walked: refusing_violations::<Op>,
        }
    }
}

/// The expressions the boundary declares and applies differently from this service, over the
/// WHOLE value of each member of `Op`'s input — as a function of the request alone, so the
/// decision below is compiled once rather than once per operation.
fn unapplied_over_whole_values<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    unapplied_violations_over_whole_values::<Op>(protocol, req, |_| false)
}

impl ApplyingEveryModelledPattern {
    /// How this service refuses `req` when one of its values does not account for its member's
    /// modelled expression end to end, or one of its values breaks a constraint the boundary
    /// does apply — and `None` when every value satisfies every one of them, which leaves the
    /// request to the operation behind this one.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // The codec the request is SERVED in, resolved the way the framework's own dispatch
        // resolves it: a layer that read the request with a different codec from the operation
        // behind it would find a different violation set, or none at all.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        // The expressions the boundary declares and applies differently from this service.
        let unapplied = (self.unapplied)(protocol, req);
        // The constraints the boundary DOES apply, from the same shared collecting walk the
        // framework's own refusal travels through, so a request breaking both classes is one
        // counted refusal stating a clause for each — and so that EVERY constraint refusal of
        // this service is worded here, where the operation that was called is known, rather
        // than at the service-level seam, which is handed the violations alone.
        let walked = (self.walked)(protocol, req);
        if unapplied.is_empty() && walked.is_empty() {
            return None;
        }
        let violations =
            stated_together_keeping_clause_order(self.input_schema, walked, unapplied);
        // The service's own words, chosen in the one place that words a refusal taken before
        // any handler ran, over the input schema of the operation that was CALLED: the set a
        // clause nests for a collection member is that member's own, and this is the one
        // layer that knows which operation's member it is. It answers `None` only for an
        // empty violation set, which the guard above has already left to the operation.
        let refused = super::validation::refused_over(
            self.input_schema,
            &Refusal::Invalid(violations.clone()),
        )?;
        Some(worded_rejection(svc, req, violations, refused))
    }
}

impl ErasedOperation for ApplyingEveryModelledPattern {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // A member the model declares `@uniqueItems` is a SET, so the request served here
            // is the one its body states with each element of such a member once — by the
            // check below and by the operation behind it, which is the same request either
            // way ([`super::unique_item_sets`]).
            let collapsed = super::unique_item_sets::with_sets_collapsed(req, self.input_schema);
            let req = collapsed.as_ref().unwrap_or(req);
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across that await would
            // make this future non-`Send`.
            if let Some(refused) = self.refusal(svc, req) {
                return refused;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// File one operation under its own modelled name, behind the check.
fn serve<Op: Operation + ErasedOperation + 'static>(
    table: &mut OperationRoutingTable,
    operation: Op,
) {
    table.add_operation(
        Op::NAME,
        Box::new(ApplyingEveryModelledPattern::new::<Op>(Box::new(operation))),
    );
}

/// Serve each `crate::ops::<module>::<Operation>` behind the check, built from the shared
/// engine — one line per modelled operation.
macro_rules! serve_each {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            serve(
                $table,
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )+
    };
}

/// The same modelled operations the generated table holds, each served behind the check, and
/// each built from the SAME shared engine so a wrapped operation reads and writes the one
/// store.
///
/// EVERY operation of this model is listed, because which of them declare an expression this
/// service applies differently from the boundary is read off their own input schemas rather
/// than from this list.
pub(super) fn applying_every_modelled_pattern<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve_each!(
        &mut table,
        engine,
        associate_member::AssociateMember,
        batch_associate_code_security_scan_configuration::BatchAssociateCodeSecurityScanConfiguration,
        batch_disassociate_code_security_scan_configuration::BatchDisassociateCodeSecurityScanConfiguration,
        batch_get_account_status::BatchGetAccountStatus,
        batch_get_code_snippet::BatchGetCodeSnippet,
        batch_get_finding_details::BatchGetFindingDetails,
        batch_get_free_trial_info::BatchGetFreeTrialInfo,
        batch_get_member_ec2_deep_inspection_status::BatchGetMemberEc2DeepInspectionStatus,
        batch_update_member_ec2_deep_inspection_status::BatchUpdateMemberEc2DeepInspectionStatus,
        cancel_findings_report::CancelFindingsReport,
        cancel_sbom_export::CancelSbomExport,
        create_cis_scan_configuration::CreateCisScanConfiguration,
        create_code_security_integration::CreateCodeSecurityIntegration,
        create_code_security_scan_configuration::CreateCodeSecurityScanConfiguration,
        create_connector::CreateConnector,
        create_filter::CreateFilter,
        create_findings_report::CreateFindingsReport,
        create_sbom_export::CreateSbomExport,
        delete_cis_scan_configuration::DeleteCisScanConfiguration,
        delete_code_security_integration::DeleteCodeSecurityIntegration,
        delete_code_security_scan_configuration::DeleteCodeSecurityScanConfiguration,
        delete_connector::DeleteConnector,
        delete_filter::DeleteFilter,
        describe_organization_configuration::DescribeOrganizationConfiguration,
        disable::Disable,
        disable_delegated_admin_account::DisableDelegatedAdminAccount,
        disassociate_member::DisassociateMember,
        enable::Enable,
        enable_delegated_admin_account::EnableDelegatedAdminAccount,
        get_cis_scan_report::GetCisScanReport,
        get_cis_scan_result_details::GetCisScanResultDetails,
        get_clusters_for_image::GetClustersForImage,
        get_code_security_integration::GetCodeSecurityIntegration,
        get_code_security_scan::GetCodeSecurityScan,
        get_code_security_scan_configuration::GetCodeSecurityScanConfiguration,
        get_configuration::GetConfiguration,
        get_delegated_admin_account::GetDelegatedAdminAccount,
        get_ec2_deep_inspection_configuration::GetEc2DeepInspectionConfiguration,
        get_encryption_key::GetEncryptionKey,
        get_findings_report_status::GetFindingsReportStatus,
        get_member::GetMember,
        get_on_demand_scan_status::GetOnDemandScanStatus,
        get_sbom_export::GetSbomExport,
        list_account_permissions::ListAccountPermissions,
        list_cis_scan_configurations::ListCisScanConfigurations,
        list_cis_scan_results_aggregated_by_checks::ListCisScanResultsAggregatedByChecks,
        list_cis_scan_results_aggregated_by_target_resource::ListCisScanResultsAggregatedByTargetResource,
        list_cis_scans::ListCisScans,
        list_code_security_integrations::ListCodeSecurityIntegrations,
        list_code_security_scan_configuration_associations::ListCodeSecurityScanConfigurationAssociations,
        list_code_security_scan_configurations::ListCodeSecurityScanConfigurations,
        list_connector_scan_configurations::ListConnectorScanConfigurations,
        list_connectors::ListConnectors,
        list_coverage::ListCoverage,
        list_coverage_statistics::ListCoverageStatistics,
        list_delegated_admin_accounts::ListDelegatedAdminAccounts,
        list_filters::ListFilters,
        list_finding_aggregations::ListFindingAggregations,
        list_findings::ListFindings,
        list_members::ListMembers,
        list_on_demand_scans::ListOnDemandScans,
        list_tags_for_resource::ListTagsForResource,
        list_usage_totals::ListUsageTotals,
        reset_encryption_key::ResetEncryptionKey,
        search_vulnerabilities::SearchVulnerabilities,
        send_cis_session_health::SendCisSessionHealth,
        send_cis_session_telemetry::SendCisSessionTelemetry,
        start_cis_session::StartCisSession,
        start_code_security_scan::StartCodeSecurityScan,
        start_on_demand_scan::StartOnDemandScan,
        stop_cis_session::StopCisSession,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_cis_scan_configuration::UpdateCisScanConfiguration,
        update_code_security_integration::UpdateCodeSecurityIntegration,
        update_code_security_scan_configuration::UpdateCodeSecurityScanConfiguration,
        update_configuration::UpdateConfiguration,
        update_connector::UpdateConnector,
        update_connector_scan_configuration::UpdateConnectorScanConfiguration,
        update_ec2_deep_inspection_configuration::UpdateEc2DeepInspectionConfiguration,
        update_encryption_key::UpdateEncryptionKey,
        update_filter::UpdateFilter,
        update_org_ec2_deep_inspection_configuration::UpdateOrgEc2DeepInspectionConfiguration,
        update_organization_configuration::UpdateOrganizationConfiguration,
    );
    table
}
